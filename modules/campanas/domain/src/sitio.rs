//! Solo las rutas que produce el kit pueden usar una huella de contenido como versión.
use sha2::{Digest, Sha256};

/// Un nombre simple, un grupo de archivos y una huella de 64 dígitos en minúsculas.
pub fn activo(ruta: &str) -> Option<(&str, &'static str)> {
    let mut partes = ruta.strip_prefix("v/")?.split('/');
    let (huella, grupo, archivo) = (partes.next()?, partes.next()?, partes.next()?);
    let (nombre, extension) = archivo.rsplit_once('.')?;
    if partes.next().is_some()
        || nombre.is_empty()
        || !nombre
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"-_".contains(&c))
        || huella.len() != 64
        || !huella
            .bytes()
            .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
    {
        return None;
    }
    let tipo = match (grupo, extension) {
        ("medios", "jpg") => "image/jpeg",
        ("medios", "webp") => "image/webp",
        ("medios", "mp4") => "video/mp4",
        ("sitio", "css") => "text/css",
        ("sitio", "js") => "text/javascript",
        ("sitio", "woff2") => "font/woff2",
        _ => return None,
    };
    Some((huella, tipo))
}

/// El lector compara los bytes con la versión pedida antes de permitir caché larga.
pub fn huella_activo(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}
