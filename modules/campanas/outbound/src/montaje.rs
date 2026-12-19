//! El montaje se deriva de la aprobación y del original inmutable. Se descarga con sesión o se sirve en la página pública.
use crate::subida::{fuente, procesar};
use campanas_application::ErrorArchivo;
use lol_html::{RewriteStrSettings, element, html_content::ContentType, rewrite_str};
use serde_json::Value;
use std::io::{Cursor, Read};
use zip::ZipArchive;

/// Los primeros montajes del ensayo guardaban horarios por id. El fragmento reconstruye solo el mapa público.
fn horarios(m: &Value) -> Result<Value, ErrorArchivo> {
    if m["fechas"].is_object() {
        return Ok(m["fechas"].clone());
    }
    let mut visibles = serde_json::Map::new();
    let lima = time::UtcOffset::from_hms(-5, 0, 0).map_err(|_| invalido())?;
    if let Some(opciones) = m["mapeo"].as_object() {
        for (nombre, id) in opciones {
            let instante = m["horarios"]
                .get(id.as_str().ok_or_else(invalido)?)
                .and_then(Value::as_str)
                .and_then(|n| n.parse::<i128>().ok())
                .ok_or_else(invalido)?;
            let fecha = time::OffsetDateTime::from_unix_timestamp_nanos(instante)
                .map_err(|_| invalido())?
                .to_offset(lima)
                .format(&time::format_description::well_known::Rfc3339)
                .map_err(|_| invalido())?;
            visibles.insert(nombre.clone(), Value::String(fecha));
        }
    }
    Ok(Value::Object(visibles))
}

/// Expone únicamente el horario de cada opción. Los identificadores y la decisión quedan en el servidor.
fn fragmento(m: &Value) -> Result<String, ErrorArchivo> {
    let codigo = m["codigo"].as_str().ok_or_else(invalido)?;
    if !codigo
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b"_-".contains(&b))
    {
        return Err(invalido());
    }
    let texto = m["consentimiento"]["texto"]
        .as_str()
        .ok_or_else(invalido)?
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;");
    let config =
        serde_json::json!({"codigo":codigo,"campos":m["campos"],"version":m["consentimiento"]["version"],
            "filtro":m["filtro"],"minimo":m["minimo"],"mapeo":horarios(m)?,"medicion":format!("/l/{codigo}/medicion.js"),"registro":format!("/l/{codigo}/registro")})
            .to_string()
            .replace('<', "\\u003c");
    Ok(format!(
        r#"<div data-rn-registro><label><input type="checkbox" required autocomplete="off"> {texto}</label><output role="status"></output><script type="application/json">{config}</script><script defer src="/l/{codigo}/montaje.js"></script></div>"#
    ))
}

/// Un HTML que no admite la inserción debe corregirse antes de aprobarlo.
fn invalido() -> ErrorArchivo {
    ErrorArchivo::Invalido("No se puede conectar el formulario de esta página.".into())
}

/// Inserta una sola vez al cerrar el formulario seleccionado y comprueba que fuera de la inserción nada cambió.
pub(crate) fn insertar(html: &str, indice: usize, fragmento: &str) -> Result<String, ErrorArchivo> {
    if html.to_ascii_lowercase().contains("data-rn-registro") {
        return Err(invalido());
    }
    let mut actual = 0;
    let salida = rewrite_str(
        html,
        RewriteStrSettings::new().append_element_content_handler(element!("form", |el| {
            if actual == indice {
                el.append(fragmento, ContentType::Html);
            }
            actual += 1;
            Ok(())
        })),
    )
    .map_err(|_| invalido())?;
    if !salida.contains(fragmento) || salida.replacen(fragmento, "", 1) != html {
        return Err(invalido());
    }
    Ok(salida)
}

