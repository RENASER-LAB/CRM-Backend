//! Lo único del módulo de conversaciones que otros módulos pueden usar: la cola de salida de mensajes del equipo, encolar una plantilla
//! de WhatsApp y la consulta de canales. La cola la usará quien envíe por WhatsApp (todavía no existe), directo y sin pasar por HTTP.
//! Ninguna operación recibe un actor: quien llama ya decidió el permiso. Cada operación de la cola es de UNA línea (un número de
//! WhatsApp): quien lee la cola de una línea no ve ni confirma los mensajes de otra. Los canales los lee, por ejemplo, publicaciones. La
//! conecta `apps/api`.

use kernel::{CanalId, ConversacionId, EmpresaId, ErrorAlmacen, MarcaId, MensajeId};
use std::future::Future;
use std::time::Duration;
use uuid::Uuid;

/// Cuántos canales trae como máximo [`ConsultaCanales::de_marca`].
pub const TOPE_DE_CANALES: usize = 200;

/// La red social o el servicio al que pertenece un canal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Plataforma {
    Facebook,
    Instagram,
    Tiktok,
    Whatsapp,
}

impl Plataforma {
    /// El código estable de la plataforma, el mismo que guarda la base y que viaja por HTTP.
    pub const fn codigo(self) -> &'static str {
        match self {
            Self::Facebook => "facebook",
            Self::Instagram => "instagram",
            Self::Tiktok => "tiktok",
            Self::Whatsapp => "whatsapp",
        }
    }

    /// Lo contrario de [`Plataforma::codigo`]; `None` si no es una plataforma conocida.
    pub fn desde_codigo(codigo: &str) -> Option<Self> {
        [Self::Facebook, Self::Instagram, Self::Tiktok, Self::Whatsapp]
            .into_iter()
            .find(|p| p.codigo() == codigo)
    }
}

/// Si el canal está en uso. Los canales no se borran: se desconectan.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EstadoCanal {
    Conectado,
    Desconectado,
}

impl EstadoCanal {
    /// El código estable del estado.
    pub const fn codigo(self) -> &'static str {
        match self {
            Self::Conectado => "conectado",
            Self::Desconectado => "desconectado",
        }
    }

    /// Lo contrario de [`EstadoCanal::codigo`]; `None` si no es un estado conocido.
    pub fn desde_codigo(codigo: &str) -> Option<Self> {
        [Self::Conectado, Self::Desconectado]
            .into_iter()
            .find(|e| e.codigo() == codigo)
    }
}

/// Un canal tal como lo ven los otros módulos: sin secretos ni detalles de la base.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CanalPublico {
    pub id: CanalId,
    /// La marca a la que sirve; vacío si sirve a toda la empresa.
    pub marca_id: Option<MarcaId>,
    pub plataforma: Plataforma,
    pub nombre: String,
    /// El id de la cuenta en Meta o TikTok (el teléfono, en WhatsApp).
    pub id_externo: String,
    pub estado: EstadoCanal,
    /// Si lo que sale por este canal lo aprueba Coordinación.
    pub requiere_autorizacion: bool,
    /// Con qué autorización de Meta o TikTok se publica; el dueño de esa tabla la enlaza.
    pub integracion_id: Option<Uuid>,
}

/// Lectura de los canales de una empresa para otros módulos. Cada operación es UNA sentencia fijada a la empresa (seguridad por
/// fila): un canal de otra empresa no aparece. No lleva actor: quien llama ya decidió el permiso. La implementa
/// `conversaciones-outbound`.
pub trait ConsultaCanales: Send + Sync {
    /// Los canales de una marca, por nombre, hasta [`TOPE_DE_CANALES`].
    fn de_marca(
        &self,
        empresa: EmpresaId,
        marca: MarcaId,
    ) -> impl Future<Output = Result<Vec<CanalPublico>, ErrorAlmacen>> + Send;

    /// Todos los canales de la empresa, de cualquier marca y plataforma, por plataforma y nombre, hasta [`TOPE_DE_CANALES`].
    fn de_empresa(
        &self,
        empresa: EmpresaId,
    ) -> impl Future<Output = Result<Vec<CanalPublico>, ErrorAlmacen>> + Send;

