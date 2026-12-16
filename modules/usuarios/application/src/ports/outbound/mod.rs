//! Puertos de salida, partidos por lado y por intención (ISP). `escritura` es de los comandos, `lectura` de las
//! consultas (una consulta nunca usa uno de `escritura`) y `empresa` de los dos. Los implementa `usuarios-outbound`; en
//! las pruebas, un doble en memoria con el mismo contrato (LSP).

mod empresa;
mod escritura;
mod invitaciones;
mod lectura;

pub use empresa::{ConsultaEmpresa, EstadoEmpresa};
pub use escritura::{ErrorGuardar, GuardarMiembro, GuardarPermisosRol, GuardarRolesBase};
pub use invitaciones::{
    AltaInvitacion, BuscarInvitacion, CuentasDeAcceso, DatosDelCorreo, EnviarInvitacion,
    ErrorCorreoInvitacion, ErrorCuentas, ErrorGuardarInvitacion, GeneradorDeTokens, GuardarInvitacion,
    InvitacionGuardada, Reloj,
};
pub use lectura::{
    LeerInvitaciones, LeerMiembros, LeerPermisosRol, LeerRoles, PersonasGlobales, TOPE_PENDIENTES,
};
