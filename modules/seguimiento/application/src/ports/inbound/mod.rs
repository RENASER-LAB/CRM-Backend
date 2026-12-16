//! Puertos de entrada: `comandos` cambia datos y `consultas` solo lee.

mod comandos;
mod consultas;

pub use comandos::{
    CambiarAsesor, ComandosSeguimiento, CrearOportunidad, MoverDeEtapa, RegistrarInteraccion,
};
pub use consultas::{ConsultasSeguimiento, FiltroBandeja, FiltroKanban};
