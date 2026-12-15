//! Casos de uso de usuarios: personas, roles y membresías de cada empresa. No conoce HTTP ni la base (ARCH-01).

pub mod ports;
pub mod use_cases;
pub mod vista;

pub use ports::inbound::{AgregarPersona, CambiarRol, CasosUsuarios, FiltroMiembros};
pub use use_cases::{ErrorUsuarios, ServicioUsuarios};
pub use vista::{MiembroVista, RolVista};
