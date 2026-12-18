//! Exportación del sitio revisado, sus fuentes privadas y el informe de control.
use generador_application::{Archivo, Error};
use kernel::ErrorAlmacen;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    io::{Cursor, Read, Write},
};
use zip::{CompressionMethod, ZipArchive, ZipWriter, write::SimpleFileOptions};

const PAGINA: usize = 500 * 1024;
const PORTADA: usize = 1536 * 1024;
const PAQUETE: usize = 30 * 1024 * 1024;
const INVALIDA: Error = Error::Dato("diseno", "La página no pasó la revisión del kit.");

/// La salida del kit debe contener una casilla obligatoria y todas las preguntas del CRM.
fn revisar(c: &Value, sitio: &BTreeMap<String, Vec<u8>>) -> Result<(), Error> {
    for nombre in ["index.html", "gracias/index.html", "privacidad/index.html"] {
        if !sitio.contains_key(nombre) {
            return Err(INVALIDA);
        }
    }
    for (ruta, pagina) in sitio {
        let tope = if ruta == "index.html" { PORTADA } else { PAGINA };
        let html = std::str::from_utf8(pagina).map_err(|_| INVALIDA)?;
        if html.len() > tope
            || !html.contains("data-kit=\"base\"")
            || !html.contains("data-kit=\"seguimiento\"")
            || !html.contains("data-kit=\"pie\"")
        {
            return Err(INVALIDA);
        }
    }
    let ruta = if c["registro"] == "cuestionario" {
        "registro/index.html"
    } else {
        "index.html"
    };
    let html = std::str::from_utf8(sitio.get(ruta).ok_or(INVALIDA)?).map_err(|_| INVALIDA)?;
    if !html.contains("<form data-rn-form") || !html.contains("name=\"acepta_privacidad\" required") {
        return Err(INVALIDA);
    }
    for q in c["preguntas"].as_array().ok_or(INVALIDA)? {
        let id = q["id"].as_str().ok_or(INVALIDA)?;
        if !html.contains(&format!("data-id=\"{id}\"")) {
            return Err(INVALIDA);
        }
    }
    Ok(())
}

/// El ZIP usa entradas sin compresión y nunca incluye contexto ni indicaciones originales.
pub(super) fn armar(
    c: &Value,
    fuentes: BTreeMap<String, String>,
    avisos: Vec<String>,
) -> Result<Vec<u8>, Error> {
    generador_domain::validar_fuentes(&fuentes)?;
    let mut sitio = super::kit::renderizar(c, &fuentes).map_err(|_| INVALIDA)?;
    revisar(c, &sitio)?;
    let paginas: Vec<_> = sitio
        .iter()
        .map(|(ruta, bytes)| json!({"ruta":ruta,"sha256":hex::encode(Sha256::digest(bytes))}))
        .collect();
    let informe = json!({"paginas":paginas,"avisos":avisos,"revision":"sin_hallazgos",
        "alcance":"estructura","navegador":"pendiente","controles":["rutas","peso","base","seguimiento","pie","formulario","consentimiento","preguntas"]});
    sitio.insert("_fuentes/informe.json".into(), informe.to_string().into_bytes());
    for (ruta, texto) in fuentes {
        sitio.insert(format!("_fuentes/{ruta}"), texto.into_bytes());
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
    let tope = if ruta == "index.html" { PORTADA } else { PAGINA };
    let pagina = zip.by_name(ruta).map_err(|_| INVALIDA)?;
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
