//! Aprobar y publicar (spec 023): los comandos de Coordinación y de quien programa ([`ServicioSalida`]), las consultas
//! ([`ServicioConsultasSalida`]) y el publicador del trabajador ([`Publicador`]). Todo pasa por puertos: la red es un simulador en
//! esta fase y nunca se llama a Meta ni a TikTok.

mod acceso;
mod consultas;
mod decision;
mod destinos;
mod publicador;
mod reglas;
mod servicio;

pub use consultas::ServicioConsultasSalida;
pub use decision::motivo_en_palabras;
pub use destinos::MAX_DESTINOS;
pub use publicador::{ConfigPublicador, DIAS_DE_MEDICION, ModoPublicacion, Publicador, ResultadoPublicar};
pub use servicio::{AlmacenSalida, ServicioSalida};
