//! Puertos de salida, partidos por lado y por intención (ISP). `escritura` es de los comandos, `lectura` de las
//! consultas (una consulta nunca usa uno de `escritura`) y `empresa` de los dos. Los implementa `usuarios-outbound`; en
//! las pruebas, un doble en memoria con el mismo contrato (LSP).

mod empresa;
mod escritura;
mod invitaciones;
mod lectura;
mod marcas;

pub use empresa::{ConsultaEmpresa, EstadoEmpresa};
pub use escritura::{
    ErrorGuardar, GuardarMarcasDePersona, GuardarMiembro, GuardarPermisosRol, GuardarRolesBase,
};
pub use invitaciones::{
    AltaInvitacion, BuscarInvitacion, CuentasDeAcceso, DatosDelCorreo, EnviarInvitacion,
    ErrorCorreoInvitacion, ErrorCuentas, ErrorGuardarInvitacion, GeneradorDeTokens, GuardarInvitacion,
    InvitacionGuardada, Reenvio, Reloj,
};
pub use lectura::{
    LeerInvitaciones, LeerMarcasDePersona, LeerMiembros, LeerPermisosRol, LeerRoles, PersonaConMarcas,
    PersonasGlobales, TOPE_PENDIENTES,
};
pub use marcas::{ConsultaMarcasDeEmpresa, SinMarcasActivas};
