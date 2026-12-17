//! Casos de uso de usuarios (personas, roles y membresías de cada empresa), partidos en comandos (cambian datos, pasan
//! por el dominio) y consultas (solo leen y devuelven vistas). No conoce HTTP ni la base (ARCH-01).

pub mod ports;
pub mod use_cases;
pub mod vista;

pub use ports::inbound::{
    AgregarPersona, CambiarPermisos, CambiarRol, ComandosInvitaciones, ComandosMarcasDePersona,
    ComandosUsuarios, ConsultasInvitaciones, ConsultasUsuarios, FiltroMiembros, InvitarPersona,
};
pub use use_cases::{
    ErrorInvitaciones, ErrorUsuarios, ServicioComandosInvitaciones, ServicioComandosMarcasDePersona,
    ServicioComandosUsuarios, ServicioConsultasInvitaciones, ServicioConsultasUsuarios,
};
pub use usuarios_domain::{InvitacionId, TopeDeCorreo};
pub use vista::{AceptadaVista, InvitacionVista, MiembroVista, PermisoVista, PermisosRolVista, RolVista};
