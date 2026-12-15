//! Puerto de entrada: procesar la cola. Encolar es la API pública del módulo (`notificaciones_api::EncolarAviso`).

mod procesar;

pub use procesar::{ProcesarCola, ResumenLote};
