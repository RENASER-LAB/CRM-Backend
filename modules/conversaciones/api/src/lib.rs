//! Lo único del módulo de conversaciones que otros módulos pueden usar: la cola de salida de mensajes del equipo. Hoy la
//! lee el bot externo por la API HTTP; la pieza de Meta la usará directo, sin pasar por HTTP. Ninguna operación recibe un
//! actor: quien llama ya se autenticó (el bot con la cuenta de servicio de su número). Cada operación es de UNA línea (un número
//! de WhatsApp): quien lee la cola de una línea no ve ni confirma los mensajes de otra. La conecta `apps/api`.

use kernel::{CanalId, ConversacionId, EmpresaId, ErrorAlmacen, MensajeId};
use std::future::Future;
use std::time::Duration;

/// Cuánto dura el arriendo de un mensaje: si quien lo arrendó no confirma en este tiempo, otro lector lo recibe.
pub const ARRIENDO: Duration = Duration::from_secs(120);
/// Cuántas veces se arrienda un mensaje sin confirmarse antes de darlo por fallido.
pub const ARRIENDOS_MAXIMOS: u32 = 5;
/// Cuántos mensajes se arriendan por pedido como máximo; el pedido que no dice cuántos recibe [`LOTE_POR_DEFECTO`].
pub const LOTE_MAXIMO: u16 = 50;
/// El lote cuando quien lee no dice cuántos quiere.
pub const LOTE_POR_DEFECTO: u16 = 20;

/// Cómo quedó un mensaje del equipo según quien lo envía. `Enviado`, `Entregado` y `Leido` van hacia adelante; `Fallido`
/// solo se admite antes de `Entregado`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Entrega {
    Enviado,
    Entregado,
    Leido,
    Fallido,
}

/// Un mensaje del equipo listo para enviar: a qué número escribirle, desde cuál línea y qué decirle.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MensajeParaEnviar {
    pub id: MensajeId,
    pub conversacion: ConversacionId,
    /// El número de WhatsApp de la línea desde la que se envía, en E.164.
    pub desde_linea: String,
    /// El teléfono del contacto, en E.164; `None` si el chat no tiene teléfono (WhatsApp a veces solo da un id).
    pub para_telefono: Option<String>,
    /// `texto` o `plantilla`.
    pub tipo: &'static str,
    pub contenido: String,
    /// Nombre e idioma de la plantilla, si es de tipo `plantilla`.
    pub plantilla: Option<(String, String)>,
}

/// Lo que se le confirma a la cola sobre un mensaje: cómo quedó y, la primera vez, el id que le dio WhatsApp.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfirmacionDeEntrega {
    pub estado: Entrega,
    pub id_externo: Option<String>,
}

/// Por qué no se pudo arrendar o confirmar.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ErrorSalida {
    #[error("la empresa no existe")]
    EmpresaNoExiste,
    #[error("la empresa está suspendida")]
    EmpresaSuspendida,
    /// El mensaje no es del equipo, no está en la cola o es de otra empresa.
    #[error("el mensaje no existe")]
    MensajeNoExiste,
    /// El `id_externo` ya es de otro mensaje de la empresa.
    #[error("el id externo ya es de otro mensaje")]
    IdExternoRepetido,
    /// Un dato no cumple su regla (el estado de la entrega o el id externo): qué campo y por qué.
    #[error("{campo}: {motivo}")]
    DatoInvalido { campo: &'static str, motivo: String },
    #[error(transparent)]
    Almacen(#[from] ErrorAlmacen),
}

/// La cola de salida de la empresa. La implementa el servicio de comandos del bot y la conecta `apps/api`.
pub trait SalidaDeMensajes: Send + Sync {
    /// Arrienda hasta `limite` mensajes pendientes (o con el arriendo vencido) de esa línea, los más antiguos primero. Un mensaje
    /// arrendado no lo recibe otro lector hasta que venza el arriendo ([`ARRIENDO`]); al arrendarse [`ARRIENDOS_MAXIMOS`]
    /// veces sin confirmar, pasa a fallido en vez de arrendarse otra vez.
    fn arrendar(
        &self,
        empresa: EmpresaId,
        linea: CanalId,
        limite: u16,
    ) -> impl Future<Output = Result<Vec<MensajeParaEnviar>, ErrorSalida>> + Send;

    /// Dice cómo quedó el mensaje de esa línea; uno de otra línea no existe. Es seguro repetirlo y una confirmación atrasada no hace retroceder el estado; devuelve
    /// el estado en que quedó el mensaje.
    fn confirmar(
        &self,
        empresa: EmpresaId,
        linea: CanalId,
        mensaje: MensajeId,
        confirmacion: ConfirmacionDeEntrega,
    ) -> impl Future<Output = Result<Entrega, ErrorSalida>> + Send;
}
