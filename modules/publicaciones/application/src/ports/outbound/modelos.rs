//! Puertos de salida de la IA que usa el arnés del agente: redactar texto o JSON, juzgar una imagen y pintarla. El modelo
//! solo devuelve texto o imágenes (spec 012, plan §7): nunca escribe en la base. Los implementa `publicaciones-outbound`
//! llamando a la API pública del módulo de IA (que elige la ruta, la conexión y registra el consumo); en las pruebas del
//! arnés, un doble con respuestas guionadas. Los usa el caso de uso `producir`.

use kernel::{EmpresaId, ErrorAlmacen, MarcaId};
use std::future::Future;
use time::OffsetDateTime;

/// Una imagen que acompaña un pedido o que el modelo devolvió: su tipo (`image/png`) y sus bytes.
#[derive(Clone, PartialEq, Eq)]
pub struct Imagen {
    pub tipo_mime: String,
    pub bytes: Vec<u8>,
}

impl std::fmt::Debug for Imagen {
    /// Muestra el tipo y el tamaño, nunca los bytes.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Imagen")
            .field("tipo_mime", &self.tipo_mime)
            .field("bytes", &self.bytes.len())
            .finish()
    }
}

/// Por qué falló un pedido al modelo. Ninguna variante lleva secretos ni el texto crudo del proveedor.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ErrorModelo {
    /// Se acabó el cupo de la conexión: el trabajo espera (a `vuelve_en`, si se sabe) y nunca pasa solo a otra conexión.
    #[error("se acabó el cupo de la conexión de IA")]
    SinCupo { vuelve_en: Option<OffsetDateTime> },
    /// La sesión de la cuenta venció: la reconecta una persona.
    #[error("la sesión de la cuenta de IA venció")]
    SesionVencida,
    /// La empresa no tiene una conexión activa para esta tarea.
    #[error("no hay una conexión de IA activa para esta tarea")]
    SinRuta,
    /// El proveedor no respondió a tiempo.
    #[error("la IA no respondió a tiempo")]
    Tiempo,
    /// El proveedor falló o rechazó el pedido.
    #[error("el proveedor de IA falló")]
    Proveedor,
    /// La respuesta no cumple el formato pedido.
    #[error("la respuesta de la IA no cumple el formato pedido")]
    SalidaInvalida,
    /// La base o un servicio propio no respondió.
    #[error("el almacén no está disponible")]
    Almacen,
}

/// Pedido de texto: las instrucciones del prompt, el encargo (JSON en texto) y, si el modelo debe responder JSON, su esquema.
#[derive(Clone, PartialEq, Eq)]
pub struct PedidoRedaccion {
    pub marca: Option<MarcaId>,
    pub instrucciones: String,
    pub encargo: String,
    pub esquema_json: Option<String>,
}

impl std::fmt::Debug for PedidoRedaccion {
    /// Solo tamaños: el encargo puede traer datos de personas.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PedidoRedaccion")
            .field("marca", &self.marca)
            .field("instrucciones", &self.instrucciones.len())
            .field("encargo", &self.encargo.len())
            .field("esquema_json", &self.esquema_json.is_some())
            .finish()
    }
}

/// Pedido de juicio: como el de texto, más las imágenes que el juez mira (la primera es la que se revisa).
#[derive(Clone, PartialEq, Eq)]
pub struct PedidoJuicio {
    pub marca: Option<MarcaId>,
    pub instrucciones: String,
    pub encargo: String,
    pub esquema_json: Option<String>,
    pub imagenes: Vec<Imagen>,
}

impl std::fmt::Debug for PedidoJuicio {
    /// Solo tamaños y las imágenes sin sus bytes.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PedidoJuicio")
            .field("marca", &self.marca)
            .field("instrucciones", &self.instrucciones.len())
            .field("encargo", &self.encargo.len())
            .field("imagenes", &self.imagenes)
            .finish()
    }
}

/// Pedido de imagen: el prompt, las referencias (la lámina anterior o la que se corrige) y el tamaño en píxeles.
#[derive(Clone, PartialEq, Eq)]
pub struct PedidoPintura {
    pub marca: Option<MarcaId>,
    pub prompt: String,
    pub referencias: Vec<Imagen>,
    pub ancho: u32,
    pub alto: u32,
}

impl std::fmt::Debug for PedidoPintura {
    /// Solo el largo del prompt y las referencias sin sus bytes.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PedidoPintura")
            .field("marca", &self.marca)
            .field("prompt", &self.prompt.len())
            .field("referencias", &self.referencias)
            .field("ancho", &self.ancho)
            .field("alto", &self.alto)
            .finish()
    }
}

/// Redactar: el modelo devuelve texto (o JSON en texto). Es la tarea «texto» de la IA.
pub trait RedactarTexto: Send + Sync {
    /// Devuelve el texto tal como lo dio el modelo; el arnés lo valida.
    fn redactar(
        &self,
        empresa: EmpresaId,
        pedido: PedidoRedaccion,
    ) -> impl Future<Output = Result<String, ErrorModelo>> + Send;
}

/// Juzgar una imagen: el juez con visión (otra conexión que la que redacta). Es la tarea «análisis» de la IA.
pub trait JuzgarImagen: Send + Sync {
    /// Devuelve el informe del juez en texto (JSON); el código decide con él, no el modelo.
    fn juzgar(
        &self,
        empresa: EmpresaId,
        pedido: PedidoJuicio,
    ) -> impl Future<Output = Result<String, ErrorModelo>> + Send;
}

/// Pintar una imagen. Es la tarea «imagen» de la IA.
pub trait PintarImagen: Send + Sync {
    /// Devuelve el PNG.
    fn pintar(
        &self,
        empresa: EmpresaId,
        pedido: PedidoPintura,
    ) -> impl Future<Output = Result<Vec<u8>, ErrorModelo>> + Send;
}

/// Qué hace el modelo en un paso: las tres tareas de IA que usa el arnés (cada una tiene su ruta).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TareaDeModelo {
    /// Redactar (la tarea «texto»).
    Texto,
    /// Pintar (la tarea «imagen»).
    Imagen,
    /// Juzgar una imagen (la tarea «análisis»).
    Analisis,
}

/// Preguntar, sin gastar nada, si la empresa tiene con qué hacer una tarea. El arnés lo usa al empezar para no pintar
/// imágenes que después no se podrán juzgar.
pub trait ComprobarRutas: Send + Sync {
    /// `true` si hay una ruta para la tarea (de la marca o de la empresa) cuya conexión se podrá usar; `false` si no hay.
    fn tiene_ruta(
        &self,
        empresa: EmpresaId,
        marca: Option<MarcaId>,
        tarea: TareaDeModelo,
    ) -> impl Future<Output = Result<bool, ErrorAlmacen>> + Send;
}

/// Los cuatro juntos: lo que pide el arnés. Lo cumple todo tipo que tenga los cuatro puertos (el adaptador de IA).
pub trait Modelos: RedactarTexto + JuzgarImagen + PintarImagen + ComprobarRutas {}

impl<T: RedactarTexto + JuzgarImagen + PintarImagen + ComprobarRutas> Modelos for T {}
