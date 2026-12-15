//! Dominio de IA: las conexiones de cada empresa (suscripción o clave de API), las rutas que dicen qué conexión y qué
//! modelo usa cada tarea, la cola de trabajos largos con sus estados y los topes de un trabajo. No conoce HTTP, base de
//! datos ni proveedores (ARCH-01) y no lee la hora: la recibe como parámetro (ARCH-05).

mod conexion;
mod ruta;
mod topes;
mod trabajo;
mod valores;

pub use conexion::{Conexion, DatosConexion, Disponibilidad, ESPERA_SIN_CUPO_POR_DEFECTO, ErrorConexion};
pub use ruta::{DatosRuta, ErrorRuta, MotivoSinRuta, Ruta, elegir_ruta};
pub use topes::{Consumido, ErrorTopes, TopeSuperado, Topes};
pub use trabajo::{
    DatosTrabajo, ErrorTrabajo, EstadoTrabajo, MAX_BYTES_ENTRADA, MAX_CLAVE, MotivoFallo, NuevoTrabajo, Toma,
    Trabajo,
};
pub use valores::{ConexionId, EstadoConexion, Metodo, Orden, Proveedor, TareaIa, TrabajoId};
