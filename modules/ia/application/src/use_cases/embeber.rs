//! El trabajador de vectores (spec 025, 025-R3 y 025-R4): un paso toma un documento `procesando`, vuelve vectores un lote
//! de sus fragmentos **sin ninguna transacción abierta** (ARCH-06) y los guarda; si el proveedor falla, anota el intento y
//! la espera creciente hasta dejarlo `fallido`. Nunca cambia solo a otra conexión de pago: eso lo decide el ejecutor de IA
//! con la ruta y su respaldo activo. Lo llama en bucle el trabajador supervisado de `ia-inbound`.

use crate::ports::inbound::CalcularVectores;
use crate::ports::outbound::{ColaDeEmbeddings, Reloj};
use ia_api::ErrorIa;
use ia_domain::{Embedding, MAX_INTENTOS_EMBEDDINGS, MotivoFalloDocumento, espera_reintento};
use kernel::{EmpresaId, ErrorAlmacen, MarcaId};
use std::future::Future;

/// Volver vectores unos textos con la ruta `embeddings` de la empresa: el modelo con que se calcularon y un vector por texto.
/// La implementa [`crate::VectoresDelEjecutor`] (el ejecutor de IA con el proveedor de embeddings); en pruebas, un doble.
pub trait VolverVectores: Send + Sync {
    fn vectores(
        &self,
        empresa: EmpresaId,
        marca: Option<MarcaId>,
        textos: &[String],
    ) -> impl Future<Output = Result<(String, Vec<Embedding>), ErrorIa>> + Send;
}

/// Cuántos fragmentos van por pedido al proveedor y cuánto dura el arriendo de un documento tomado.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ConfigEmbeddings {
    /// Textos por pedido (Q11: 64).
    pub lote: u16,
    /// Mientras dura, ningún otro trabajador toma el documento; si el proceso se cae, vence y otro lo retoma.
    pub arriendo: time::Duration,
}

impl Default for ConfigEmbeddings {
    /// 64 textos por pedido y dos minutos de arriendo (más que el tiempo máximo de una llamada).
    fn default() -> Self {
        Self {
            lote: 64,
            arriendo: time::Duration::minutes(2),
        }
    }
}

/// Lo que dejó un paso del trabajador.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PasoEmbeddings {
    /// No había documentos esperando.
    SinTrabajo,
    /// El documento cambió de estado, venció el arriendo o lo retomó otro trabajador.
    ArriendoPerdido,
    /// Se guardó un lote y al documento todavía le faltan vectores.
    Avanzo,
    /// El documento quedó `listo`.
    Listo,
    /// El intento falló con ese motivo y quedó anotado.
    Fallo(MotivoFalloDocumento),
}

/// El paso del trabajador con la cola, quien vuelve vectores y el reloj (DIP).
pub struct ServicioEmbeddings<C, V, R> {
    cola: C,
    vectores: V,
    reloj: R,
    config: ConfigEmbeddings,
}

impl<C: ColaDeEmbeddings, V: VolverVectores, R: Reloj> ServicioEmbeddings<C, V, R> {
    /// Arma el paso; `apps/api` le pasa los adaptadores de `ia-outbound` y el ejecutor de IA.
    pub fn nuevo(cola: C, vectores: V, reloj: R, config: ConfigEmbeddings) -> Self {
        Self {
            cola,
            vectores,
            reloj,
            config,
        }
    }

    /// Un paso: [`ColaDeEmbeddings::tomar`] (transacción corta), [`VolverVectores::vectores`] sin transacción y
    /// [`ColaDeEmbeddings::guardar_vectores`] o [`ColaDeEmbeddings::registrar_fallo`] (otra transacción corta). Un fallo de
    /// la base se devuelve: el arriendo vence y otro paso retoma lo que no tiene vector, sin perder ni duplicar.
    pub async fn paso(&self) -> Result<PasoEmbeddings, ErrorAlmacen> {
        let ahora = self.reloj.ahora();
        let Some(lote) = self
            .cola
            .tomar(ahora, ahora + self.config.arriendo, self.config.lote)
            .await?
        else {
            return Ok(PasoEmbeddings::SinTrabajo);
        };
        let textos: Vec<String> = lote.fragmentos.iter().map(|(_, t)| t.clone()).collect();
        let resultado = if textos.is_empty() {
            Ok((String::new(), Vec::new()))
        } else {
            self.vectores.vectores(lote.empresa, lote.marca, &textos).await
        };
        // El proveedor puede tardar más que el arriendo. El almacén vuelve a comprobar la versión al escribir.
        if self.reloj.ahora() >= lote.arriendo.vence {
            return Ok(PasoEmbeddings::ArriendoPerdido);
        }
        match resultado {
            Ok((modelo, vectores)) => {
                let pares: Vec<(i32, Embedding)> = lote
                    .fragmentos
                    .iter()
                    .map(|(orden, _)| *orden)
                    .zip(vectores)
                    .collect();
                let listo = self
                    .cola
                    .guardar_vectores(lote.empresa, lote.documento, lote.arriendo, &modelo, &pares)
                    .await?;
                Ok(match listo {
                    None => PasoEmbeddings::ArriendoPerdido,
                    Some(true) => PasoEmbeddings::Listo,
                    Some(false) => PasoEmbeddings::Avanzo,
                })
            }
            Err(ErrorIa::Almacen(e)) => Err(e),
            Err(error) => {
                let motivo = motivo_de(&error);
                let mut siguiente = self.reloj.ahora() + espera_reintento(lote.intentos);
                if let ErrorIa::SinCupo {
                    vuelve_en: Some(vuelve),
                } = error
                {
                    siguiente = siguiente.max(vuelve);
                }
                if !self
                    .cola
                    .registrar_fallo(
                        lote.empresa,
                        lote.documento,
                        lote.arriendo,
                        motivo,
                        siguiente,
                        MAX_INTENTOS_EMBEDDINGS,
                    )
                    .await?
                {
                    return Ok(PasoEmbeddings::ArriendoPerdido);
                }
                tracing::warn!(
                    empresa = %lote.empresa.valor(),
                    documento = %lote.documento.valor(),
                    motivo = motivo.como_texto(),
                    intentos = lote.intentos + 1,
                    "no se pudieron calcular los vectores del documento"
                );
                Ok(PasoEmbeddings::Fallo(motivo))
            }
        }
    }
}

impl<C: ColaDeEmbeddings, V: VolverVectores, R: Reloj> CalcularVectores for ServicioEmbeddings<C, V, R> {
    /// [`ServicioEmbeddings::paso`].
    async fn paso(&self) -> Result<PasoEmbeddings, ErrorAlmacen> {
        ServicioEmbeddings::paso(self).await
    }
}

/// El motivo del documento según el error de IA. Nunca lleva el texto del proveedor.
const fn motivo_de(error: &ErrorIa) -> MotivoFalloDocumento {
    match error {
        ErrorIa::SinRuta => MotivoFalloDocumento::SinRuta,
        ErrorIa::SinCupo { .. } => MotivoFalloDocumento::SinCupo,
        ErrorIa::SesionVencida => MotivoFalloDocumento::SesionVencida,
        ErrorIa::Tiempo => MotivoFalloDocumento::Tiempo,
        ErrorIa::Proveedor => MotivoFalloDocumento::Proveedor,
        ErrorIa::SalidaInvalida | ErrorIa::Almacen(_) => MotivoFalloDocumento::Otro,
    }
}
