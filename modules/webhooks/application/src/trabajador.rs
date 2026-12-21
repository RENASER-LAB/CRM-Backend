//! Una vuelta del trabajador supervisado de avisos. La reserva y su cierre son operaciones independientes.

use crate::{ConfigSalida, Empresas, espera};
use kernel::ErrorAlmacen;
use std::future::Future;
use time::{Duration, OffsetDateTime};
use uuid::Uuid;
use webhooks_api::{Aviso, FinDeAviso, ProcesadorDeAvisos};

pub struct ReservaAviso {
    pub id: Uuid,
    pub aviso: Aviso,
    pub intento: i16,
    /// Versión al tomar. Permite reconocer una declaración que llegó mientras se leía la campaña.
    pub version: i64,
    pub vence: OffsetDateTime,
}

pub trait ColaDeAvisos: Send + Sync {
    /// Reserva avisos pendientes sin esperar los que ya tomó otro trabajador.
    fn tomar(
        &self,
        ahora: OffsetDateTime,
        lote: i64,
        arriendo: Duration,
    ) -> impl Future<Output = Result<Vec<ReservaAviso>, ErrorAlmacen>> + Send;
    /// Cierra o reprograma solo si la reserva todavía pertenece a este intento.
    fn concluir(
        &self,
        fila: &ReservaAviso,
        ahora: OffsetDateTime,
        error: Option<&'static str>,
        proximo: Option<OffsetDateTime>,
    ) -> impl Future<Output = Result<(), ErrorAlmacen>> + Send;
    /// Elimina únicamente avisos fuera de retención.
    fn purgar(&self, antes: OffsetDateTime) -> impl Future<Output = Result<(), ErrorAlmacen>> + Send;
}

pub struct TrabajadorDeAvisos<C, P, E> {
    pub cola: C,
    pub procesador: P,
    pub empresas: E,
    pub config: ConfigSalida,
}

impl<C: ColaDeAvisos, P: ProcesadorDeAvisos, E: Empresas> TrabajadorDeAvisos<C, P, E> {
    /// Procesa el lote fuera de la transacción, incluso si un cierre individual falló.
    pub async fn una_vuelta(&self, ahora: OffsetDateTime) -> Result<usize, ErrorAlmacen> {
        self.cola.purgar(ahora - self.config.retencion).await?;
        let filas = self
            .cola
            .tomar(ahora, self.config.lote, self.config.arriendo)
            .await?;
        let mut resultado = Ok(());
        for fila in &filas {
            resultado = resultado.and(self.una(fila, ahora).await);
        }
        resultado.map(|()| filas.len())
    }

    /// Comprueba la suspensión antes de contactar al proveedor. Los errores de negocio esperan una corrección.
    async fn una(&self, fila: &ReservaAviso, ahora: OffsetDateTime) -> Result<(), ErrorAlmacen> {
        let fin = match self.empresas.activa(fila.aviso.empresa).await {
            Ok(Some(true)) => self.procesador.procesar(&fila.aviso).await,
            Ok(Some(false)) => FinDeAviso::Suspendida,
            Ok(None) => FinDeAviso::Imposible("sin_empresa"),
            Err(_) => FinDeAviso::Reintentar("almacen"),
        };
        let (error, proximo) = match fin {
            FinDeAviso::Hecho => (None, None),
            FinDeAviso::SinConsentimiento => (Some("sin_consentimiento_declarado"), None),
            FinDeAviso::Suspendida => (Some("empresa_suspendida"), None),
            FinDeAviso::Imposible(motivo) => (Some(motivo), None),
            FinDeAviso::Reintentar(motivo) => {
                let proximo = (fila.intento < self.config.tope_intentos)
                    .then(|| ahora + espera(self.config.espera_base, fila.intento));
                (Some(motivo), proximo)
            }
        };
        self.cola.concluir(fila, ahora, error, proximo).await
    }
}
