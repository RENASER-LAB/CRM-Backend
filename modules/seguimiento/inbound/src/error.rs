//! Lo que comparten los handlers de los dos lados: la traducción del error del caso de uso a HTTP.

use plataforma::http::ErrorHttp;
use seguimiento_application::ErrorSeguimiento;

/// Traduce el error del caso de uso a su código HTTP y a un mensaje en español.
pub(crate) fn a_http(e: ErrorSeguimiento) -> ErrorHttp {
    match e {
        ErrorSeguimiento::DatoInvalido(d) => ErrorHttp::dato_invalido(d.campo, d.motivo),
        ErrorSeguimiento::EmpresaNoExiste => ErrorHttp::no_existe("La empresa no existe."),
        ErrorSeguimiento::EmpresaSuspendida => ErrorHttp::conflicto(
            "empresa_suspendida",
            "La empresa está suspendida: reactívala para hacer cambios.",
        ),
        ErrorSeguimiento::NoExiste => ErrorHttp::no_existe("Eso no existe en el seguimiento de la empresa."),
        ErrorSeguimiento::ConflictoVersion => ErrorHttp::conflicto(
            "conflicto_version",
            "Lo que quieres cambiar ya cambió desde que lo leíste. Vuelve a leerlo y repite el cambio.",
        ),
        ErrorSeguimiento::YaHayUnaAbierta(id) => {
            let mensaje = "Ese contacto ya tiene una oportunidad abierta en esa marca: sigue con ella, o ciérrala antes de abrir otra.";
            match id {
                Some(id) => ErrorHttp::conflicto_con_existente("ya_existe", mensaje, id.valor()),
                // Es de otro asesor y quien pregunta no la ve: se dice que choca, no cuál es (018-R19).
                None => ErrorHttp::conflicto("ya_existe", mensaje),
            }
        }
        ErrorSeguimiento::TareaCancelada => ErrorHttp::conflicto(
            "tarea_cancelada",
            "Esa tarea se canceló porque la oportunidad se cerró: ya no hay que hacerla.",
        ),
        ErrorSeguimiento::SinPermiso => ErrorHttp::sin_permiso(),
        ErrorSeguimiento::Almacen(a) => a.into(),
    }
}
