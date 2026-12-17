//! Dominio de usuarios: la persona (una sola aunque trabaje en varias empresas), sus roles en cada empresa y su
//! membresía. No conoce HTTP, base de datos ni runtime (ARCH-01).

mod administrador;
mod invitacion;
mod marcas;
mod miembro;
mod permisos;
mod valores;

pub use administrador::{Facultad, actua_sobre_si_mismo, es_rol_administrador};
pub use invitacion::{
    AccesoInvitado, ESPERA_ENTRE_ENVIOS, EstadoInvitacion, EstadoVisible, Invitacion, InvitacionId,
    MAX_ENVIOS_POR_INVITACION, MAX_INVITACIONES_POR_VENTANA, MotivoNoValida, NuevaInvitacion, TopeDeCorreo,
    VENTANA_DE_INVITACIONES, VIGENCIA_INVITACION,
};
pub use marcas::{MAX_MARCAS_POR_PERSONA, ROL_GERENCIA, marcas_pedidas, marcas_visibles};
pub use miembro::{EstadoMembresia, Miembro, NuevoMiembro, ROLES_BASE, Rol, roles_base_que_faltan};
pub use permisos::{RolConPermisos, permisos_iniciales};
pub use valores::{Correo, ErrorDato, NombrePersona};
