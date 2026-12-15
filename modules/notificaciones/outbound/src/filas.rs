//! La fila de un envío tomado de la cola y su paso a la entidad del dominio.

use kernel::{EmpresaId, ErrorAlmacen};
use notificaciones_domain::{DatosEnvio, Envio, EnvioId};
use sqlx::FromRow;
use uuid::Uuid;

/// Un envío tal como lo devuelve el `UPDATE … RETURNING` de tomar el lote.
#[derive(FromRow)]
pub(crate) struct FilaEnvio {
    id: Uuid,
    empresa_id: Uuid,
    clave: String,
    destinatario_correo: String,
    destinatario_nombre: String,
    asunto: String,
    cuerpo: String,
    intentos: i32,
}

impl FilaEnvio {
    /// El id de la fila, para poder marcarla fallida si no sirve ([`Self::a_envio`] la consume).
    pub(crate) fn id(&self) -> Uuid {
        self.id
    }

    /// Los intentos con que se tomó, el candado al marcarla.
    pub(crate) fn intentos(&self) -> i32 {
        self.intentos
    }

    /// Vuelve a validar lo que viene de la base y arma la entidad. Un dato roto es un error interno que no repite el
    /// contenido (podría llevar datos personales): solo dice el id y el campo.
    pub(crate) fn a_envio(self) -> Result<Envio, ErrorAlmacen> {
        let intentos = u32::try_from(self.intentos)
            .map_err(|_| ErrorAlmacen::Interno(format!("envío {} con intentos negativos", self.id)))?;
        Envio::cargar(
            EnvioId::desde(self.id),
            EmpresaId::desde(self.empresa_id),
            intentos,
            &DatosEnvio {
                clave: &self.clave,
                correo: &self.destinatario_correo,
                nombre: &self.destinatario_nombre,
                asunto: &self.asunto,
                cuerpo: &self.cuerpo,
            },
        )
        .map_err(|e| ErrorAlmacen::Interno(format!("envío {} con un dato roto en {}", self.id, e.campo)))
    }
}
