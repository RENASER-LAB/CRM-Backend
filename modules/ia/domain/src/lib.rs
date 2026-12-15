//! Dominio de IA: las conexiones de cada empresa (suscripción o clave de API), las rutas que dicen qué conexión y qué
//! modelo usa cada tarea, la cola de trabajos largos con sus estados, los topes de un trabajo y las reglas de una búsqueda
//! en la biblioteca. No conoce HTTP, base de datos ni proveedores (ARCH-01) y no lee la hora: la recibe como parámetro
//! (ARCH-05).

mod biblioteca;
mod conexion;
mod ruta;
mod topes;
mod trabajo;
mod valores;

pub use biblioteca::{
    Consulta, ErrorConsulta, LimiteBusqueda, MAX_CARACTERES_CONSULTA, MAX_FRAGMENTOS,
    MAX_FRAGMENTOS_POR_FUENTE, MIN_CARACTERES_CONSULTA,
};
pub use conexion::{Conexion, DatosConexion, Disponibilidad, ESPERA_SIN_CUPO_POR_DEFECTO, ErrorConexion};
pub use ruta::{DatosRuta, ErrorRuta, MotivoSinRuta, Ruta, elegir_ruta};
pub use topes::{Consumido, ErrorTopes, TopeSuperado, Topes};
pub use trabajo::{
    DatosTrabajo, ErrorTrabajo, EstadoTrabajo, MAX_BYTES_ENTRADA, MAX_CLAVE, MotivoFallo, NuevoTrabajo, Toma,
    Trabajo,
};
pub use valores::{ConexionId, EstadoConexion, Metodo, Orden, Proveedor, TareaIa, TrabajoId};
