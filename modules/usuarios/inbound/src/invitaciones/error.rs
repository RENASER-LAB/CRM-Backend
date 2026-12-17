//! Lo que comparten los handlers de los dos lados: la traducción del error del caso de uso a HTTP.

use crate::error::solo_administrador;
use plataforma::http::ErrorHttp;
use usuarios_application::{ErrorInvitaciones, TopeDeCorreo};

/// Traduce el error del caso de uso a su código HTTP y a un mensaje en español. Aceptar da UN solo error para todo lo que no
/// sirve (vencida, usada, anulada, de otro correo o desconocida), sin decir cuál.
pub(crate) fn a_http(e: ErrorInvitaciones) -> ErrorHttp {
    match e {
        ErrorInvitaciones::DatoInvalido(d) => ErrorHttp::dato_invalido(d.campo, d.motivo),
        ErrorInvitaciones::EmpresaNoExiste => ErrorHttp::no_existe("La empresa no existe."),
        ErrorInvitaciones::EmpresaSuspendida => ErrorHttp::conflicto(
            "empresa_suspendida",
            "La empresa está suspendida: reactívala para hacer cambios.",
        ),
        ErrorInvitaciones::SinPermiso => ErrorHttp::sin_permiso(),
        ErrorInvitaciones::SoloAdministrador => solo_administrador(),
        ErrorInvitaciones::Tope(t) => tope_de_correo(t),
        ErrorInvitaciones::RolNoExiste => {
            ErrorHttp::dato_invalido("rol_id", "Ese rol no existe en la empresa.")
        }
        ErrorInvitaciones::YaEsMiembro => {
            ErrorHttp::conflicto("ya_existe", "Esa persona ya está en la empresa.")
        }
        ErrorInvitaciones::YaHayPendiente => ErrorHttp::conflicto(
            "invitacion_pendiente",
            "Ya hay una invitación pendiente para ese correo: reenvíala o anúlala.",
        ),
        ErrorInvitaciones::NoExiste => ErrorHttp::no_existe("Esa invitación no existe en la empresa."),
        ErrorInvitaciones::NoPendiente => ErrorHttp::conflicto(
            "invitacion_cerrada",
            "Esa invitación ya se aceptó o se anuló: ya no se puede cambiar.",
        ),
        ErrorInvitaciones::NoValida => {
            ErrorHttp::no_existe("Esta invitación no es válida o ya no sirve. Pide que te la reenvíen.")
        }
        ErrorInvitaciones::CuentasNoConfiguradas => ErrorHttp::no_disponible_con(
            "cuentas_no_configuradas",
            "Todavía no se pueden invitar cuentas con contraseña: falta configurar la cuenta de servicio de Keycloak.",
        ),
        ErrorInvitaciones::EnvioFallido => ErrorHttp::no_disponible_con(
            "envio_fallido",
            "La invitación quedó guardada, pero no se pudo mandar. Reenvíala en unos minutos.",
        ),
        ErrorInvitaciones::Almacen(a) => a.into(),
    }
}

/// El 429 de cada tope contra el abuso del correo, con su código propio y qué hacer. No se mandó nada.
fn tope_de_correo(t: TopeDeCorreo) -> ErrorHttp {
    match t {
        TopeDeCorreo::DemasiadosEnvios => ErrorHttp::demasiadas_solicitudes(
            "demasiados_envios",
            "Esta invitación ya se mandó el máximo de veces. Anúlala e invita de nuevo si hace falta.",
        ),
        TopeDeCorreo::EnvioMuyReciente => ErrorHttp::demasiadas_solicitudes(
            "envio_muy_reciente",
            "Esta invitación se mandó hace menos de un minuto. Espera un minuto antes de reenviarla.",
        ),
        TopeDeCorreo::DemasiadasInvitaciones => ErrorHttp::demasiadas_solicitudes(
            "demasiadas_invitaciones",
            "La empresa ya creó el máximo de invitaciones de las últimas 24 horas. Vuelve a intentarlo más tarde.",
        ),
    }
}
