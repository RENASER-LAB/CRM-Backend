//! Lo único del módulo de seguimiento que otros módulos pueden usar. Hoy, una sola cosa: Chats anota en la línea de tiempo de
//! una oportunidad lo que el bot le dijo a la persona. La interacción del bot no cuenta como atención (018-R11). Ninguna
//! operación recibe un actor: quien llama ya decidió el permiso, igual que `BuscarOCrearContacto` de contactos.

use kernel::{EmpresaId, ErrorAlmacen, OportunidadId};
use std::future::Future;

/// Por qué no se pudo anotar lo que hizo el bot.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ErrorInteraccionDelBot {
    /// El texto está vacío, es de más de 2 000 caracteres o trae caracteres de control: reintentar no lo arregla.
    #[error("el texto no sirve")]
    TextoInvalido,
    /// La oportunidad no existe en esa empresa (una de otra empresa tampoco existe aquí).
    #[error("la oportunidad no existe")]
    NoExiste,
    #[error("la empresa no existe")]
    EmpresaNoExiste,
    /// Una empresa suspendida no admite cambios.
    #[error("la empresa está suspendida")]
    EmpresaSuspendida,
    /// La base no respondió: se puede reintentar.
    #[error(transparent)]
    Almacen(#[from] ErrorAlmacen),
}

/// Comandos que otros módulos pueden pedirle a seguimiento. La implementa el servicio de comandos de seguimiento y la conecta
/// `apps/api`.
pub trait RegistrarInteraccionDelBot: Send + Sync {
    /// Suma a la línea de tiempo de la oportunidad una interacción del bot con ese texto. No marca `atendido_en`. Deja su
    /// fila de auditoría (autor: el sistema).
    fn registrar_interaccion_del_bot(
        &self,
        empresa: EmpresaId,
        oportunidad: OportunidadId,
        texto: &str,
    ) -> impl Future<Output = Result<(), ErrorInteraccionDelBot>> + Send;
}
