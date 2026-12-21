//! Recupera el filtro de un ZIP nativo aprobado antes de que se auditara la regla del cuestionario.
use campanas_domain::{Pregunta, TipoPregunta};
use scraper::{ElementRef, Html, Selector};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    collections::HashSet,
    io::{Cursor, Read},
};
use uuid::Uuid;
use zip::{CompressionMethod, ZipArchive};

const MAX_ENTRADA: u64 = 1536 * 1024;

/// Lee únicamente el informe y las dos ubicaciones fijas del formulario de la 031.
fn entrada(zip: &mut ZipArchive<Cursor<Vec<u8>>>, ruta: &str) -> Option<Vec<u8>> {
    let f = zip.by_name(ruta).ok()?;
    if !f.is_file() || f.compression() != CompressionMethod::Stored || f.size() > MAX_ENTRADA {
        return None;
    }
    let mut bytes = Vec::new();
    f.take(MAX_ENTRADA + 1).read_to_end(&mut bytes).ok()?;
    (bytes.len() as u64 <= MAX_ENTRADA).then_some(bytes)
}

/// El archivo de la empresa se contrasta con su huella registrada antes de leer el informe interno.
pub(super) fn comprobar(
    bytes: Vec<u8>,
    huella: &str,
    codigo: &str,
    preguntas: &[Pregunta],
    respondidas: &[Uuid],
) -> Option<(bool, Option<i16>)> {
    if bytes.len() > 30 * 1024 * 1024 || hex::encode(Sha256::digest(&bytes)) != huella {
        return None;
    }
    let mut zip = ZipArchive::new(Cursor::new(bytes)).ok()?;
    if zip.len() > 500 {
        return None;
    }
    let informe: Value = serde_json::from_slice(&entrada(&mut zip, "_fuentes/informe.json")?).ok()?;
    let ruta = if zip.file_names_raw().any(|n| n == b"registro/index.html") {
        "registro/index.html"
    } else {
        "index.html"
    };
    let pagina = entrada(&mut zip, ruta)?;
    let mut filas = informe["paginas"]
        .as_array()?
        .iter()
        .filter(|v| v["ruta"] == ruta);
    if filas.next()?["sha256"] != hex::encode(Sha256::digest(&pagina)) || filas.next().is_some() {
        return None;
    }
    formulario(std::str::from_utf8(&pagina).ok()?, codigo, preguntas, respondidas)
}

/// Cada id debe corresponder al tipo y las opciones que conserva la propia campaña.
fn coincide(campo: ElementRef<'_>, q: &Pregunta, opciones: &Selector) -> bool {
    let obligatoria = q.obligatoria || matches!(q.tipo, TipoPregunta::Nombre | TipoPregunta::Whatsapp);
    campo.attr("data-tipo") == Some(q.tipo.como_texto())
        && campo.attr("data-obligatoria").is_some() == obligatoria
        && campo.attr("data-palabra") == q.palabra.as_deref()
        && campo
            .select(opciones)
            .map(|o| {
                (
                    o.attr("value"),
                    o.attr("data-puntos").and_then(|v| v.parse::<i32>().ok()),
                    o.attr("data-descalifica").is_some(),
                )
            })
            .eq(q
                .opciones
                .iter()
                .map(|o| (Some(o.texto.as_str()), Some(o.puntos), o.descalifica)))
}

