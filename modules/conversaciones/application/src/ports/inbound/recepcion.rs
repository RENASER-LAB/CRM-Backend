//! Puerto de entrada de la recepción de mensajes: lo que registra quien trae un mensaje que escribió un contacto a un número
//! de WhatsApp (hoy ningún adaptador HTTP lo llama; lo usará la conexión con WhatsApp cuando se escriba). No recibe un actor:
//! quien llama ya se autenticó y sabe de qué número viene el mensaje. Todo queda en la auditoría como `sistema`.

use crate::use_cases::ErrorChats;
use crate::vista::EntranteRegistrado;
use kernel::{CanalId, EmpresaId};
use std::future::Future;
use time::OffsetDateTime;

/// Un mensaje que llegó del contacto.
#[derive(Debug, Clone)]
pub struct EntranteDeContacto {
    /// El teléfono de la persona (E.164); con él se busca o se crea su contacto.
    pub telefono_contacto: String,
    /// `cliente` (por defecto) o `contratacion`; solo importa si el mensaje abre un chat.
    pub tema: Option<String>,
    pub tipo: String,
    pub contenido: Option<String>,
    /// El id que le dio WhatsApp: evita guardar dos veces el mismo mensaje.
    pub id_externo: String,
    pub enviado_en: Option<OffsetDateTime>,
}

/// Registrar lo que escribe un contacto. Lo implementa [`crate::ServicioMensajeria`].
pub trait RecibirMensajes: Send + Sync {
    /// Registra el mensaje del contacto en el número `linea` de la empresa: busca o crea su contacto, abre el chat (`esperando`) si no
    /// hay uno abierto, guarda el mensaje y abre o renueva la ventana de 24 h. Idempotente por `id_externo` en ese número: repetirlo
    /// devuelve lo mismo con `duplicado` en verdadero. Una empresa que no existe o está suspendida y un número que no es de la empresa
    /// no se registran ([`ErrorChats::EmpresaNoExiste`], [`ErrorChats::EmpresaSuspendida`], [`ErrorChats::LineaNoExiste`]).
    fn recibir_mensaje(
        &self,
        empresa: EmpresaId,
        linea: CanalId,
        datos: EntranteDeContacto,
    ) -> impl Future<Output = Result<EntranteRegistrado, ErrorChats>> + Send;
}
