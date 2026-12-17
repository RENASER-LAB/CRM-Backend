//! El error que comparten los dos lados de las invitaciones.

use crate::ports::outbound::ErrorGuardarInvitacion;
use kernel::ErrorAlmacen;
use usuarios_domain::{ErrorDato, TopeDeCorreo};

/// Por qué falló un caso de uso de invitaciones.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ErrorInvitaciones {
    #[error(transparent)]
    DatoInvalido(#[from] ErrorDato),
    #[error("la empresa no existe")]
    EmpresaNoExiste,
    #[error("la empresa está suspendida")]
    EmpresaSuspendida,
    #[error("el actor no tiene permiso")]
    SinPermiso,
    /// Dar el rol de Administrador sin ser Administrador de la empresa ni admin-plataforma (issue #45).
    #[error("solo un Administrador da el rol de Administrador")]
    SoloAdministrador,
    /// Se pasó un tope contra el abuso del correo: no se mandó nada (ni correo ni cuenta de Keycloak).
    #[error(transparent)]
    Tope(#[from] TopeDeCorreo),
    #[error("el rol no existe en la empresa")]
    RolNoExiste,
    #[error("la persona ya está en la empresa")]
    YaEsMiembro,
    #[error("ya hay una invitación pendiente para ese correo")]
    YaHayPendiente,
    #[error("la invitación no existe en la empresa")]
    NoExiste,
    #[error("la invitación ya no está pendiente")]
    NoPendiente,
    /// Aceptar: el token no sirve (vencido, anulado, usado, de otro correo o inexistente). Una sola variante a propósito: no
    /// se revela por qué.
    #[error("la invitación no es válida")]
    NoValida,
    /// Invitar con contraseña sin cuenta de servicio de Keycloak configurada.
    #[error("no hay cuenta de servicio de Keycloak configurada")]
    CuentasNoConfiguradas,
    /// La invitación quedó guardada, pero la cuenta de Keycloak o el correo no salieron: se repite con «reenviar».
    #[error("la invitación quedó guardada pero no se pudo mandar")]
    EnvioFallido,
    #[error(transparent)]
    Almacen(#[from] ErrorAlmacen),
}

impl From<ErrorGuardarInvitacion> for ErrorInvitaciones {
    /// Pasa el error del almacén a uno del caso de uso.
    fn from(e: ErrorGuardarInvitacion) -> Self {
        match e {
            ErrorGuardarInvitacion::YaEsMiembro => Self::YaEsMiembro,
            ErrorGuardarInvitacion::YaHayPendiente => Self::YaHayPendiente,
            ErrorGuardarInvitacion::RolNoExiste => Self::RolNoExiste,
            ErrorGuardarInvitacion::NoExiste => Self::NoExiste,
            ErrorGuardarInvitacion::NoPendiente => Self::NoPendiente,
            ErrorGuardarInvitacion::SoloAdministrador => Self::SoloAdministrador,
            ErrorGuardarInvitacion::Tope(t) => Self::Tope(t),
            ErrorGuardarInvitacion::Almacen(a) => Self::Almacen(a),
        }
    }
}
