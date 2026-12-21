//! Los adaptadores de salida de aprobar y publicar (spec 023): la escritura y la cola en PostgreSQL, la lectura de vistas (CQRS),
//! el simulador de la red (el único adaptador de la red en esta fase) y los puentes a chats y empresas.

mod cola;
mod escritura;
mod filas;
mod lectura;
mod otros;
mod red_simulada;

pub use cola::ColaSalidasPg;
pub use escritura::EscrituraSalidaPg;
pub use lectura::LecturaSalidasPg;
pub use otros::{CanalesDeChats, ZONA_POR_DEFECTO};
pub use red_simulada::{Falla, RedSimulada, fallas_desde_json};
