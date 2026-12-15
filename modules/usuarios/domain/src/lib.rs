//! Dominio de usuarios: la persona (una sola aunque trabaje en varias empresas), sus roles en cada empresa y su
//! membresía. No conoce HTTP, base de datos ni runtime (ARCH-01).

mod miembro;
mod permisos;
mod valores;

pub use miembro::{EstadoMembresia, Miembro, NuevoMiembro, ROLES_BASE, Rol, roles_base_que_faltan};
pub use permisos::permisos_iniciales;
pub use valores::{Correo, ErrorDato, NombrePersona};
