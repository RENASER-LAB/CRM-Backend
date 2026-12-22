//! Lo que comparten los handlers de los dos lados: la traducción del error del caso de uso a HTTP. Nunca expone detalles
//! internos: lo del almacén pasa por la conversión común de `plataforma`, que los deja en las trazas.

use plataforma::http::ErrorHttp;
use publicaciones_application::ports::inbound::ErrorConsultas;
use publicaciones_application::use_cases::ErrorPedido;

/// Traduce el error de pedir a su código HTTP y a un mensaje en español. Quien no puede pedir 403; lo ajeno, 404.
pub(crate) fn pedido_a_http(e: ErrorPedido) -> ErrorHttp {
    match e {
        ErrorPedido::SinPermiso => ErrorHttp::sin_permiso(),
        ErrorPedido::Oculto => ErrorHttp::no_existe("La marca no existe."),
        ErrorPedido::MarcaArchivada => ErrorHttp::conflicto(
            "marca_archivada",
            "La marca está archivada: actívala para pedirle publicaciones.",
        ),
        ErrorPedido::Invalido { campo, motivo } => ErrorHttp::dato_invalido(campo, motivo),
        ErrorPedido::Almacen(a) => a.into(),
    }
}

/// Traduce el error de ver o listar a su código HTTP y a un mensaje en español.
pub(crate) fn consulta_a_http(e: ErrorConsultas) -> ErrorHttp {
    match e {
        ErrorConsultas::SinPermiso => ErrorHttp::sin_permiso(),
        ErrorConsultas::Oculto => ErrorHttp::no_existe("La empresa no existe."),
        ErrorConsultas::NoExiste => ErrorHttp::no_existe("La publicación no existe."),
        ErrorConsultas::ImagenNoExiste => ErrorHttp::no_existe("La imagen no existe."),
        ErrorConsultas::PedidoNoExiste => ErrorHttp::no_existe("El pedido no existe."),
        ErrorConsultas::Invalido { campo, motivo } => ErrorHttp::dato_invalido(campo, motivo),
        ErrorConsultas::Almacen(a) => a.into(),
    }
}
