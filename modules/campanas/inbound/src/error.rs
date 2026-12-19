//! La traducción de los errores de campañas a HTTP (plan §8): dato inválido 422 con su campo; versión vieja, campaña publicada,
//! paso fuera de orden y lo que falta para publicar, 409 con su código; lo ajeno, 404; sin permiso, 403.

use campanas_application::{ErrorDeCampanas, ErrorRegla};
use plataforma::http::ErrorHttp;

/// Traduce el error del caso de uso.
pub(crate) fn a_http(e: ErrorDeCampanas) -> ErrorHttp {
    match e {
        ErrorDeCampanas::Regla(r) => de_regla(r),
        ErrorDeCampanas::NoExiste => ErrorHttp::no_existe("Eso no existe en las campañas de la empresa."),
        ErrorDeCampanas::SinPermiso => ErrorHttp::sin_permiso(),
        ErrorDeCampanas::EmpresaSuspendida => ErrorHttp::conflicto(
            "empresa_suspendida",
            "La empresa está suspendida: reactívala para hacer cambios.",
        ),
        ErrorDeCampanas::Aprobacion(m) => ErrorHttp::conflicto("aprobar_bloqueada", m),
        ErrorDeCampanas::Version => ErrorHttp::conflicto(
            "conflicto_version",
            "La campaña cambió desde que la leíste: vuelve a cargarla y repite el cambio.",
        ),
        ErrorDeCampanas::DireccionRepetida => ErrorHttp::conflicto(
            "direccion_repetida",
            "Ese dominio y esa ruta ya son de otra landing.",
        ),
        ErrorDeCampanas::PaginaInvalida(m) => ErrorHttp::dato_invalido("pagina", m),
        ErrorDeCampanas::NoSePuedeComprobar(m) => ErrorHttp::conflicto("no_se_puede_comprobar", m),
        ErrorDeCampanas::Almacen(a) => ErrorHttp::from(a),
    }
}

/// Traduce una regla del dominio.
fn de_regla(r: ErrorRegla) -> ErrorHttp {
    match r {
        ErrorRegla::Dato { campo, motivo } => ErrorHttp::dato_invalido(campo, motivo),
        ErrorRegla::CampanaPublicada => ErrorHttp::conflicto(
            "campana_publicada",
            "La campaña ya no está en borrador: sus datos no se editan (el cuestionario sí).",
        ),
        ErrorRegla::PasoFueraDeOrden(n) => ErrorHttp::conflicto(
            "paso_fuera_de_orden",
            format!("Ese paso todavía no toca: falta el paso {n}."),
        ),
        ErrorRegla::FaltaParaPublicar(motivos) => {
            ErrorHttp::conflicto("falta_para_publicar", motivos.join(" "))
        }
        ErrorRegla::Transicion { desde, hacia } => ErrorHttp::conflicto(
            "transicion_invalida",
            format!("La campaña no pasa de {desde} a {hacia}."),
        ),
    }
}
