//! Lo que comparten los handlers de los dos lados: la traducción del error del caso de uso a HTTP.

use contactos_application::ErrorContactos;
use plataforma::http::ErrorHttp;

/// Traduce el error del caso de uso a su código HTTP y a un mensaje en español.
pub(crate) fn a_http(e: ErrorContactos) -> ErrorHttp {
    match e {
        ErrorContactos::DatoInvalido(d) => ErrorHttp::dato_invalido(d.campo, d.motivo),
        ErrorContactos::EmpresaNoExiste => ErrorHttp::no_existe("La empresa no existe."),
        ErrorContactos::EmpresaSuspendida => ErrorHttp::conflicto(
            "empresa_suspendida",
            "La empresa está suspendida: reactívala para hacer cambios.",
        ),
        ErrorContactos::NoExiste => ErrorHttp::no_existe("Ese contacto no existe en la empresa."),
        ErrorContactos::IdentidadRepetida => ErrorHttp::conflicto(
            "ya_existe",
            "Ya hay un contacto con ese teléfono, correo o id de WhatsApp en la empresa.",
        ),
        ErrorContactos::DocumentoRepetido => {
            ErrorHttp::conflicto("ya_existe", "Ya hay un contacto con ese documento en la empresa.")
        }
        ErrorContactos::ConflictoVersion => ErrorHttp::conflicto(
            "conflicto_version",
            "Lo que quieres cambiar ya cambió desde que lo leíste. Vuelve a leerlo y repite el cambio.",
        ),
        ErrorContactos::SinPermiso => ErrorHttp::sin_permiso(),
        ErrorContactos::Almacen(a) => a.into(),
    }
}
