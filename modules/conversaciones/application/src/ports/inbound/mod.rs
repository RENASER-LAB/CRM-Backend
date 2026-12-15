//! Puertos de entrada, uno por lado: comandos del equipo, consultas del equipo y comandos del bot.

mod bot;
mod comandos;
mod consultas;

pub use bot::{ComandosBot, EntranteDelBot, MensajeDelBot, PedirPaseDelBot};
pub use comandos::{Anotar, ComandosChats, PasarChat, ResolverChat, ResponderChat};
pub use consultas::{ConsultasChats, FiltroBandeja, VerChat};
