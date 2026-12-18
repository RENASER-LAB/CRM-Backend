//! La traducción del error de los casos de uso de documentos a HTTP, con un mensaje en español y sin detalles internos.

use ia_application::ErrorDocumentos;
use plataforma::http::ErrorHttp;

/// Cada error con su código: 422 dato inválido (con su campo), 413 demasiado grande, 404 empresa o documento ajeno, 409
/// empresa suspendida o estado que no admite el cambio, 422 tope de documentos, 403 sin permiso.
pub(crate) fn a_http(e: ErrorDocumentos) -> ErrorHttp {
    match e {
        ErrorDocumentos::DatoInvalido(d) => ErrorHttp::dato_invalido(d.campo, d.motivo),
        ErrorDocumentos::DemasiadoGrande => ErrorHttp::demasiado_grande(),
        ErrorDocumentos::EmpresaNoExiste => ErrorHttp::no_existe("La empresa no existe."),
        ErrorDocumentos::EmpresaSuspendida => ErrorHttp::conflicto(
            "empresa_suspendida",
            "La empresa está suspendida: reactívala para hacer cambios.",
        ),
        ErrorDocumentos::NoExiste => ErrorHttp::no_existe("Ese documento no existe en la empresa."),
        ErrorDocumentos::SinPermiso => ErrorHttp::sin_permiso(),
        ErrorDocumentos::TopeDeDocumentos => ErrorHttp::regla_no_cumplida(
            "tope_de_documentos",
            "La empresa llegó al máximo de documentos, incluidos los archivados.",
        ),
        ErrorDocumentos::EstadoNoPermite(estado) => ErrorHttp::conflicto(
            "estado_no_permite",
            format!(
                "El documento está {} y no admite ese cambio.",
                estado.como_texto()
            ),
        ),
        ErrorDocumentos::Almacen(a) => a.into(),
    }
}
