//! Lista cerrada de archivos del kit. Ni las fuentes del diseñador ni un nombre libre se resuelven en disco.
use std::io::{Cursor, Read};
use zip::{CompressionMethod, ZipArchive};

/// La portada admite hasta 1,5 MB y las demás páginas hasta 500 KB.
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
    let tope = if entrada == "index.html" {
        1536 * 1024
    } else {
        500 * 1024
    };
    let mut zip = ZipArchive::new(Cursor::new(bytes)).ok()?;
    let f = zip.by_name(entrada).ok()?;
    if f.compression() != CompressionMethod::Stored || f.size() > tope {
        return None;
    }
    let mut contenido = Vec::new();
    f.take(tope + 1).read_to_end(&mut contenido).ok()?;
    (contenido.len() as u64 <= tope).then_some((contenido, "text/html".into()))
}
