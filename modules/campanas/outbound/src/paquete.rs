//! Lista cerrada de archivos del kit. Ni las fuentes del diseñador ni un nombre libre se resuelven en disco.
use std::io::{Cursor, Read};
use zip::{CompressionMethod, ZipArchive};

/// Admite solo los dos nombres que escribe el conversor. No expone las capturas ni los originales.
fn medio(ruta: &str) -> Option<(&str, u64)> {
    let nombre = ruta.strip_prefix("medios/video-")?;
    let (n, tipo, limite) = if let Some(n) = nombre.strip_suffix(".mp4") {
        (n, "video/mp4", 30 * 1024 * 1024)
    } else {
        (nombre.strip_suffix("-poster.jpg")?, "image/jpeg", 1024 * 1024)
    };
    (!n.starts_with('0') && !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit())).then_some((tipo, limite))
}

/// La portada admite hasta 1,5 MB y las demás páginas hasta 500 KB.
pub fn recurso_web(bytes: Vec<u8>, tipo: String, ruta: &str) -> Option<(Vec<u8>, String)> {
    let entrada = match ruta {
        "index.html" => "index.html",
        "registro/" | "registro/index.html" => "registro/index.html",
        "gracias/" | "gracias/index.html" => "gracias/index.html",
        "privacidad/" | "privacidad/index.html" => "privacidad/index.html",
        _ if medio(ruta).is_some() => ruta,
        _ => return None,
    };
    if tipo == "text/html" {
        return (entrada == "index.html").then_some((bytes, tipo));
    }
    if tipo != "application/zip" || bytes.len() > 30 * 1024 * 1024 {
        return None;
    }
    let (mime, tope) = medio(entrada).unwrap_or((
        "text/html",
        if entrada == "index.html" {
            1536 * 1024
        } else {
            500 * 1024
        },
    ));
    let mut zip = ZipArchive::new(Cursor::new(bytes)).ok()?;
    let f = zip.by_name(entrada).ok()?;
    if f.compression() != CompressionMethod::Stored || f.size() > tope {
        return None;
    }
    let mut contenido = Vec::new();
    f.take(tope + 1).read_to_end(&mut contenido).ok()?;
    (contenido.len() as u64 <= tope).then_some((contenido, mime.into()))
}

/// Solo para el historial autenticado. Los paquetes anteriores a la 038 ya incluían sus estilos en la portada.
pub(super) fn vista_guardada(bytes: Vec<u8>) -> Option<Vec<u8>> {
    if bytes.len() > 30 * 1024 * 1024 {
        return None;
    }
    let mut zip = ZipArchive::new(Cursor::new(bytes)).ok()?;
    let privada = "_fuentes/vistas/index.html";
    let ruta = if zip.index_for_name(privada).is_some() {
        privada
    } else {
        "index.html"
    };
    let f = zip.by_name(ruta).ok()?;
    let limite = 1536 * 1024;
    if f.compression() != CompressionMethod::Stored || f.size() > limite {
        return None;
    }
    let mut html = Vec::new();
    f.take(limite + 1).read_to_end(&mut html).ok()?;
    (html.len() as u64 <= limite).then_some(html)
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use std::io::Write;
    use zip::{ZipWriter, write::SimpleFileOptions};

    /// Incluso si aparece en el paquete, el material del informe privado no es un recurso público.
    #[test]
    fn medios_del_kit() -> Result<(), Box<dyn std::error::Error>> {
        // Aceptación: 033-R4 033-R12
        // Seguridad: solo salen por HTTP los derivados del video y el HTML del kit.
        let mut escritor = ZipWriter::new(Cursor::new(Vec::new()));
        let rutas = [
            "medios/video-12.mp4",
            "medios/video-12-poster.jpg",
            "_fuentes/capturas/pagina-390.png",
            "medios/video-12/../12.mp4",
            "medios/video-01.mp4",
            "medios/video-12.jpg",
        ];
        for ruta in rutas {
            escritor.start_file(
                ruta,
                SimpleFileOptions::default().compression_method(CompressionMethod::Stored),
            )?;
            escritor.write_all(b"medio")?;
        }
        let zip = escritor.finish()?.into_inner();
        let abrir = |ruta| recurso_web(zip.clone(), "application/zip".into(), ruta);
        assert_eq!(abrir(rutas[0]), Some((b"medio".to_vec(), "video/mp4".into())));
        assert_eq!(abrir(rutas[1]), Some((b"medio".to_vec(), "image/jpeg".into())));
        for ruta in &rutas[2..] {
            assert!(abrir(ruta).is_none());
        }
        Ok(())
    }
}
