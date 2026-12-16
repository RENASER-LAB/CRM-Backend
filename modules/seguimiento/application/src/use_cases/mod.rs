//! Los casos de uso de seguimiento, partidos por lado: `comandos` valida con el dominio y guarda; `consultas` lee vistas.
//! Comparten el error y la regla de acceso (el permiso, el estado de la empresa y el alcance).

mod acceso;
mod comandos;
mod consultas;
mod error;
mod registro;

pub use comandos::ServicioComandosSeguimiento;
pub use consultas::ServicioConsultasSeguimiento;
pub use error::ErrorSeguimiento;
