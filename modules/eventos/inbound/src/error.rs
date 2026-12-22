//! Lo que comparten los handlers: la traducción del error del caso de uso a HTTP.

use eventos_application::{ErrorDeEventos, ErrorEventos};
use plataforma::http::ErrorHttp;

/// Traduce el error del caso de uso a su código HTTP y a un mensaje en español. Lo ajeno (o de una marca que no se ve) es 404;
/// lo que choca con el estado (sin cupo, ya inscrito, cambió desde que se leyó) es 409.
pub(crate) fn a_http(e: ErrorDeEventos) -> ErrorHttp {
    match e {
        ErrorDeEventos::Regla(r) => del_dominio(r),
        ErrorDeEventos::EmpresaNoExiste => ErrorHttp::no_existe("La empresa no existe."),
        ErrorDeEventos::EmpresaSuspendida => ErrorHttp::conflicto(
            "empresa_suspendida",
            "La empresa está suspendida: reactívala para hacer cambios.",
        ),
        ErrorDeEventos::NoExiste => ErrorHttp::no_existe("Eso no existe en los eventos de la empresa."),
        ErrorDeEventos::SinPermiso => ErrorHttp::sin_permiso(),
        ErrorDeEventos::SinCupo => ErrorHttp::conflicto("sin_cupo", "No quedan cupos libres en esa fecha."),
        ErrorDeEventos::YaInscrito => {
            ErrorHttp::conflicto("ya_inscrito", "Esa persona ya está inscrita en esa fecha.")
        }
        ErrorDeEventos::YaEnEspera => {
            ErrorHttp::conflicto("ya_en_espera", "Esa persona ya está en la lista de espera.")
        }
        ErrorDeEventos::Conflicto => ErrorHttp::conflicto(
            "conflicto",
            "Cambió desde que lo leíste: vuelve a cargar y repite el cambio.",
        ),
        ErrorDeEventos::NoALaVenta => ErrorHttp::conflicto(
            "no_a_la_venta",
            "El evento no está a la venta: no admite inscripciones.",
        ),
        ErrorDeEventos::DatoInvalido(m) => ErrorHttp::dato_invalido("dato", m),
        ErrorDeEventos::Almacen(a) => a.into(),
    }
}

/// Traduce una regla del dominio: un dato mal escrito es 422 con su campo; lo demás choca con el estado y es 409.
fn del_dominio(e: ErrorEventos) -> ErrorHttp {
    match e {
        ErrorEventos::Dato { campo, motivo } => ErrorHttp::dato_invalido(campo, motivo),
        ErrorEventos::Transicion { .. } => ErrorHttp::conflicto("transicion_invalida", e.to_string()),
        ErrorEventos::InscripcionCancelada => {
            ErrorHttp::conflicto("inscripcion_cancelada", "La inscripción está cancelada.")
        }
        ErrorEventos::YaIngreso => ErrorHttp::conflicto(
            "ya_ingreso",
            "La persona ya ingresó: deshaz su llegada antes de cancelar.",
        ),
        ErrorEventos::ConDeuda => ErrorHttp::conflicto("con_deuda", "La persona todavía debe dinero."),
        ErrorEventos::YaOfrecida => {
            ErrorHttp::conflicto("ya_ofrecida", "Esa persona ya tiene una oferta de cupo vigente.")
        }
        ErrorEventos::Desborde => ErrorHttp::dato_invalido("cupos", e.to_string()),
    }
}