    /// Un canal de la empresa; `None` si no existe o es de otra.
    fn canal(
        &self,
        empresa: EmpresaId,
        canal: CanalId,
    ) -> impl Future<Output = Result<Option<CanalPublico>, ErrorAlmacen>> + Send;
}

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
    /// Los valores con que se llena la plantilla, en orden (`{{1}}`, `{{2}}`…); los aplica quien envía. Vacío si no lleva.
    pub variables: Vec<String>,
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

/// La cola de salida de la empresa. La implementa el servicio de mensajería (`ServicioMensajeria`) y la conecta `apps/api`.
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

/// Por qué no se pudo encolar una plantilla.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ErrorEncolarPlantilla {
    #[error("la empresa no existe")]
    EmpresaNoExiste,
    #[error("la empresa está suspendida")]
    EmpresaSuspendida,
    /// La marca no tiene un canal de WhatsApp conectado.
    #[error("la marca no tiene un número de WhatsApp conectado")]
    SinNumero,
    /// El número de la marca no tiene una plantilla aprobada con ese nombre.
    #[error("la plantilla no existe en el número de la marca o no está aprobada")]
    PlantillaNoDisponible,
    /// El teléfono no se puede leer como número internacional.
    #[error("el teléfono no es un número internacional válido")]
    TelefonoInvalido,
    /// Las variables no cumplen su regla (hasta 20, de 1 a 1024 caracteres cada una).
    #[error("variables: {0}")]
    VariablesInvalidas(String),
    /// La clave de idempotencia no cumple su regla (de 1 a 200 caracteres, sin caracteres de control).
    #[error("clave: {0}")]
    ClaveInvalida(String),
    #[error(transparent)]
    Almacen(#[from] ErrorAlmacen),
}

/// Encolar una plantilla de WhatsApp aprobada para un teléfono, como mensaje del `sistema`: lo envía quien lee la cola de salida
/// ([`SalidaDeMensajes`]). La usan los recordatorios y las confirmaciones de otros módulos. No lleva actor: quien llama ya decidió.
pub trait EncolarPlantilla: Send + Sync {
    /// Elige el número de la marca (su canal de WhatsApp conectado más antiguo; sin ninguno, [`ErrorEncolarPlantilla::SinNumero`]),
    /// busca o crea el contacto de `telefono` (con `contactos-api`), abre o reutiliza su chat en ese número y deja en la cola un
    /// mensaje del `sistema` con la plantilla `plantilla` (por nombre) y sus `variables`. La plantilla tiene que estar aprobada en
    /// ese número ([`ErrorEncolarPlantilla::PlantillaNoDisponible`]); si hay varios idiomas aprobados, va el primero por idioma. Deja
    /// su fila de auditoría como `sistema`, con el chat y la plantilla, sin el teléfono ni las variables. Devuelve el id del mensaje.
    ///
    /// **Idempotencia (`clave`):** con `Some(clave)`, el mismo par (empresa, clave) devuelve siempre el mismo [`MensajeId`] y no
    /// encola otro, aunque los pedidos lleguen a la vez (lo decide un índice único parcial en la base); la clave identifica el pedido,
    /// así que un reintento con otro teléfono o variables devuelve el mensaje original. Una clave inválida es
    /// [`ErrorEncolarPlantilla::ClaveInvalida`]. Con `None` no es idempotente: dos llamadas dejan dos mensajes y quien reintenta debe
    /// guardar el [`MensajeId`] devuelto.
    fn encolar(
        &self,
        empresa: EmpresaId,
        marca: MarcaId,
        telefono: &str,
        plantilla: &str,
        variables: Vec<String>,
        clave: Option<&str>,
    ) -> impl Future<Output = Result<MensajeId, ErrorEncolarPlantilla>> + Send;
}

/// Solo los identificadores del canal conectado que envió un aviso firmado.
pub trait UbicarCanal: Send + Sync {
    /// Entrega la empresa y el canal conectado que coinciden con la red y la cuenta externa.
    fn empresa_del_canal(
        &self,
        plataforma: Plataforma,
        externo: &str,
    ) -> impl Future<Output = Result<Option<(EmpresaId, CanalId)>, ErrorAlmacen>> + Send;
}
