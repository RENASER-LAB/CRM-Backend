//! Dominio de IA: las conexiones de cada empresa (suscripción o clave de API), las rutas que dicen qué conexión y qué
//! modelo usa cada tarea, la cola de trabajos largos con sus estados, los topes de un trabajo las reglas de una búsqueda
//! en la biblioteca y sus documentos con el troceo y los vectores (spec 025). No conoce HTTP, base de datos ni proveedores (ARCH-01) y no lee la hora: la recibe como parámetro
//! (ARCH-05).

mod biblioteca;
mod conexion;
mod documentos;
mod ruta;
mod topes;
mod trabajo;
mod troceo;
mod valores;

pub use biblioteca::{
    Consulta, ErrorConsulta, LimiteBusqueda, MAX_CARACTERES_CONSULTA, MAX_FRAGMENTOS,
    MAX_FRAGMENTOS_POR_FUENTE, MIN_CARACTERES_CONSULTA,
};
pub use conexion::{Conexion, DatosConexion, Disponibilidad, ESPERA_SIN_CUPO_POR_DEFECTO, ErrorConexion};
pub use documentos::{
    CambioNoPermitido, DIMENSION_EMBEDDING, DatosDocumento, Embedding, ErrorDocumento, ErrorEmbedding,
    K_POR_DEFECTO, MAX_BYTES_DOCUMENTO, MAX_DOCUMENTOS_EMPRESA, MAX_FRAGMENTOS_DOCUMENTO,
    MAX_INTENTOS_EMBEDDINGS, MAX_ROLES_DOCUMENTO, NuevoDocumento, RolesDocumento, como_fuente,
    espera_reintento,
};
pub use ruta::{DatosRuta, ErrorRuta, MotivoSinRuta, Ruta, elegir_ruta};
pub use topes::{Consumido, ErrorTopes, TopeSuperado, Topes};
pub use trabajo::{
    DatosTrabajo, ErrorTrabajo, EstadoTrabajo, MAX_BYTES_ENTRADA, MAX_CLAVE, MotivoFallo, NuevoTrabajo, Toma,
    Trabajo,
};
pub use troceo::{ConfigTroceo, ErrorTexto, MAX_CARACTERES_DOCUMENTO, normalizar, trocear};
pub use valores::{
    ConexionId, DocumentoId, EstadoConexion, EstadoDocumento, Metodo, MotivoFalloDocumento, Orden, Proveedor,
    TareaIa, TrabajoId,
};
