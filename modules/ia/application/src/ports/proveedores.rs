//! Puertos de salida hacia los modelos de IA, partidos por intención (ISP): uno para texto (con o sin esquema JSON y con
//! imágenes para visión) y otro para imagen. Los implementa `ia-outbound` (Rig `chatgpt` y el puente `chatgpt`); en las
//! pruebas del caso de uso, dobles con el mismo contrato (LSP). Hablan con los tipos de `ia-api` y no conocen a Rig ni a
//! reqwest (ARCH-01).

use ia_api::{Consumo, ErrorIa, ImagenGenerada, PedidoImagen, PedidoTexto, RespuestaTexto};
use ia_domain::Embedding;
use std::future::Future;
use time::OffsetDateTime;

/// A qué conexión y modelo va una llamada. Lo decide el caso de uso con la ruta (`ia_rutas`) y la conexión elegida; el
/// proveedor solo lo obedece.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Destino {
    /// Nombre del modelo tal como lo entiende el proveedor (`gpt-image-2`, el modelo de texto de la ruta).
    pub modelo: String,
    /// Referencia al secreto de la conexión (`conexiones_ia.secreto_ref`): nunca el secreto mismo. Cada adaptador la
    /// resuelve a su manera (una carpeta de sesión de ChatGPT, por ejemplo).
    pub referencia_secreto: String,
}

/// Por qué falló una llamada a un proveedor. Sin secretos ni el texto crudo del proveedor. [`ErrorIa`] lo recibe por
/// [`From`], así el caso de uso lo propaga con `?`.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ErrorProveedor {
    /// Se acabó el cupo del plan o de la clave; `vuelve_en` solo si el proveedor dijo cuándo.
    #[error("se acabó el cupo de la conexión de IA")]
    SinCupo { vuelve_en: Option<OffsetDateTime> },
    /// La sesión o la credencial de la conexión no sirve: la reconecta una persona.
    #[error("la sesión de la cuenta de IA venció")]
    SesionVencida,
    /// El proveedor no respondió dentro del tiempo máximo.
    #[error("la IA no respondió a tiempo")]
    Tiempo,
    /// El proveedor rechazó o falló el pedido por otro motivo (red, 5xx, configuración).
    #[error("el proveedor de IA falló")]
    Proveedor,
    /// La respuesta llegó pero no cumple lo pedido (esquema JSON roto, imagen que no es PNG).
    #[error("la respuesta de la IA no cumple el formato pedido")]
    SalidaInvalida,
}

impl From<ErrorProveedor> for ErrorIa {
    /// Une cada motivo del proveedor con su variante de [`ErrorIa`], la que ven los demás módulos.
    fn from(error: ErrorProveedor) -> Self {
        match error {
            ErrorProveedor::SinCupo { vuelve_en } => ErrorIa::SinCupo { vuelve_en },
            ErrorProveedor::SesionVencida => ErrorIa::SesionVencida,
            ErrorProveedor::Tiempo => ErrorIa::Tiempo,
            ErrorProveedor::Proveedor => ErrorIa::Proveedor,
            ErrorProveedor::SalidaInvalida => ErrorIa::SalidaInvalida,
        }
    }
}

/// Pedir texto a un modelo.
pub trait ProveedorTexto: Send + Sync {
    /// Manda `pedido` al `destino`: `instrucciones` van como mensaje de sistema, `entrada` como mensaje del usuario con
    /// las `imagenes` (visión) y, si hay `esquema_json`, la respuesta sale ya validada contra él. Ignora `marca` y
    /// `tarea`: elegir ruta y conexión es del caso de uso. Devuelve el texto y el consumo de tokens.
    fn texto(
        &self,
        destino: &Destino,
        pedido: &PedidoTexto,
    ) -> impl Future<Output = Result<RespuestaTexto, ErrorProveedor>> + Send;
}

/// Pedir una imagen a un modelo.
pub trait ProveedorImagen: Send + Sync {
    /// Genera con `pedido.prompt` y sus `referencias` en el tamaño `ancho`x`alto`, y devuelve un PNG con su consumo.
    /// Ignora `marca`: elegir ruta y conexión es del caso de uso.
    fn imagen(
        &self,
        destino: &Destino,
        pedido: &PedidoImagen,
    ) -> impl Future<Output = Result<ImagenGenerada, ErrorProveedor>> + Send;
}

/// Los vectores de unos textos, en el mismo orden, con su consumo.
#[derive(Debug, Clone, PartialEq)]
pub struct VectoresCalculados {
    pub vectores: Vec<Embedding>,
    pub consumo: Consumo,
}

/// Volver vectores unos textos (embeddings, spec 025). Lo implementa el adaptador de Rig con la clave de API de OpenAI; en
/// pruebas, un doble con vectores deterministas.
pub trait ProveedorEmbeddings: Send + Sync {
    /// Un vector por texto, en el mismo orden, con el modelo del `destino`. Cada vector ya viene validado
    /// ([`Embedding`]): si el proveedor devuelve otra dimensión, es [`ErrorProveedor::SalidaInvalida`].
    fn embeber(
        &self,
        destino: &Destino,
        textos: &[String],
    ) -> impl Future<Output = Result<VectoresCalculados, ErrorProveedor>> + Send;
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn cada_motivo_pasa_a_su_variante_de_error_ia() {
        let hora = OffsetDateTime::UNIX_EPOCH;
        assert_eq!(
            ErrorIa::from(ErrorProveedor::SinCupo {
                vuelve_en: Some(hora)
            }),
            ErrorIa::SinCupo {
                vuelve_en: Some(hora)
            }
        );
        assert_eq!(
            ErrorIa::from(ErrorProveedor::SesionVencida),
            ErrorIa::SesionVencida
        );
        assert_eq!(ErrorIa::from(ErrorProveedor::Tiempo), ErrorIa::Tiempo);
        assert_eq!(ErrorIa::from(ErrorProveedor::Proveedor), ErrorIa::Proveedor);
        assert_eq!(
            ErrorIa::from(ErrorProveedor::SalidaInvalida),
            ErrorIa::SalidaInvalida
        );
    }
}
