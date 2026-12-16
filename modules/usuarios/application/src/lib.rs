//! Casos de uso de usuarios (personas, roles y membresías de cada empresa), partidos en comandos (cambian datos, pasan
//! por el dominio) y consultas (solo leen y devuelven vistas). No conoce HTTP ni la base (ARCH-01).

pub mod ports;
pub mod use_cases;
pub mod vista;

pub use ports::inbound::{
    AgregarPersona, CambiarPermisos, CambiarRol, ComandosMarcasDePersona, ComandosUsuarios,
    ConsultasUsuarios, FiltroMiembros,
};
pub use use_cases::{
    ErrorUsuarios, ServicioComandosMarcasDePersona, ServicioComandosUsuarios, ServicioConsultasUsuarios,
};
pub use vista::{MiembroVista, PermisoVista, PermisosRolVista, RolVista};
