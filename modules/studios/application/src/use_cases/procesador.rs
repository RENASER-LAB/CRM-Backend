//! El procesador del trabajador: toma una producción de la cola y la lleva por `transcribir → planear → comprobar → montar →
//! controlar → revisión`, guardando cada etapa para retomarla tras un reinicio (041-R11). Es genérico sobre los tres pasos lentos
//! ([`Transcriptor`], [`Planificador`], [`Montador`]), así que se prueba con dobles. Los pasos están en `pasos`; aquí viven el
//! armado, los topes, el guardado del avance y los cierres. Lo lanza un trabajador supervisado de `apps/api`.

use crate::ports::outbound::{
    ActorAuditoria, Arriendo, Carpetas, ColaProducciones, DatosAuditoria, GuardarPerfil, Materiales,
    Montador, NuevoId, Planes, Planificador, Reloj, Transcripciones, Transcriptor,
};
use kernel::ErrorAlmacen;
use std::time::Duration;
use studios_domain::{PlanEdicion, Produccion};
use time::OffsetDateTime;
use uuid::Uuid;

/// Lo más que espera una producción para volver a la cola (sin cupo de IA o tras un reintento): un día.
pub(super) const TOPE_DE_ESPERA: Duration = Duration::from_secs(86_400);
/// Lo más lejos que se fija una hora (arriendo o espera): un año. Una duración mayor se acota en vez de desbordar la fecha.
const TOPE_DE_HORIZONTE: Duration = Duration::from_secs(365 * 86_400);

/// `ahora` más `duracion`, sin pánico: una duración enorme se acota a [`TOPE_DE_HORIZONTE`] y, si aun así no cabe, queda `ahora`.
fn despues_de(ahora: OffsetDateTime, duracion: Duration) -> OffsetDateTime {
    time::Duration::try_from(duracion.min(TOPE_DE_HORIZONTE))
        .ok()
        .and_then(|d| ahora.checked_add(d))
        .unwrap_or(ahora)
}

/// Los topes y tiempos del trabajador (041-R9). Los fija la configuración de `apps/api`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limites {
    /// Cuánto dura el arriendo de una producción tomada; se renueva en cada paso guardado.
    pub arriendo: Duration,
    /// Cuántos pasos puede dar una producción antes de fallar.
    pub max_pasos: u16,
    /// Cuánto tiempo, desde que empezó, antes de fallar.
    pub max_tiempo: Duration,
    /// Cuánto espera una producción sin cupo de IA antes de volver a la cola.
    pub espera_sin_ia: Duration,
}

impl Default for Limites {
    /// Arriendo de 10 minutos, 12 pasos, una hora y 5 minutos de espera sin IA.
    fn default() -> Self {
        Self {
            arriendo: Duration::from_secs(600),
            max_pasos: 12,
            max_tiempo: Duration::from_secs(3600),
            espera_sin_ia: Duration::from_secs(300),
        }
    }
}

/// Qué pasó con la producción que se tomó.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResultadoProcesar {
    /// No había nada listo en la cola.
    SinTrabajo,
    /// Quedó en revisión, lista para aprobar o devolver.
    Revision(Uuid),
    /// Falló con un motivo (queda en la producción).
    Fallida(Uuid),
    /// La IA no tenía cupo: volvió a la cola y se retoma después, sin gastar una corrección.
    Esperando(Uuid),
    /// Dejó de ser suya (la cancelaron o se venció su arriendo): se abandona sin tocarla.
    Perdida(Uuid),
}

