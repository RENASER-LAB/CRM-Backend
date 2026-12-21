//! La traducción del error de aprobar y publicar a HTTP: 403 sin permiso, 404 lo ajeno, 409 el estado que no lo admite (con el
//! estado actual) o la decisión que ya ganó otra, 422 lo que falta para salir en palabras de negocio. Nunca expone detalles
//! internos: lo del almacén pasa por la conversión común de `plataforma`.

use plataforma::http::ErrorHttp;
use publicaciones_application::ports::inbound::salida::ErrorSalida;
use publicaciones_application::use_cases::motivo_en_palabras;

/// Traduce el error de un comando o una consulta de salida.
pub(crate) fn a_http(e: ErrorSalida) -> ErrorHttp {
    match e {
        ErrorSalida::SinPermiso => ErrorHttp::sin_permiso(),
        ErrorSalida::Oculto => ErrorHttp::no_existe("La empresa no existe."),
        ErrorSalida::NoExiste => ErrorHttp::no_existe("La publicación o el destino no existe."),
        ErrorSalida::EstadoDePublicacion(estado) => ErrorHttp::conflicto(
            "estado_no_lo_permite",
            format!("La publicación está en «{estado}»: no se puede hacer eso ahora."),
        ),
        ErrorSalida::EstadoDeDestino(estado) => ErrorHttp::conflicto(
            "estado_no_lo_permite",
            format!("El destino está en «{estado}»: no se puede hacer eso ahora."),
        ),
        ErrorSalida::DestinosCambiados => ErrorHttp::conflicto(
            "destinos_cambiados",
            "Los destinos cambiaron. Vuelve a revisarlos antes de aprobar.",
        ),
        ErrorSalida::YaDecidida => ErrorHttp::conflicto(
            "ya_decidida",
            "Otra persona decidió sobre esta publicación primero.",
        ),
        ErrorSalida::RequiereAprobacion(m) => {
            ErrorHttp::conflicto("requiere_aprobacion", motivo_en_palabras(m))
        }
        ErrorSalida::EmpresaSuspendida => ErrorHttp::conflicto(
            "empresa_suspendida",
            "La empresa está suspendida: no se puede cambiar nada.",
        ),
        ErrorSalida::NoPuedeSalir(faltas) => ErrorHttp::regla_no_cumplida(
            "no_puede_salir",
            faltas
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
                .join(" "),
        ),
        ErrorSalida::Invalido { campo, motivo } => ErrorHttp::dato_invalido(campo, motivo),
        ErrorSalida::Almacen(a) => a.into(),
    }
}
