//! Errores de los casos de uso del agente: los de pedir una publicación (los ve quien pide) y los de producirla (los ve
//! el trabajador, que decide si el trabajo falla o espera). Ninguno lleva secretos ni el texto crudo del modelo. Los usan
//! `pedido`, `procesar` y los formatos de `producir`.

use crate::ports::outbound::{ErrorGuardarImagen, ErrorModelo, ErrorRender, MotivoFallo};
use kernel::ErrorAlmacen;
use publicaciones_domain::ErrorPublicacion;
use time::OffsetDateTime;

/// Qué impidió pedir la publicación.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ErrorPedido {
    /// La persona no puede pedir publicaciones en esa empresa. Se responde como «no existe» (404) si está fuera de la empresa.
    #[error("sin permiso para pedir publicaciones")]
    SinPermiso,
    /// La empresa, o la marca dentro de ella, no existe (o es de otra empresa): se oculta.
    #[error("la marca no existe")]
    Oculto,
    /// La marca está archivada: no se piden publicaciones para ella.
    #[error("la marca está archivada")]
    MarcaArchivada,
    /// Un dato del pedido no sirve: qué campo y por qué.
    #[error("{campo}: {motivo}")]
    Invalido { campo: &'static str, motivo: String },
    #[error(transparent)]
    Almacen(#[from] ErrorAlmacen),
}

/// Qué impidió producir la publicación.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ErrorProducir {
    /// Se acabó el cupo de la conexión de IA: el trabajo espera; no es un fallo.
    #[error("se acabó el cupo de la conexión de IA")]
    SinCupo { vuelve_en: Option<OffsetDateTime> },
    /// La sesión de la cuenta de IA venció: la reconecta una persona.
    #[error("la sesión de la cuenta de IA venció")]
    SesionVencida,
    /// El trabajo pasó uno de sus topes.
    #[error("el trabajo superó su tope de {0}")]
    TopeSuperado(Tope),
    /// La marca ya no existe o está archivada.
    #[error("la marca ya no está disponible")]
    MarcaNoDisponible,
    /// El cliente no configuró la regla de la red para esta marca y formato (el código no inventa topes).
    #[error("no hay regla de red configurada para esta marca, red y formato")]
    SinReglaDeRed,
    /// La biblioteca no devolvió ningún fragmento para el tema.
    #[error("la biblioteca no devolvió fragmentos para el tema")]
    SinFuentes,
    /// El modelo no dio una respuesta válida ni en el reintento.
    #[error("el modelo no dio una respuesta válida en «{paso}»: {motivo}")]
    SalidaInvalida { paso: &'static str, motivo: String },
    /// Una lámina no pasó el control de calidad ni con el reintento: no se entrega.
    #[error("la lámina {lamina} no pasó el control de calidad: {motivo}")]
    ControlDeCalidad { lamina: u16, motivo: String },
    /// El pedido no tiene los datos que ese formato exige (por ejemplo, un flyer sin evento).
    #[error("el pedido no sirve para ese formato: {0}")]
    PedidoIncompleto(String),
    /// El servicio de plantillas no pudo dibujar.
    #[error("render: {0}")]
    Render(#[from] ErrorRender),
    /// El modelo falló por otra razón (sin ruta, tiempo, proveedor).
    #[error("la IA falló: {0}")]
    Modelo(ErrorModelo),
    /// El dominio rechazó lo que armó el arnés.
    #[error(transparent)]
    Dominio(#[from] ErrorPublicacion),
    /// No se pudo guardar la publicación o su imagen.
    #[error("no se pudo guardar: {0}")]
    Guardado(String),
    #[error(transparent)]
    Almacen(#[from] ErrorAlmacen),
}

/// El tope que pasó el trabajo.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tope {
    Pasos,
    Imagenes,
    Tiempo,
}

impl std::fmt::Display for Tope {
    /// El nombre del tope en palabras para el motivo.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Pasos => "pasos",
            Self::Imagenes => "imágenes",
            Self::Tiempo => "tiempo",
        })
    }
}

impl From<ErrorModelo> for ErrorProducir {
    /// Cupo y sesión son casos propios (el trabajador los trata distinto); el resto va como fallo del modelo.
    fn from(e: ErrorModelo) -> Self {
        match e {
            ErrorModelo::SinCupo { vuelve_en } => Self::SinCupo { vuelve_en },
            ErrorModelo::SesionVencida => Self::SesionVencida,
            otro => Self::Modelo(otro),
        }
    }
}

impl From<ErrorGuardarImagen> for ErrorProducir {
    /// Un archivo que no sirve es un fallo de guardado; el almacén caído, un error del almacén.
    fn from(e: ErrorGuardarImagen) -> Self {
        match e {
            ErrorGuardarImagen::Almacen(a) => Self::Almacen(a),
            otro => Self::Guardado(otro.to_string()),
        }
    }
}

impl ErrorProducir {
    /// El motivo con el que la cola cierra un trabajo fallido. El cupo no llega aquí: el trabajador lo deja esperando.
    pub fn motivo_de_cola(&self) -> MotivoFallo {
        match self {
            Self::SesionVencida => MotivoFallo::SesionVencida,
            Self::SinCupo { .. } => MotivoFallo::LimitePlan,
            Self::TopeSuperado(Tope::Tiempo) | Self::Modelo(ErrorModelo::Tiempo) => MotivoFallo::Tiempo,
            Self::Modelo(ErrorModelo::SinRuta) => MotivoFallo::ModeloNoDisponible,
            _ => MotivoFallo::Otro,
        }
    }
}