/// Cómo termina una pasada por las etapas.
pub(super) enum Salida {
    Revision,
    Fallo(&'static str),
    /// La IA no tenía cupo: vuelve a la cola tras la espera, sin gastar nada.
    Espera,
    /// Un servicio falló o se pasó el tiempo de un paso: gastó un reintento y vuelve a la cola tras una espera que crece.
    Reintento,
    Perdida,
}

/// Lo que el procesador recuerda dentro de una toma: el último plan comprobado, su número y el video montado.
#[derive(Default)]
pub(super) struct Contexto {
    pub plan: Option<(PlanEdicion, u16)>,
    pub video: Option<(crate::ports::outbound::VideoMontado, String)>,
    pub correccion: Option<String>,
}

/// El procesador, genérico sobre todos sus puertos (DIP).
pub struct Procesador<Co, Ma, Se, Pn, Pf, Tr, Pl, Mo, Ca, En> {
    pub(super) cola: Co,
    pub(super) materiales: Ma,
    pub(super) transcripciones: Se,
    pub(super) planes: Pn,
    pub(super) perfiles: Pf,
    pub(super) transcriptor: Tr,
    pub(super) planificador: Pl,
    pub(super) montador: Mo,
    pub(super) carpetas: Ca,
    pub(super) entorno: En,
    pub(super) limites: Limites,
}

impl<Co, Ma, Se, Pn, Pf, Tr, Pl, Mo, Ca, En> Procesador<Co, Ma, Se, Pn, Pf, Tr, Pl, Mo, Ca, En> {
    /// Arma el procesador con la cola, los repositorios, los tres pasos lentos, las carpetas, el entorno y los topes.
    #[allow(clippy::too_many_arguments)]
    pub fn nuevo(
        cola: Co,
        materiales: Ma,
        transcripciones: Se,
        planes: Pn,
        perfiles: Pf,
        transcriptor: Tr,
        planificador: Pl,
        montador: Mo,
        carpetas: Ca,
        entorno: En,
        limites: Limites,
    ) -> Self {
        Self {
            cola,
            materiales,
            transcripciones,
            planes,
            perfiles,
            transcriptor,
            planificador,
            montador,
            carpetas,
            entorno,
            limites,
        }
    }
}

/// Auditoría del sistema (el trabajador) para un cambio de estado.
pub(super) fn del_sistema(accion: &'static str) -> DatosAuditoria {
    DatosAuditoria {
        actor: ActorAuditoria::Sistema,
        usuario: None,
        accion,
    }
}

impl<Co, Ma, Se, Pn, Pf, Tr, Pl, Mo, Ca, En> Procesador<Co, Ma, Se, Pn, Pf, Tr, Pl, Mo, Ca, En>
where
    Co: ColaProducciones,
    Ma: Materiales,
    Se: Transcripciones,
    Pn: Planes,
    Pf: GuardarPerfil,
    Tr: Transcriptor,
    Pl: Planificador,
    Mo: Montador,
    Ca: Carpetas,
    En: Reloj + NuevoId,
{
    /// Toma la siguiente producción y la procesa de punta a punta; devuelve qué pasó. Si el almacén falla a medias, el error
    /// sube y el arriendo vencido deja que otra pasada la retome. Lo llama el trabajador en un ciclo.
    pub async fn procesar_siguiente(&self) -> Result<ResultadoProcesar, ErrorAlmacen> {
        let ahora = self.entorno.ahora();
        let Some(mut p) = self
            .cola
            .tomar_siguiente(ahora, despues_de(ahora, self.limites.arriendo))
            .await?
        else {
            return Ok(ResultadoProcesar::SinTrabajo);
        };
        let id = p.id();
        let salida = self.recorrer(&mut p).await?;
        let cierre = match salida {
            Salida::Revision => return Ok(ResultadoProcesar::Revision(id)),
            Salida::Perdida => return Ok(ResultadoProcesar::Perdida(id)),
            Salida::Fallo(motivo) => self.cerrar_con_fallo(&mut p, motivo).await?,
            Salida::Espera => self.cerrar_en_espera(&mut p, 1).await?,
            Salida::Reintento => {
                let veces = u32::from(p.reintentos()).max(1);
                self.cerrar_en_espera(&mut p, veces).await?
            }
        };
        Ok(cierre.unwrap_or(ResultadoProcesar::Perdida(id)))
    }

    /// Falla la producción con su motivo y suelta el arriendo, con auditoría del sistema.
    async fn cerrar_con_fallo(
        &self,
        p: &mut Produccion,
        motivo: &'static str,
    ) -> Result<Option<ResultadoProcesar>, ErrorAlmacen> {
        if p.fallar(motivo).is_err() {
            return Ok(None);
        }
        let ok = self
            .cola
            .guardar_avance(p, Arriendo::Soltar, Some(&del_sistema("fallar_produccion")))
            .await?;
        Ok(ok.then(|| ResultadoProcesar::Fallida(p.id())))
    }

    /// Devuelve la producción a la cola, sin gastar corrección, para después de `espera_sin_ia` por `veces` (1 sin cupo de IA; con
    /// los reintentos crece: 1×, 2×).
    async fn cerrar_en_espera(
        &self,
        p: &mut Produccion,
        veces: u32,
    ) -> Result<Option<ResultadoProcesar>, ErrorAlmacen> {
        if p.esperar().is_err() {
            return Ok(None);
        }
        // La espera crece con los reintentos y nunca pasa de un día: una configuración enorme no puede hacer entrar en pánico la suma.
        let espera = self
            .limites
            .espera_sin_ia
            .checked_mul(veces)
            .unwrap_or(TOPE_DE_ESPERA)
            .min(TOPE_DE_ESPERA);
        let hasta = despues_de(self.entorno.ahora(), espera);
        let ok = self
            .cola
            .guardar_avance(p, Arriendo::Esperar(hasta), None)
            .await?;
        Ok(ok.then(|| ResultadoProcesar::Esperando(p.id())))
    }

    /// Guarda el avance y renueva el arriendo; `false` si la producción ya no es nuestra (se cancela el recorrido).
    pub(super) async fn guardar(&self, p: &Produccion) -> Result<bool, ErrorAlmacen> {
        let hasta = despues_de(self.entorno.ahora(), self.limites.arriendo);
        self.cola.guardar_avance(p, Arriendo::Renovar(hasta), None).await
    }

    /// El motivo de fallo si la producción pasó su tope de pasos, de tiempo o de presupuesto de IA (041-R9).
    pub(super) fn tope_superado(&self, p: &Produccion, ahora: OffsetDateTime) -> Option<&'static str> {
        if p.pasos() >= self.limites.max_pasos {
            return Some("superó el tope de pasos");
        }
        if p.iniciado_en()
            .is_some_and(|i| ahora - i > self.limites.max_tiempo)
        {
            return Some("superó el tope de tiempo");
        }
        if p.presupuesto_tokens().is_some_and(|b| p.tokens() >= b) {
            return Some("superó el presupuesto de IA");
        }
        None
    }
}
