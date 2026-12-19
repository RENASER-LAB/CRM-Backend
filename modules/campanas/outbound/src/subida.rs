//! Lectura de una subida sin extraer al disco ni exponer las fuentes del generador.
use campanas_application::{ErrorArchivo, MAX_PAGINA, MAX_ZIP};
use std::io::{Cursor, Read};
use zip::{CompressionMethod, ZipArchive};

const DESCOMPRIMIDO: u64 = 100 * 1024 * 1024;
const MAX_ENTRADAS: usize = 500;

/// Un archivo ilegible, ambiguo o peligroso nunca se convierte en página vigente.
fn invalido() -> ErrorArchivo {
    ErrorArchivo::Invalido("Revisa el HTML o el ZIP con index.html y sus recursos.".into())
}

/// Aplica la lista cerrada del plan 024 §7 a nombres reales, sin normalizar rutas.
fn ruta_segura(nombre: &str) -> bool {
    nombre
        .strip_suffix('/')
        .unwrap_or(nombre)
        .split('/')
        .all(|parte| {
            !matches!(parte, "" | "." | "..")
                && parte
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || b"._@-".contains(&c))
        })
}

/// Valida todas las entradas antes de guardar el ZIP. Cuenta los bytes reales incluso si el directorio miente.
fn portada(bytes: &[u8]) -> Result<Vec<u8>, ErrorArchivo> {
    let mut zip = ZipArchive::new(Cursor::new(bytes)).map_err(|_| invalido())?;
    if zip.len() > MAX_ENTRADAS
        || zip.has_duplicate_names()
        || zip
            .decompressed_size()
            .is_none_or(|n| n > u128::from(DESCOMPRIMIDO))
        || zip.has_overlapping_files().map_err(|_| invalido())?
    {
        return Err(invalido());
    }
    let mut disponible = DESCOMPRIMIDO;
    let mut html = Vec::new();
    for i in 0..zip.len() {
        let f = zip.by_index(i).map_err(|_| invalido())?;
        let nombre = f.name().map_err(|_| invalido())?;
        if !ruta_segura(&nombre)
            || f.name_raw() != nombre.as_bytes()
            || f.enclosed_name().is_none()
            || f.is_symlink()
            || f.encrypted()
            || !matches!(
                f.compression(),
                CompressionMethod::Stored | CompressionMethod::Deflated
            )
        {
            return Err(invalido());
        }
        let indice = nombre == "index.html";
        let limite = if indice {
            disponible.min(MAX_PAGINA as u64)
        } else {
            disponible
        };
        let esperado = f.size();
        let mut lector = f.take(limite + 1);
        let n = if indice {
            std::io::copy(&mut lector, &mut html)
        } else {
            std::io::copy(&mut lector, &mut std::io::sink())
        }
        .map_err(|_| invalido())?;
        if n > limite || n != esperado {
            return Err(invalido());
        }
        disponible -= n;
    }
    Ok(html)
}

/// HTML directo o portada UTF-8 de un ZIP. La misma lectura alimenta detectores y montaje.
pub fn fuente(bytes: &[u8], tipo: &str) -> Result<String, ErrorArchivo> {
    let datos = match tipo {
        "text/html" if bytes.len() <= MAX_PAGINA => bytes.to_vec(),
        "application/zip" if bytes.len() <= MAX_ZIP => portada(bytes)?,
        _ => return Err(invalido()),
    };
    let html = String::from_utf8(datos).map_err(|_| invalido())?;
    if html.contains('\0') || !html.contains('<') || !html.contains('>') {
        return Err(invalido());
    }
    Ok(html)
}

/// Limita el trabajo de descompresión y análisis incluso si se cancela el pedido HTTP.
pub(crate) async fn procesar<T: Send + 'static>(
    tarea: impl FnOnce() -> Result<T, ErrorArchivo> + Send + 'static,
) -> Result<T, ErrorArchivo> {
    static TURNOS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(2);
    let turno = TURNOS
        .try_acquire()
        .map_err(|_| kernel::ErrorAlmacen::NoDisponible)?;
    tokio::task::spawn_blocking(move || {
        let _turno = turno;
        tarea()
    })
    .await
    .map_err(|_| kernel::ErrorAlmacen::NoDisponible)?
}

/// Verifica el formato y conserva el archivo exacto que recibirá el servicio de archivos.
pub async fn validar_subida(bytes: Vec<u8>, tipo: &'static str) -> Result<Vec<u8>, ErrorArchivo> {
    procesar(move || {
        fuente(&bytes, tipo)?;
        Ok(bytes)
    })
    .await
}
#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod pruebas {
    use super::*;
    use std::io::Write;
    use zip::{ZipWriter, write::SimpleFileOptions};

    /// Un paquete real con el método de compresión y el nombre que revisa cada prueba.
    fn paquete(nombre: &str, metodo: CompressionMethod) -> Vec<u8> {
        let mut z = ZipWriter::new(Cursor::new(Vec::new()));
        for ruta in ["index.html", nombre] {
            z.start_file(ruta, SimpleFileOptions::default().compression_method(metodo))
                .unwrap();
            z.write_all(b"<p>  Taller  </p>").unwrap();
        }
        z.finish().unwrap().into_inner()
    }

    /// Las dos formas de ZIP y el HTML directo mantienen espacios y rechazan los excesos.
    #[test]
    fn la_fuente_no_se_reserializa() {
        // Aceptación: 035-R1
        // Seguridad: nunca se acepta una ruta que escape de la raíz del ZIP.
        for metodo in [CompressionMethod::Stored, CompressionMethod::Deflated] {
            assert_eq!(
                fuente(&paquete("media/foto.jpg", metodo), "application/zip").unwrap(),
                "<p>  Taller  </p>"
            );
            assert!(fuente(&paquete("../foto.jpg", metodo), "application/zip").is_err());
        }
        let html = format!("<p>{}</p>", "a".repeat(MAX_PAGINA - 7));
        assert_eq!(fuente(html.as_bytes(), "text/html").unwrap(), html);
        assert!(fuente(format!("{html}x").as_bytes(), "text/html").is_err());
        assert!(fuente(b"", "text/html").is_err());
        assert!(fuente(b"PK", "application/zip").is_err());
    }
}
