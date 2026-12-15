//! Conexiones de IA de cada empresa, rutas por tarea, la cola de trabajos y los adaptadores de modelos (Rig y el puente chatgpt).
//! Casos de uso y puertos de entrada y salida.

pub mod ports;

pub use ports::proveedores::{Destino, ErrorProveedor, ProveedorImagen, ProveedorTexto};
