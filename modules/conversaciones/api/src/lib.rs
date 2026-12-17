//! Lo único del módulo de conversaciones que otros módulos pueden usar: encolar una plantilla de WhatsApp y la consulta de canales.
//! Ninguna operación recibe un actor: quien llama ya decidió el permiso. Los canales los lee, por ejemplo, publicaciones. La
//! conecta `apps/api`. (El envío real de la cola de salida se escribirá cuando se conecte WhatsApp.)

use kernel::{CanalId, EmpresaId, ErrorAlmacen, MarcaId, MensajeId};
use std::future::Future;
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

    /// Un canal de la empresa; `None` si no existe o es de otra.
    fn canal(
        &self,
        empresa: EmpresaId,
        canal: CanalId,
    ) -> impl Future<Output = Result<Option<CanalPublico>, ErrorAlmacen>> + Send;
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

/// Encolar una plantilla de WhatsApp aprobada para un teléfono, como mensaje del `sistema`: lo enviará quien conecte WhatsApp
/// (la cola de salida). La usan los recordatorios y las confirmaciones de otros módulos. No lleva actor: quien llama ya decidió.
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
