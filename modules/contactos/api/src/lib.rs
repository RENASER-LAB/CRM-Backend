//! Lo único del módulo de contactos que otros módulos pueden usar (chats y seguimiento). Ninguna operación recibe un actor:
//! quien llama ya decidió el permiso, igual que `AsegurarRolesBase` de usuarios. Los contactos son de una empresa: cada
//! operación dice de cuál.

use kernel::{ContactoId, EmpresaId, ErrorAlmacen};
use std::future::Future;

/// Lo que los demás módulos saben de un contacto: quién es y cómo escribirle. No lleva el consentimiento ni la auditoría.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContactoResumen {
    pub id: ContactoId,
    pub nombre: Option<String>,
    /// El teléfono principal, en E.164 (`+51987654321`).
    pub telefono: Option<String>,
    /// El correo principal, en minúsculas.
    pub correo: Option<String>,
    /// El id de WhatsApp principal (a veces WhatsApp no manda el número).
    pub whatsapp_id: Option<String>,
    /// Su documento de identidad, si se registró.
    pub documento: Option<DocumentoContacto>,
}

/// El documento de identidad de un contacto, tal como lo guarda contactos.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DocumentoContacto {
    /// `dni`, `ce`, `ruc` o `pasaporte`.
    pub tipo: String,
    /// El número en mayúsculas, sin espacios.
    pub numero: String,
}

/// Cuántos contactos devuelve como máximo [`ConsultaContactos::buscar`]: es una búsqueda para elegir a alguien, no una lista.
pub const MAX_BUSQUEDA: u16 = 20;

/// Por qué no se pudo buscar contactos.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ErrorBuscarContactos {
    /// El texto pasa de 100 caracteres o trae caracteres de control: reintentar no lo arregla.
    #[error("el texto de la búsqueda no sirve")]
    TextoInvalido,
    /// La base no respondió: se puede reintentar.
    #[error(transparent)]
    Almacen(#[from] ErrorAlmacen),
}

/// Lo que devuelve [`BuscarOCrearContacto::buscar_o_crear_por_telefono`]: el contacto y si se creó en esta llamada.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContactoBuscado {
    pub contacto: ContactoResumen,
    /// `true` si no existía y esta llamada lo creó; `false` si ya estaba (también el que perdió una carrera).
    pub creado: bool,
}

/// Cuántos contactos se pueden pedir a la vez a [`ConsultaContactos::resumenes`]. Más que eso es un error: la bandeja y el
/// kanban piden por páginas, y sin tope un pedido podría traer toda la empresa.
pub const MAX_RESUMENES: usize = 200;

/// Por qué no se pudieron leer los resúmenes por lotes.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ErrorResumenes {
    /// Se pidieron más de [`MAX_RESUMENES`] contactos: quien llama debe partir el pedido.
    #[error("se pidieron más de {MAX_RESUMENES} contactos a la vez")]
    Demasiados,
    /// La base no respondió: se puede reintentar.
    #[error(transparent)]
    Almacen(#[from] ErrorAlmacen),
}

/// Por qué no se pudo buscar o crear un contacto.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ErrorBuscarOCrear {
    /// El teléfono no es un E.164 (`+` y de 8 a 15 dígitos): reintentar no lo arregla.
    #[error("el teléfono no es un número E.164")]
    TelefonoInvalido,
    #[error("la empresa no existe")]
    EmpresaNoExiste,
    /// Una empresa suspendida no admite contactos nuevos.
    #[error("la empresa está suspendida")]
    EmpresaSuspendida,
    /// La base no respondió: se puede reintentar.
    #[error(transparent)]
    Almacen(#[from] ErrorAlmacen),
}

/// Comandos que otros módulos pueden pedirle a contactos. La implementa el servicio de comandos de contactos y la conecta
/// `apps/api`.
pub trait BuscarOCrearContacto: Send + Sync {
    /// Devuelve el contacto de la empresa que tiene ese teléfono o, si no hay, lo crea sin nombre y con ese teléfono como su
    /// identidad principal. Es idempotente: el mismo teléfono dos veces, también a la vez, deja un solo contacto. Deja su
    /// fila de auditoría cuando crea.
    ///
    /// **El teléfono va en E.164: empieza con `+` y trae al menos 8 dígitos (hasta 15, el primero no es 0).** Se aceptan y
    /// se quitan espacios, guiones, puntos y paréntesis, pero sin `+` es [`ErrorBuscarOCrear::TelefonoInvalido`]: no se
    /// asume ningún país. Ojo: el `wa_id` que WhatsApp manda en sus webhooks llega **sin `+`** (`51987654321`); quien lo use
    /// debe anteponerlo (`format!("+{wa_id}")`) antes de llamar.
    fn buscar_o_crear_por_telefono(
        &self,
        empresa: EmpresaId,
        telefono: &str,
    ) -> impl Future<Output = Result<ContactoBuscado, ErrorBuscarOCrear>> + Send;
}

/// Consulta que otros módulos hacen a contactos. La implementa el servicio de consultas de contactos y la conecta
/// `apps/api`.
pub trait ConsultaContactos: Send + Sync {
    /// El resumen del contacto, o `None` si no existe en esa empresa (un contacto de otra empresa tampoco existe aquí).
    fn resumen(
        &self,
        empresa: EmpresaId,
        contacto: ContactoId,
    ) -> impl Future<Output = Result<Option<ContactoResumen>, ErrorAlmacen>> + Send;

    /// Los resúmenes de hasta [`MAX_RESUMENES`] contactos de la empresa, en UNA sentencia y ordenados por id. Los que no son de
    /// esa empresa o no existen no salen (no es un error), y un id repetido sale una sola vez. Una lista vacía devuelve vacío sin
    /// tocar la base; más de [`MAX_RESUMENES`] es [`ErrorResumenes::Demasiados`]. Es lo que necesitan la bandeja y el kanban de
    /// seguimiento para mostrar muchos contactos sin pedirlos de a uno.
    fn resumenes(
        &self,
        empresa: EmpresaId,
        contactos: &[ContactoId],
    ) -> impl Future<Output = Result<Vec<ContactoResumen>, ErrorResumenes>> + Send;

    /// Hasta `limite` contactos de la empresa (nunca más de [`MAX_BUSQUEDA`]) que coinciden con `texto`, en UNA sentencia:
    /// - el nombre lo contiene, sin distinguir mayúsculas ni tildes;
    /// - el documento es exactamente ese número (sin distinguir mayúsculas ni espacios);
    /// - si el texto son solo dígitos (con espacios, `+` o `-`), un teléfono termina en ellos: hacen falta 4 o más.
    ///
    /// Primero los que tienen nombre, en orden alfabético. Un texto de menos de 2 caracteres o un `limite` de 0 devuelven vacío
    /// sin tocar la base. Lo usa la puerta del check-in para encontrar a una persona.
    fn buscar(
        &self,
        empresa: EmpresaId,
        texto: &str,
        limite: u16,
    ) -> impl Future<Output = Result<Vec<ContactoResumen>, ErrorBuscarContactos>> + Send;
}
