//! Lo único del módulo de contactos que otros módulos pueden usar (chats y seguimiento). Ninguna operación recibe un actor:
//! quien llama ya decidió el permiso, igual que `AsegurarRolesBase` de usuarios. Los contactos son de una empresa: cada
//! operación dice de cuál.

use kernel::{CoberturaConsentimiento, ContactoId, EmpresaId, ErrorAlmacen};
use std::future::Future;
use std::net::IpAddr;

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

/// Lo que la persona aceptó al llenar una landing o un formulario: el texto y la versión que vio, desde qué IP y los datos que
/// dejó. Es la prueba del consentimiento, y se guarda con la hora del servidor. Su `Debug` no imprime datos personales.
#[derive(Clone, PartialEq, Eq)]
pub struct AceptacionDeLanding {
    /// Su nombre, solo se usa si el contacto todavía no tiene uno (nunca pisa el que ya hay).
    pub nombre: Option<String>,
    /// Su correo, solo se suma si no es de otro contacto de la empresa.
    pub correo: Option<String>,
    /// La versión del texto de consentimiento que se le mostró (de 1 a 40 caracteres).
    pub version: String,
    /// El texto completo que aceptó (de 1 a 2 000 caracteres).
    pub texto: String,
    /// La IP desde la que lo aceptó, si se conoce.
    pub ip: Option<IpAddr>,
    /// Lo que cubre el texto que aceptó, según lo que diga la landing: cada cobertura (finalidad y canal) es una fila del
    /// historial, todas con la misma versión, texto e IP. No puede estar vacía ([`ErrorAceptacion::DatoInvalido`] con `cubre`) y
    /// las repetidas se guardan una sola vez. Los tipos son de `kernel`.
    pub cubre: Vec<CoberturaConsentimiento>,
    /// Si se da, el teléfono tiene que ser de ESE contacto: si resuelve a otro (o a uno nuevo), no se guarda nada y es
    /// [`ErrorAceptacion::ContactoDistinto`]. Lo usa seguimiento al completar un lead que ya es de un contacto, para no sumar el
    /// consentimiento ni crear un contacto nuevo con otro teléfono.
    pub contacto_esperado: Option<ContactoId>,
}

impl std::fmt::Debug for AceptacionDeLanding {
    /// Solo la versión del texto y lo que cubre; nunca el nombre, el correo, el texto ni la IP.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AceptacionDeLanding")
            .field("version", &self.version)
            .field("cubre", &self.cubre)
            .finish_non_exhaustive()
    }
}

/// Por qué no se pudo registrar la aceptación de una landing.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ErrorAceptacion {
    /// Un dato no sirve (el campo dice cuál: `nombre`, `correo`, `version`, `texto` o `cubre`): reintentar no lo arregla.
    #[error("dato inválido: {campo}")]
    DatoInvalido { campo: &'static str },
    /// El teléfono no es un E.164 (`+` y de 8 a 15 dígitos): reintentar no lo arregla.
    #[error("el teléfono no es un número E.164")]
    TelefonoInvalido,
    /// El teléfono es de otro contacto que el que se esperaba (`contacto_esperado`): no se guarda nada, ni un contacto nuevo.
    #[error("el teléfono es de otro contacto")]
    ContactoDistinto,
    #[error("la empresa no existe")]
    EmpresaNoExiste,
    /// Una empresa suspendida no admite cambios.
    #[error("la empresa está suspendida")]
    EmpresaSuspendida,
    /// La base no respondió: se puede reintentar.
    #[error(transparent)]
    Almacen(#[from] ErrorAlmacen),
}

/// Registrar que una persona aceptó recibir mensajes al llenar una landing. La implementa el servicio de comandos de contactos y
/// la conecta `apps/api`; la usa seguimiento al registrar a quien llega de un anuncio.
pub trait RegistrarAceptacionDeLanding: Send + Sync {
    /// En UNA sola transacción: busca o crea el contacto con ese teléfono (como [`BuscarOCrearContacto`], idempotente, también a la
    /// vez) y registra su aceptación: agrega al historial una fila «aceptó» por cada cobertura de `cubre`, todas con la misma
    /// versión, texto e IP (la fuente es `landing`; quien se había dado de baja y vuelve a aceptar queda aceptado otra vez: es una
    /// fila nueva y la baja anterior no se toca, decisión del dueño del 2026-12-16; la misma versión, texto e IP ya vigentes de una
    /// cobertura no se repiten), rellena el nombre si el contacto no tenía y suma el correo si no es de otro contacto. Un correo que
    /// ya es de otro contacto se ignora sin error, para no revelar de quién es. Deja su fila de auditoría (autor: el sistema) sin
    /// nombre, correo, IP ni texto. Si algo falla no queda nada, ni el contacto nuevo: nunca hay un contacto sin su aceptación.
    /// Devuelve el id del contacto.
    ///
    /// **El teléfono va en E.164**, igual que en [`BuscarOCrearContacto::buscar_o_crear_por_telefono`].
    fn registrar_aceptacion_de_landing(
        &self,
        empresa: EmpresaId,
        telefono: &str,
        aceptacion: AceptacionDeLanding,
    ) -> impl Future<Output = Result<ContactoId, ErrorAceptacion>> + Send;
}