/// Solo lee el formulario del kit cuyo código, destino e identificadores corresponden al envío.
fn formulario(
    html: &str,
    codigo: &str,
    preguntas: &[Pregunta],
    respondidas: &[Uuid],
) -> Option<(bool, Option<i16>)> {
    let pagina = Html::parse_document(html);
    let raiz = pagina.root_element();
    if raiz.attr("data-kit") != Some("base") || raiz.attr("data-codigo") != Some(codigo) {
        return None;
    }
    let base = raiz.attr("data-base")?;
    if base != format!("/l/{codigo}/") && !matches!(base, "./" | "../") {
        return None;
    }
    let selector = Selector::parse("form[data-rn-form]").ok()?;
    let mut formularios = pagina.select(&selector);
    let form = formularios.next()?;
    if formularios.next().is_some()
        || form.attr("action")? != format!("{base}registro")
        || form.attr("method")? != "post"
    {
        return None;
    }
    let campos = Selector::parse("fieldset[data-id]").ok()?;
    let opciones = Selector::parse("input[data-puntos]").ok()?;
    let mut ids = HashSet::new();
    for campo in form.select(&campos) {
        let id = Uuid::parse_str(campo.attr("data-id")?).ok()?;
        let pregunta = preguntas.iter().find(|q| q.id.valor() == id)?;
        if !ids.insert(id) || !coincide(campo, pregunta, &opciones) {
            return None;
        }
    }
    if respondidas.is_empty() || !respondidas.iter().all(|id| ids.contains(id)) {
        return None;
    }
    let minimo = match form.attr("data-minimo")? {
        "" => None,
        v => Some(v.parse().ok()?),
    };
    Some((form.attr("data-filtro").is_some(), minimo))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod pruebas {
    use super::*;
    use campanas_domain::Opcion;
    use kernel::PreguntaId;
    use std::io::Write;
    use zip::{ZipWriter, write::SimpleFileOptions};

    /// Prepara un paquete nativo de prueba con una sola pregunta y su manifiesto privado.
    fn paquete(html: &str, alterar: bool) -> (Vec<u8>, String) {
        let huella = if alterar {
            "0".repeat(64)
        } else {
            hex::encode(Sha256::digest(html.as_bytes()))
        };
        let ruta = "registro/index.html";
        let informe = serde_json::json!({"paginas":[{"ruta":ruta,"sha256":huella}]}).to_string();
        let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
        for (nombre, cuerpo) in [(ruta, html), ("_fuentes/informe.json", informe.as_str())] {
            zip.start_file(
                nombre,
                SimpleFileOptions::default().compression_method(CompressionMethod::Stored),
            )
            .unwrap();
            zip.write_all(cuerpo.as_bytes()).unwrap();
        }
        let bytes = zip.finish().unwrap().into_inner();
        let huella = hex::encode(Sha256::digest(&bytes));
        (bytes, huella)
    }

    /// La pregunta pertenece a la definición conservada, incluso si el navegador manda otro puntaje.
    #[test]
    fn regla_solo_desde_el_paquete_correspondiente() {
        // Aceptación: 024-A49
        // Seguridad: un formulario ajeno o alterado no decide el resultado del registro.
        let id = Uuid::now_v7();
        let pregunta = Pregunta {
            id: PreguntaId::desde(id),
            paso: 1,
            orden: 1,
            etiqueta: "¿Asistes?".into(),
            tipo: TipoPregunta::OpcionUnica,
            obligatoria: true,
            ayuda: None,
            palabra: None,
            retirada: true,
            opciones: vec![
                Opcion {
                    texto: "Sí".into(),
                    descalifica: false,
                    puntos: 2,
                },
                Opcion {
                    texto: "No".into(),
                    descalifica: true,
                    puntos: 0,
                },
            ],
        };
        let html = format!(
            r#"<!doctype html><html data-codigo="12345678" data-kit="base" data-base="/l/12345678/"><body>
            <form data-rn-form action="/l/12345678/registro" method="post" data-minimo="2" data-filtro>
            <fieldset data-id="{id}" data-tipo="opcion_unica" data-obligatoria>
            <input value="Sí" data-puntos="2"><input value="No" data-puntos="0" data-descalifica>
            </fieldset></form></body></html>"#
        );
        let leer = |contenido: &str, alterar: bool, codigo: &str, ids: &[Uuid]| {
            let (bytes, huella) = paquete(contenido, alterar);
            comprobar(bytes, &huella, codigo, std::slice::from_ref(&pregunta), ids)
        };
        assert_eq!(leer(&html, false, "12345678", &[id]), Some((true, Some(2))));
        assert_eq!(
            leer(&html.replace(" data-filtro", ""), false, "12345678", &[id]),
            Some((false, Some(2)))
        );
        assert_eq!(leer(&html, true, "12345678", &[id]), None);
        assert_eq!(leer(&html, false, "87654321", &[id]), None);
        assert_eq!(leer(&html, false, "12345678", &[id, Uuid::now_v7()]), None);
        for adulterado in [
            html.replace("data-codigo=\"12345678\"", "data-codigo=\"87654321\""),
            html.replace("data-puntos=\"2\"", "data-puntos=\"9\""),
            html.replace(" data-descalifica", ""),
            html.replace("data-minimo=\"2\"", "data-minimo=\"xyz\""),
            html.replace(&id.to_string(), &Uuid::now_v7().to_string()),
            html.replace("opcion_unica", "texto_corto"),
            html.replace("/registro", "/otro"),
        ] {
            assert_eq!(leer(&adulterado, false, "12345678", &[id]), None);
        }
    }
}
