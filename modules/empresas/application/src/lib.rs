//! Casos de uso de empresas y sus puertos. No conoce HTTP ni la base (ARCH-01): habla con el almacén por los puertos
//! de salida y lo llaman por el puerto de entrada.

pub mod ports;
pub mod use_cases;
pub mod vista;

pub use ports::inbound::{CasosEmpresas, CrearEmpresa, EditarEmpresa, FiltroEmpresas};
pub use use_cases::{ErrorEmpresas, ServicioEmpresas};
pub use vista::EmpresaVista;
