//! Dominio de notificaciones: el envío de un correo con sus datos válidos, cuántas veces se intentó y qué se decide tras
//! cada intento (enviado, reintentar con espera o fallido). No conoce HTTP, base de datos, SMTP ni runtime (ARCH-01), y
//! no lee la hora: la espera es una duración que aplica el adaptador (ARCH-05).

mod envio;
mod reintentos;
mod valores;

pub use envio::{DatosEnvio, Envio, EnvioId, EstadoEnvio, NuevoEnvio};
pub use reintentos::{Decision, FalloEnvio, MOTIVO_SIN_INTENTOS, Motivo, PoliticaReintentos};
pub use valores::{Asunto, Clave, Correo, Cuerpo, ErrorDato, NombreDestinatario};
