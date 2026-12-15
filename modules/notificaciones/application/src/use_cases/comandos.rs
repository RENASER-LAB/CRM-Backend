//! El comando de notificaciones: encolar un aviso. Valida con el dominio y guarda por el puerto de escritura; no espera
//! al servidor de correo.

use super::plantillas::redactar;
use crate::ports::outbound::GuardarEnvio;
use notificaciones_api::{Aviso, Encolado, EncolarAviso, ErrorEncolar};

/// Los comandos, genéricos sobre el almacén de la cola (DIP): en producción PostgreSQL; en pruebas, un doble en memoria.
pub struct ServicioComandosNotificaciones<G> {
    almacen: G,
}

impl<G: GuardarEnvio> ServicioComandosNotificaciones<G> {
    pub fn nuevo(almacen: G) -> Self {
        Self { almacen }
    }
}

impl<G: GuardarEnvio> EncolarAviso for ServicioComandosNotificaciones<G> {
    /// Redacta el aviso con [`redactar`] (que valida cada dato con el dominio) y lo guarda con
    /// [`GuardarEnvio::encolar`], que es idempotente. No comprueba permisos: no hay actor; lo pide `apps/api` después de
    /// que el comando que origina el hecho ya los comprobó.
    async fn encolar(&self, aviso: Aviso) -> Result<Encolado, ErrorEncolar> {
        let (empresa, envio) = redactar(&aviso).map_err(|e| ErrorEncolar::Invalido(e.to_string()))?;
        Ok(self.almacen.encolar(empresa, &envio).await?)
    }
}
