//! La traducción de los errores de anuncios a HTTP: un dato mal escrito es 422 con su campo; lo ajeno, 404; lo repetido, 409.

use anuncios_application::ErrorAnuncios;
use plataforma::http::ErrorHttp;

/// Traduce el error del caso de uso.
pub(crate) fn a_http(e: ErrorAnuncios) -> ErrorHttp {
    match e {
        ErrorAnuncios::Dato(d) => ErrorHttp::dato_invalido(d.campo, d.motivo),
        ErrorAnuncios::NoExiste => ErrorHttp::no_existe("Eso no existe en la empresa."),
        ErrorAnuncios::SinPermiso => ErrorHttp::sin_permiso(),
        ErrorAnuncios::EmpresaSuspendida => ErrorHttp::conflicto(
            "empresa_suspendida",
            "La empresa está suspendida: reactívala para hacer cambios.",
        ),
        ErrorAnuncios::Repetido => ErrorHttp::conflicto("ya_existe", "Ya está registrado."),
        ErrorAnuncios::PixelInvalido => ErrorHttp::dato_invalido(
            "pixel_recurso_id",
            "El Pixel no es un Pixel de Meta registrado en la empresa.",
        ),
        ErrorAnuncios::Almacen(a) => a.into(),
    }
}
