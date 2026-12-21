//! La cola de trabajos largos de IA. Valida el pedido con el dominio, pone la hora (ARCH-05) y delega en los puertos; el
//! arriendo y el intento como candado los aplica `ia-outbound` en la base. Mismo patrón que `ServicioCola` de
//! notificaciones.

use crate::ports::outbound::{ColaDeTrabajos, GuardarTrabajo, Reloj, ResultadoCola};
use ia_api::{
    ColaIa, ErrorVincular, MotivoFallo as MotivoApi, NuevoTrabajo as NuevoApi, Tarea, TrabajoId,
    TrabajoTomado, VincularPublicacion,
};
use ia_domain::{MotivoFallo, NuevoTrabajo, TareaIa, Topes};
use kernel::{EmpresaId, ErrorAlmacen};
use std::time::Duration;
use time::OffsetDateTime;
use uuid::Uuid;

/// Colchón del arriendo sobre el tiempo máximo del trabajo: cubre tomar, registrar el resultado y la diferencia de relojes.
pub const MARGEN_DEL_ARRIENDO: Duration = Duration::from_secs(60);

/// Por qué una [`ConfigCola`] no sirve.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum ErrorConfigCola {
    #[error(
        "el arriendo ({arriendo_s} s) no cubre el tiempo máximo del trabajo: hacen falta al menos {necesario_s} s \
         (tiempo + margen); si no, otro trabajador podría retomar un trabajo que este aún corre"
    )]
    ArriendoCorto { arriendo_s: u64, necesario_s: u64 },
}

/// Cuánto se arrienda un trabajo y cuántas veces se retoma si quien lo tenía se cae. Solo existe si el arriendo cubre el
/// tiempo máximo de un trabajo.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ConfigCola {
    arriendo: Duration,
    tope_abandonos: i16,
}

impl ConfigCola {
    /// Exige `arriendo ≥ topes.tiempo() + `[`MARGEN_DEL_ARRIENDO`]: un trabajo que respeta sus [`Topes`] termina antes de
    /// que otro trabajador pueda retomarlo. `tope_abandonos` es cuántas veces se retoma un trabajo abandonado antes de
    /// darlo por fallido.
    pub fn nueva(arriendo: Duration, topes: &Topes, tope_abandonos: i16) -> Result<Self, ErrorConfigCola> {
        let necesario = topes.tiempo().saturating_add(MARGEN_DEL_ARRIENDO);
        if arriendo < necesario {
            return Err(ErrorConfigCola::ArriendoCorto {
                arriendo_s: arriendo.as_secs(),
                necesario_s: necesario.as_secs(),
            });
        }
        Ok(Self {
            arriendo,
            tope_abandonos: tope_abandonos.max(0),
        })
    }

    /// Cuánto se reserva un trabajo tomado.
    pub const fn arriendo(&self) -> Duration {
        self.arriendo
    }

    /// Cuántas veces se retoma un trabajo abandonado.
    pub const fn tope_abandonos(&self) -> i16 {
        self.tope_abandonos
    }
}

/// La cola de IA con sus puertos de guardar, de llevar la cola y del reloj, todos genéricos (DIP).
pub struct ServicioColaIa<G, C, R> {
    guardar: G,
    cola: C,
    reloj: R,
    config: ConfigCola,
}

impl<G: GuardarTrabajo, C: ColaDeTrabajos, R: Reloj> ServicioColaIa<G, C, R> {
    /// Arma el servicio. `guardar` y `cola` suelen ser el mismo adaptador de `ia-outbound`.
    pub fn nuevo(guardar: G, cola: C, reloj: R, config: ConfigCola) -> Self {
        Self {
            guardar,
            cola,
            reloj,
            config,
        }
    }

    /// Registra el resultado de un trabajo tomado con [`ColaDeTrabajos::registrar`]. Si otro lo retomó (el intento ya no
    /// coincide), lo avisa en las trazas y no hace nada más: el resultado tardío no pisa al vigente.
    async fn registrar(&self, trabajo: &TrabajoTomado, resultado: ResultadoCola) -> Result<(), ErrorAlmacen> {
        if !self
            .cola
            .registrar(trabajo, &resultado, self.reloj.ahora())
            .await?
        {
            tracing::warn!(
                trabajo = %trabajo.id.valor(),
                intento = trabajo.intento,
                "otro trabajador retomó o canceló el trabajo: se descarta este resultado"
            );
        }
        Ok(())
    }
}

