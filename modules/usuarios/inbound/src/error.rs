//! Lo que comparten los handlers de los dos lados: la traducción del error del caso de uso a HTTP.

use plataforma::http::ErrorHttp;
use usuarios_application::ErrorUsuarios;

/// 403 de la regla del Administrador (issue #45): lo comparten las seis acciones que dan o quitan el rol de Administrador o
/// manejan a uno, que son de usuarios (agregar, cambiar de rol, suspender y reactivar) y de invitaciones (invitar y reenviar).
pub(crate) fn solo_administrador() -> ErrorHttp {
    ErrorHttp::prohibido(
        "solo_administrador",
        "Solo un Administrador de la empresa puede manejar el rol de Administrador: darlo o quitarlo, o suspender y reactivar a uno.",
    )
}

/// Traduce el error del caso de uso a su código HTTP y a un mensaje en español.
pub(crate) fn a_http(e: ErrorUsuarios) -> ErrorHttp {
    match e {
        ErrorUsuarios::DatoInvalido(d) => ErrorHttp::dato_invalido(d.campo, d.motivo),
        ErrorUsuarios::EmpresaNoExiste => ErrorHttp::no_existe("La empresa no existe."),
        ErrorUsuarios::EmpresaSuspendida => ErrorHttp::conflicto(
            "empresa_suspendida",
            "La empresa está suspendida: reactívala para hacer cambios.",
        ),
        ErrorUsuarios::NoExiste => ErrorHttp::no_existe("Esa persona no está en la empresa."),
        ErrorUsuarios::RolNoEncontrado => ErrorHttp::no_existe("Ese rol no existe en la empresa."),
        ErrorUsuarios::RolProtegido => ErrorHttp::regla_no_cumplida(
            "rol_protegido",
            "Los permisos del Administrador no se pueden cambiar: la empresa siempre necesita quien la maneje.",
        ),
        ErrorUsuarios::YaEsMiembro => ErrorHttp::conflicto("ya_existe", "Esa persona ya está en la empresa."),
        ErrorUsuarios::RolNoExiste => ErrorHttp::dato_invalido("rol_id", "Ese rol no existe en la empresa."),
        ErrorUsuarios::ConflictoVersion => ErrorHttp::conflicto(
            "conflicto_version",
            "Lo que quieres cambiar ya cambió desde que lo leíste. Vuelve a leerlo y repite el cambio.",
        ),
        ErrorUsuarios::SinPermiso => ErrorHttp::sin_permiso(),
        ErrorUsuarios::SoloAdministrador => solo_administrador(),
        ErrorUsuarios::SobreSiMismo => ErrorHttp::prohibido(
            "no_sobre_si_mismo",
            "No puedes cambiarte el rol ni suspenderte a ti mismo: pídeselo a otro Administrador.",
        ),
        ErrorUsuarios::UltimoAdministrador => ErrorHttp::conflicto(
            "ultimo_administrador",
            "La empresa no puede quedarse sin un Administrador activo: nombra a otro antes de cambiar o suspender a este.",
        ),
        ErrorUsuarios::Almacen(a) => a.into(),
    }
}
