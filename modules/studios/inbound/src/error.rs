//! La traducción del error de los casos de uso a HTTP. Nunca expone detalles internos: lo del almacén pasa por la conversión
//! común de `plataforma`, que los deja en las trazas. La usan `comandos` y `consultas`.

use plataforma::http::ErrorHttp;
use studios_application::ports::inbound::ErrorStudios;

/// Código estable del 409 cuando un material del pedido no tiene permiso de uso vigente (041-R5).
const MATERIAL_SIN_PERMISO: &str = "material_sin_permiso_de_uso";

/// Traduce el error a su código HTTP y a un mensaje en español. Sin permiso 403; lo ajeno, 404; un dato malo, 422; un
/// choque de estado, versión o permiso de uso, 409; un servicio caído, 503.
pub(crate) fn a_http(e: ErrorStudios) -> ErrorHttp {
    match e {
        ErrorStudios::SinPermiso => ErrorHttp::sin_permiso(),
        ErrorStudios::Oculto => ErrorHttp::no_existe("La empresa no existe."),
        ErrorStudios::NoExiste => ErrorHttp::no_existe("No existe."),
        ErrorStudios::Invalido { campo, motivo } => ErrorHttp::dato_invalido(campo, motivo),
        ErrorStudios::MarcaArchivada => ErrorHttp::conflicto(
            "marca_archivada",
            "La marca está archivada: actívala para producir videos.",
        ),
        ErrorStudios::SinPermisoDeUso(_) => ErrorHttp::conflicto(
            MATERIAL_SIN_PERMISO,
            "Un material del pedido no tiene permiso de uso vigente.",
        ),
        ErrorStudios::Conflicto(codigo, mensaje) => ErrorHttp::conflicto(codigo, mensaje),
        ErrorStudios::NoDisponible(mensaje) => {
            ErrorHttp::no_disponible_con("servicio_no_disponible", mensaje)
        }
        ErrorStudios::Almacen(a) => a.into(),
    }
}