/// La tarea de la API pública como tarea del dominio.
pub(crate) const fn tarea_del_dominio(tarea: Tarea) -> TareaIa {
    match tarea {
        Tarea::Texto => TareaIa::Texto,
        Tarea::Imagen => TareaIa::Imagen,
        Tarea::Analisis => TareaIa::Analisis,
    }
}

/// El motivo de la API pública como motivo del dominio.
pub(crate) const fn motivo_del_dominio(motivo: MotivoApi) -> MotivoFallo {
    match motivo {
        MotivoApi::SinSesion => MotivoFallo::SinSesion,
        MotivoApi::SesionVencida => MotivoFallo::SesionVencida,
        MotivoApi::LimitePlan => MotivoFallo::LimitePlan,
        MotivoApi::ModeloNoDisponible => MotivoFallo::ModeloNoDisponible,
        MotivoApi::Tiempo => MotivoFallo::Tiempo,
        MotivoApi::Otro => MotivoFallo::Otro,
    }
}

impl<G: GuardarTrabajo, C: ColaDeTrabajos, R: Reloj> ColaIa for ServicioColaIa<G, C, R> {
    /// Valida el pedido con [`NuevoTrabajo::validar`] y lo guarda con [`GuardarTrabajo::encolar`], que no duplica por
    /// clave. Un pedido inválido es un error del que llama, pero el contrato solo tiene [`ErrorAlmacen`]: sale como
    /// `Interno` con el motivo (sin la entrada, que podría traer datos).
    async fn encolar(&self, trabajo: NuevoApi) -> Result<TrabajoId, ErrorAlmacen> {
        let nuevo = NuevoTrabajo::validar(tarea_del_dominio(trabajo.tarea), &trabajo.clave, &trabajo.entrada)
            .map_err(|e| ErrorAlmacen::Interno(format!("pedido de trabajo de IA inválido: {e}")))?;
        self.guardar
            .encolar(trabajo.empresa, &nuevo, self.reloj.ahora())
            .await
    }

    /// Toma el siguiente listo con [`ColaDeTrabajos::tomar_siguiente`], con el arriendo y el tope de la configuración.
    async fn tomar_siguiente(&self) -> Result<Option<TrabajoTomado>, ErrorAlmacen> {
        self.cola
            .tomar_siguiente(
                self.reloj.ahora(),
                self.config.arriendo,
                self.config.tope_abandonos,
            )
            .await
    }

    /// Lo marca terminado con su resultado.
    async fn terminar(&self, trabajo: &TrabajoTomado, resultado: String) -> Result<(), ErrorAlmacen> {
        self.registrar(trabajo, ResultadoCola::Terminado(resultado)).await
    }

    /// Lo marca fallido con su motivo.
    async fn fallar(&self, trabajo: &TrabajoTomado, motivo: MotivoApi) -> Result<(), ErrorAlmacen> {
        self.registrar(trabajo, ResultadoCola::Fallido(motivo_del_dominio(motivo)))
            .await
    }

    /// Lo deja esperando cupo hasta `hasta`; vuelve a la cola sola cuando pasa la hora.
    async fn esperar_cupo(&self, trabajo: &TrabajoTomado, hasta: OffsetDateTime) -> Result<(), ErrorAlmacen> {
        self.registrar(trabajo, ResultadoCola::EsperaCupo(hasta)).await
    }
}

impl<G: GuardarTrabajo, C: ColaDeTrabajos, R: Reloj> VincularPublicacion for ServicioColaIa<G, C, R> {
    /// Delega en [`GuardarTrabajo::vincular_publicacion`] con la hora del reloj (ARCH-05); la base decide si llena la
    /// publicación (solo si sigue vacía) y garantiza con su clave que existe y es de la misma empresa. La llama
    /// `publicaciones-outbound` (por `ColaPedidosIa`) apenas la entrega guarda la publicación.
    async fn vincular_publicacion(
        &self,
        empresa: EmpresaId,
        trabajo: TrabajoId,
        publicacion: Uuid,
    ) -> Result<(), ErrorVincular> {
        self.guardar
            .vincular_publicacion(empresa, trabajo, publicacion, self.reloj.ahora())
            .await
    }
}
