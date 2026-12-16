//! Lo que viaja en la entrada del trabajo de la cola: el pedido de la persona más quién lo hizo y el id de la publicación
//! que se va a crear. Es JSON versionado (`version`): cambiar su forma sin romper los trabajos ya encolados exige subir la
//! versión. Lo escribe `pedido` y lo lee `procesar`; las tres formas de producir (`carrusel`, `post`, `flyer`) lo reciben.

use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// Versión del formato de la entrada del trabajo, para poder cambiarlo sin romper los trabajos ya encolados.
pub const VERSION_ENTRADA: u8 = 1;

/// Los datos de un evento para el flyer: lo escribe el equipo y el sistema los pone tal cual en la lámina (datos críticos).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DatosEvento {
    pub titulo: String,
    pub fecha: Option<String>,
    pub hora: Option<String>,
    pub lugar: Option<String>,
    pub precio: Option<String>,
    pub ponente: Option<String>,
    pub inscripcion: Option<String>,
    /// «taller», «evento»…: cómo se nombra en el prompt del flyer.
    pub tipo: Option<String>,
    pub descripcion: Option<String>,
}

/// Lo que viaja en la entrada del trabajo: el pedido más quién lo hizo y el id de la publicación que se va a crear. Es
/// público porque el trabajador la pasa a quien produce ([`super::ProducirPublicacion`]); su forma es interna del módulo.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EntradaTrabajo {
    pub version: u8,
    pub publicacion: Uuid,
    pub solicitado_por: Uuid,
    pub marca: Uuid,
    pub formato: String,
    pub plataforma: String,
    pub tema: String,
    pub brief: Option<String>,
    pub laminas: Option<u8>,
    pub evento: Option<DatosEvento>,
    pub id_pedido: String,
}
