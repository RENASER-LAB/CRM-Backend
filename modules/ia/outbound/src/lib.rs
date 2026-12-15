//! Conexiones de IA de cada empresa, rutas por tarea, la cola de trabajos y los adaptadores de modelos (Rig y el puente chatgpt).
//! Adaptadores de salida: SQLx, migraciones y clientes externos.

pub mod errores;
pub mod puente;
pub mod rig_texto;

pub use errores::ErrorArmado;
pub use puente::PuenteImagen;
pub use rig_texto::{ConectarModelo, RigTexto, SesionesChatgpt};
