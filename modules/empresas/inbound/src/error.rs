//! Lo que comparten los handlers de los dos lados: la traducción del error del caso de uso a HTTP.

use empresas_application::ErrorEmpresas;
use plataforma::http::ErrorHttp;

/// Traduce el error del caso de uso a su código HTTP y a un mensaje en español.
pub(crate) fn a_http(e: ErrorEmpresas) -> ErrorHttp {
    match e {
        ErrorEmpresas::DatoInvalido(d) => ErrorHttp::dato_invalido(d.campo, d.motivo),
        ErrorEmpresas::NoExiste => ErrorHttp::no_existe("La empresa no existe."),
        ErrorEmpresas::SlugRepetido => ErrorHttp::conflicto("ya_existe", "Ya hay una empresa con ese slug."),
        ErrorEmpresas::RucRepetido => ErrorHttp::conflicto("ya_existe", "Ya hay una empresa con ese RUC."),
        ErrorEmpresas::ConflictoVersion => ErrorHttp::conflicto(
            "conflicto_version",
            "La empresa cambió desde que la leíste. Vuelve a leerla y repite el cambio.",
        ),
        ErrorEmpresas::EmpresaSuspendida => ErrorHttp::conflicto(
            "empresa_suspendida",
            "La empresa está suspendida: reactívala para hacer cambios.",
        ),
        ErrorEmpresas::MarcaNoExiste => ErrorHttp::no_existe("La marca no existe."),
        ErrorEmpresas::MarcaRepetida => {
            ErrorHttp::conflicto("ya_existe", "Ya hay una marca con ese nombre en la empresa.")
        }
        ErrorEmpresas::MarcaConflictoVersion => ErrorHttp::conflicto(
            "conflicto_version",
            "La marca cambió desde que la leíste. Vuelve a leerla y repite el cambio.",
        ),
        ErrorEmpresas::SinPermiso => ErrorHttp::sin_permiso(),
        ErrorEmpresas::Almacen(a) => a.into(),
    }
}
