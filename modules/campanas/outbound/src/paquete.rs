//! Lista cerrada de archivos del kit. Ni las fuentes del diseñador ni un nombre libre se resuelven en disco.
use std::io::{Cursor, Read};
use zip::{CompressionMethod, ZipArchive};

/// La entrada de una página nunca puede exceder los 500 KB del kit.
pub fn recurso_web(bytes: Vec<u8>, tipo: String, ruta: &str) -> Option<(Vec<u8>, String)> {
    let entrada = match ruta {
        "index.html" => "index.html",
        "registro/" | "registro/index.html" => "registro/index.html",
        "gracias/" | "gracias/index.html" => "gracias/index.html",
        "privacidad/" | "privacidad/index.html" => "privacidad/index.html",
        _ => return None,
    };
    if tipo == "text/html" {
        return (entrada == "index.html").then_some((bytes, tipo));
    }
    if tipo != "application/zip" || bytes.len() > 30 * 1024 * 1024 {
        return None;
    }
    let mut zip = ZipArchive::new(Cursor::new(bytes)).ok()?;
    let f = zip.by_name(entrada).ok()?;
    if f.compression() != CompressionMethod::Stored || f.size() > 500 * 1024 {
        return None;
    }
    let mut contenido = Vec::new();
    f.take(500 * 1024 + 1).read_to_end(&mut contenido).ok()?;
    (contenido.len() <= 500 * 1024).then_some((contenido, "text/html".into()))
}