/// Sirve solo recursos pasivos de un ZIP ya validado. No extrae archivos ni expone fuentes privadas o guiones.
fn recurso(bytes: Vec<u8>, ruta: &str) -> Option<(Vec<u8>, String)> {
    if ruta
        .split('/')
        .any(|s| s.starts_with('.') || s.starts_with('_') || s.is_empty())
    {
        return None;
    }
    let tipo = match ruta.rsplit_once('.')?.1.to_ascii_lowercase().as_str() {
        "css" => "text/css",
        "jpg" | "jpeg" => "image/jpeg",
        "png" => "image/png",
        "webp" => "image/webp",
        "gif" => "image/gif",
        "avif" => "image/avif",
        "woff" => "font/woff",
        "woff2" => "font/woff2",
        "mp4" => "video/mp4",
        _ => return None,
    };
    let mut zip = ZipArchive::new(Cursor::new(bytes)).ok()?;
    let f = zip.by_name(ruta).ok()?;
    let mut datos = Vec::new();
    let esperado = f.size();
    if esperado > 100 * 1024 * 1024 {
        return None;
    }
    f.take(esperado + 1).read_to_end(&mut datos).ok()?;
    (datos.len() as u64 == esperado).then(|| (datos, tipo.into()))
}

/// El mismo fragmento que entrega la descarga se inserta en la página aprobada.
pub async fn montar(
    bytes: Vec<u8>,
    tipo: String,
    m: Value,
    ruta: String,
) -> Result<Option<(Vec<u8>, String)>, ErrorArchivo> {
    procesar(move || {
        let salida = match ruta.as_str() {
            "index.html" => insertar(
                &fuente(&bytes, &tipo)?,
                m["formulario"].as_u64().ok_or_else(invalido)? as usize,
                &fragmento(&m)?,
            )?,
            "fragmento" => fragmento(&m)?,
            _ if tipo == "application/zip" => return Ok(recurso(bytes, &ruta)),
            _ => return Ok(None),
        };
        Ok(Some((salida.into_bytes(), "text/html".into())))
    })
    .await
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod pruebas {
    use super::*;
    use std::io::Write;
    use zip::{ZipWriter, write::SimpleFileOptions};

    /// Un ZIP real sirve el HTML y recursos pasivos sin volver públicos sus guiones, fuentes privadas ni datos de agenda.
    #[tokio::test]
    async fn una_sola_insercion_y_recursos_publicos() {
        let original = "<form>1</form>\r\n<form class='dos'>  2</form>";
        let mut z = ZipWriter::new(Cursor::new(Vec::new()));
        for (ruta, datos) in [
            ("index.html", original),
            ("img/a.jpg", "foto"),
            ("app.js", "alert(1)"),
            ("_fuentes/a.jpg", "privado"),
        ] {
            z.start_file(
                ruta,
                SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated),
            )
            .unwrap();
            z.write_all(datos.as_bytes()).unwrap();
        }
        let bytes = z.finish().unwrap().into_inner();
        let m = serde_json::json!({"formulario":1,"codigo":"taller01","consentimiento":{"texto":"</label><img>","version":"</script>"},"mapeo":{"a":"privado"},"horarios":{"privado":"1546300800000000000"}});
        let f = fragmento(&m).unwrap();
        assert!(f.contains("2018-12-31T19:00:00-05:00"));
        let mut actual = m.clone();
        actual["fechas"] = serde_json::json!({"a":"2018-12-31T19:00:00-05:00"});
        assert_eq!(f, fragmento(&actual).unwrap());
        assert!(!f.contains("privado") && !f.contains("<img>") && !f.contains(":\"</script>"));
        let cargar = |ruta: &str| montar(bytes.clone(), "application/zip".into(), m.clone(), ruta.into());
        let (html, _) = cargar("index.html").await.unwrap().unwrap();
        assert_eq!(
            html,
            original.replace("2</form>", &format!("2{f}</form>")).as_bytes()
        );
        assert_eq!(
            cargar("img/a.jpg").await.unwrap().unwrap(),
            (b"foto".to_vec(), "image/jpeg".into())
        );
        for ruta in ["app.js", "_fuentes/a.jpg", "otro.html", "../img/a.jpg"] {
            assert!(cargar(ruta).await.unwrap().is_none());
        }
    }
}
