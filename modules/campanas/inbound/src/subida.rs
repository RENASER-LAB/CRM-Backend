//! Lectura de un único archivo sin cambiar el contrato HTML directo de B1.
use axum::{
    body::to_bytes,
    extract::{FromRequest, Multipart, Request},
    http::header,
};
use campanas_application::{MAX_PAGINA, MAX_ZIP};
use plataforma::http::ErrorHttp;

/// Convierte un rechazo del multipart en un error público sin repetir cabeceras del cliente.
fn invalido() -> ErrorHttp {
    ErrorHttp::dato_invalido("pagina", "Envía un único archivo HTML o ZIP.")
}

/// Detecta el MIME declarado, sin aceptar prefijos de otros tipos.
fn tipo(valor: &str) -> Result<(&'static str, usize), ErrorHttp> {
    let t = valor
        .split(';')
        .next()
        .unwrap_or_default()
        .trim()
        .to_ascii_lowercase();
    match t.as_str() {
        "text/html" => Ok(("text/html", MAX_PAGINA)),
        "application/zip" | "application/x-zip-compressed" => Ok(("application/zip", MAX_ZIP)),
        _ => Err(invalido()),
    }
}

/// Respeta el límite de cada formato durante la lectura y rechaza formularios con varios archivos.
pub(crate) async fn leer(req: Request) -> Result<(&'static str, Vec<u8>), ErrorHttp> {
    let cabecera = req
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .ok_or_else(invalido)?;
    if !cabecera
        .split(';')
        .next()
        .is_some_and(|t| t.trim().eq_ignore_ascii_case("multipart/form-data"))
    {
        let (tipo, max) = tipo(cabecera)?;
        let cuerpo = to_bytes(req.into_body(), max)
            .await
            .map_err(|_| ErrorHttp::demasiado_grande())?;
        return Ok((tipo, cuerpo.to_vec()));
    }
    let mut multi = Multipart::from_request(req, &()).await.map_err(|_| invalido())?;
    let mut campo = multi
        .next_field()
        .await
        .map_err(|_| invalido())?
        .ok_or_else(invalido)?;
    let (tipo, max) = tipo(campo.content_type().ok_or_else(invalido)?)?;
    let mut bytes = Vec::new();
    while let Some(trozo) = campo.chunk().await.map_err(|_| invalido())? {
        if trozo.len() > max - bytes.len() {
            return Err(ErrorHttp::demasiado_grande());
        }
        bytes.extend_from_slice(&trozo);
    }
    drop(campo);
    if multi.next_field().await.map_err(|_| invalido())?.is_some() {
        return Err(invalido());
    }
    Ok((tipo, bytes))
}
