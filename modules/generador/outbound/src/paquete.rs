//! Exportación del sitio revisado, sus fuentes privadas y el informe de control.
use generador_application::revision::{Candidata, InformeVisual};
use generador_application::{Archivo, Error};
use kernel::ErrorAlmacen;
use serde_json::json;
use sha2::{Digest, Sha256};
use std::io::{Cursor, Read, Write};
use zip::{CompressionMethod, ZipArchive, ZipWriter, write::SimpleFileOptions};

const PAGINA: usize = 500 * 1024;
const PORTADA: usize = 1536 * 1024;
const PAQUETE: usize = 30 * 1024 * 1024;
const INVALIDA: Error = Error::Dato("diseno", "La página no pasó la revisión del kit.");

/// Se comprueban los bytes finales de la copia privada tanto al crearla como al volver a leerla.
pub(super) fn limite_vista(ruta: &str) -> usize {
    if ruta == "index.html" { PORTADA } else { PAGINA }
}

/// El ZIP usa entradas sin compresión y nunca incluye contexto ni indicaciones originales.
pub(super) fn armar(
    candidata: Candidata,
    avisos: Vec<String>,
    visual: InformeVisual,
    fichas: Vec<serde_json::Value>,
    contexto: &serde_json::Value,
) -> Result<Vec<u8>, Error> {
    let Candidata {
        mut sitio,
        fuentes,
        controles,
        capturas,
        ronda,
        ficha,
    } = candidata;
    if let Some(m) = controles.bloqueo() {
        return Err(Error::Dato("revision", m));
    }
    let paginas: Vec<_> = sitio
        .iter()
        .map(|(ruta, bytes)| json!({"ruta":ruta,"sha256":hex::encode(Sha256::digest(bytes))}))
        .collect();
    let informe = json!({"paginas":paginas,"avisos":avisos,"revision":if avisos.is_empty(){"sin_hallazgos"}else{"con_avisos"},
        "alcance":"pagina","navegador":"medido","ronda":ronda,"controles":controles.0,
        "juez":"ensayo","visual":visual,"referencias":fichas,"ficha":ficha,"capturas":capturas.keys().collect::<Vec<_>>()});
    sitio.insert("_fuentes/informe.json".into(), informe.to_string().into_bytes());
    for (nombre, png) in capturas {
        sitio.insert(format!("_fuentes/capturas/{nombre}"), png);
    }
    for (ruta, html) in super::kit::vistas(contexto, &fuentes).map_err(|_| INVALIDA)? {
        sitio.insert(format!("_fuentes/vistas/{ruta}"), html);
    }
    for (ruta, texto) in fuentes {
        sitio.insert(format!("_fuentes/{ruta}"), texto.into_bytes());
    }
    if sitio.len() > 500 || sitio.values().map(Vec::len).sum::<usize>() > PAQUETE {
        return Err(INVALIDA);
    }
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    let modo = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
    for (ruta, contenido) in sitio {
        zip.start_file(ruta, modo)
            .map_err(|_| ErrorAlmacen::NoDisponible)?;
        zip.write_all(&contenido)
            .map_err(|_| ErrorAlmacen::NoDisponible)?;
    }
    let bytes = zip.finish().map_err(|_| ErrorAlmacen::NoDisponible)?.into_inner();
    if bytes.len() > PAQUETE {
        return Err(INVALIDA);
    }
    Ok(bytes)
}

/// La vista previa usa nombres fijos y un límite propio.
pub(super) fn extraer(bytes: Vec<u8>, archivo: Archivo) -> Result<Vec<u8>, Error> {
    let ruta = match archivo {
        Archivo::Zip => return Ok(bytes),
        Archivo::Portada => "index.html",
        Archivo::Gracias => "gracias/index.html",
    };
    let mut zip = ZipArchive::new(Cursor::new(bytes)).map_err(|_| INVALIDA)?;
    let tope = limite_vista(ruta);
    let privada = format!("_fuentes/vistas/{ruta}");
    let entrada = if zip.index_for_name(&privada).is_some() {
        &privada
    } else {
        ruta
    };
    let pagina = zip.by_name(entrada).map_err(|_| INVALIDA)?;
    if pagina.size() > tope as u64 || pagina.compression() != CompressionMethod::Stored {
        return Err(INVALIDA);
    }
    let mut html = Vec::new();
    pagina
        .take(tope as u64 + 1)
        .read_to_end(&mut html)
        .map_err(|_| INVALIDA)?;
    if html.len() > tope {
        return Err(INVALIDA);
    }
    Ok(html)
}
