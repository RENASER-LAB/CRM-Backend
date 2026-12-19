//! Medidas de la estructura antes de abrir el paquete. Se revisa la página final, incluidos los ajustes del editor.
use super::Sitio;
use crate::kit::{MOTOR, activos};
use generador_domain::revision::Revision;
use scraper::{Html, Selector};
use serde_json::Value;
use sha2::{Digest, Sha256};

/// Las páginas internas se resuelven bajo la base del documento. Los activos deben existir y conservar su huella.
fn interna(url: &str, base: &str, sitio: &Sitio) -> bool {
    let Some(ruta) = url.strip_prefix(base) else {
        return false;
    };
    if matches!(ruta, "" | "registro" | "registro/" | "gracias/" | "privacidad/") {
        return ruta != "registro/" || sitio.contains_key("registro/index.html");
    }
    let Some((huella, nombre)) = ruta.strip_prefix("v/").and_then(|s| s.split_once('/')) else {
        return false;
    };
    let publico = nombre.split('/').all(|s| {
        !s.is_empty()
            && !s.starts_with(['.', '_'])
            && s.bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'))
    });
    publico
        && (nombre.starts_with("medios/") || nombre.starts_with("sitio/"))
        && sitio
            .get(ruta)
            .is_some_and(|bytes| hex::encode(Sha256::digest(bytes)) == huella)
}

/// Cada imagen alternativa y cada video diferido deben estar en el mismo paquete que la foto principal.
fn recursos_adaptables(doc: &Html, base: &str, sitio: &Sitio) -> bool {
    let Ok(selector) = Selector::parse("[srcset],[data-src]") else {
        return false;
    };
    doc.select(&selector).all(|e| {
        let local = |ruta: &str| {
            ruta.strip_prefix(base).is_some_and(|p| p.starts_with("v/")) && interna(ruta, base, sitio)
        };
        e.attr("data-src").is_none_or(local)
            && e.attr("srcset").is_none_or(|lista| {
                lista.split(',').all(|entrada| {
                    let mut partes = entrada.split_ascii_whitespace();
                    partes.next().is_some_and(local)
                        && partes
                            .next()
                            .and_then(|d| d.strip_suffix('w')?.parse::<u16>().ok())
                            .is_some_and(|w| (1..=2000).contains(&w))
                        && partes.next().is_none()
                })
            })
    })
}

/// Aplica la lista de rutas del kit y omite los binarios en la inspección HTML.
pub(crate) fn revisar(c: &Value, sitio: &Sitio, r: &mut Revision) {
    // El navegador puede suplir una fuente ausente y ocultar una diferencia de diseño.
    let fuentes = activos::FUENTES.iter().all(|(nombre, bytes)| {
        let ruta = format!("v/{}/{nombre}", hex::encode(Sha256::digest(bytes)));
        sitio.get(&ruta).is_some_and(|dato| dato.as_slice() == *bytes)
    });
    let cuestionario = c["registro"] == "cuestionario";
    r.exigir(
        "build",
        "landing",
        ["index.html", "gracias/index.html", "privacidad/index.html"]
            .iter()
            .all(|ruta| sitio.contains_key(*ruta))
            && sitio.contains_key("registro/index.html") == cuestionario
            && fuentes,
        "Falta una página obligatoria del kit.",
    );
    for (ruta, bytes) in sitio.iter().filter(|(ruta, _)| ruta.ends_with(".html")) {
        let p = ruta.split_once('/').map_or("landing", |(nombre, _)| nombre);
        let Ok(html) = std::str::from_utf8(bytes) else {
            r.exigir("build", p, false, "No se pudo leer la página.");
            continue;
        };
        let doc = Html::parse_document(html);
        let elementos = |css: &str| {
            Selector::parse(css).map_or_else(|_| Vec::new(), |s| doc.select(&s).collect::<Vec<_>>())
        };
        let tiene = |css: &str| !elementos(css).is_empty();
        for regla in c["ajustes"]["reglas"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|a| a["pagina"] == p)
        {
            let id = regla["id"].as_str().unwrap_or_default();
            r.observar(
                "ajustes",
                &format!("{p}#{id}"),
                regla["selector"].as_str().is_some_and(tiene),
                "Hay ajustes sin elemento en la página.",
            );
        }
        let base = if p == "landing" { "./" } else { "../" };
        let internas = elementos("[href],[action],[src],[poster],[data-rn-archivo],[data-rn-poster]")
            .into_iter()
            .all(|e| {
                [
                    "href",
                    "action",
                    "src",
                    "poster",
                    "data-rn-archivo",
                    "data-rn-poster",
                ]
                .into_iter()
                .filter_map(|a| e.attr(a))
                .all(|ruta| {
                    interna(ruta, base, sitio)
                        || ruta.starts_with('#')
                        || (e.value().name() == "link" && ruta == "data:,")
                        || (e.value().name() == "a" && ruta.starts_with("https://"))
                })
            });
        r.exigir(
            "base",
            p,
            internas
                && recursos_adaptables(&doc, base, sitio)
                && elementos("html").first().and_then(|e| e.attr("data-base")) == Some(base),
            "Un enlace no respeta la ruta de la campaña.",
        );
        // La huella por sí sola no distingue un programa del kit de otro programa con su propia huella.
        let programas = elementos("script");
        let programas_ok = programas.len() == if p == "landing" { 2 } else { 1 }
            && programas.iter().enumerate().all(|(i, e)| {
                let esperado = if i == 0 {
                    MOTOR.as_bytes()
                } else {
                    activos::CARRUSEL
                };
                e.inner_html().is_empty()
                    && e.attr("src")
                        .and_then(|u| u.strip_prefix(base))
                        .and_then(|ruta| sitio.get(ruta))
                        .is_some_and(|bytes| bytes == esperado)
            });
        r.exigir(
            "kit",
            p,
            [
                "html[data-kit=base]",
                "script[data-kit=seguimiento]",
                "footer[data-kit=pie]",
            ]
            .iter()
            .all(|s| tiene(s))
                && programas_ok
                && tiene("link[rel=stylesheet][data-kit=estilos][href]")
                && (p != "landing" || tiene("[data-kit=cta]")),
            "Falta un componente obligatorio del kit.",
        );
        r.exigir(
            "accesibilidad",
            p,
            tiene("html[lang=es]") && elementos("h1").len() == 1 && !tiene("img:not([alt])"),
            "Revisa el idioma, el título y las descripciones de las imágenes.",
        );
        let relleno = elementos("main").iter().flat_map(|e| e.text()).any(|t| {
            t.contains("{{")
                || t.split(|k: char| !k.is_alphanumeric())
                    .any(|v| matches!(v, "Lorem" | "TODO" | "undefined" | "NaN"))
        });
        r.exigir("relleno", p, !relleno, "Hay texto pendiente de reemplazar.");
        let scripts: usize = elementos("script")
            .iter()
            .flat_map(|e| e.text())
            .map(str::len)
            .sum::<usize>()
            + elementos("script[src]")
                .into_iter()
                .filter_map(|e| sitio.get(e.attr("src")?.strip_prefix(base)?))
                .map(Vec::len)
                .sum::<usize>();
        r.exigir(
            "peso",
            p,
            html.len() <= if p == "landing" { 1536 * 1024 } else { 500 * 1024 } && scripts <= 250 * 1024,
            "La página excede el peso del kit.",
        );
        if p == "landing" && !c["sesiones"][0].is_null() {
            let mut esperado = serde_json::json!({"sesiones":[c["sesiones"][0]]});
            let agenda = crate::kit::sesiones::preparar(&mut esperado).is_ok();
            let cita = &esperado["sesiones"][0];
            let coincide = ["fecha", "hora_inicio", "ciudad", "lugar"].iter().all(|campo| {
                let Some(texto) = cita[*campo].as_str().filter(|s| !s.is_empty()) else {
                    return matches!(*campo, "ciudad" | "lugar");
                };
                elementos(&format!("[data-kit-dato={campo}]"))
                    .first()
                    .is_some_and(|e| {
                        e.text().collect::<String>() == texto
                            && (!matches!(*campo, "fecha" | "hora_inicio")
                                || e.attr("datetime") == cita["inicia_en"].as_str())
                    })
            });
            r.exigir(
                "datos",
                p,
                agenda && coincide,
                "La fecha, hora y ubicación deben proceder del evento.",
            );
        }
        if (p == "registro" && cuestionario) || (p == "landing" && !cuestionario) {
            let casilla=elementos("form[data-rn-form] [data-rn-paso=\"0\"] input[name=acepta_privacidad][required]:not([checked])").len()==1
                && elementos("[name=acepta_privacidad]").len()==1
                && elementos("label[for=rn-acepta] span").iter().any(|e|Some(e.text().collect::<String>().as_str())==c["consentimiento"]["texto"].as_str())
                && elementos("form[data-rn-form]").first().and_then(|e|e.attr("data-version"))==c["consentimiento"]["version"].as_str();
            r.exigir(
                "casilla_paso_1",
                p,
                casilla,
                "Falta el consentimiento vigente y desmarcado en el primer paso.",
            );
            let campos = elementos("[data-id]");
            let preguntas = c["preguntas"].as_array().is_some_and(|qs| {
                qs.iter()
                    .all(|q| campos.iter().any(|e| e.attr("data-id") == q["id"].as_str()))
            });
            r.exigir("kit", p, preguntas, "Faltan preguntas del formulario.");
        }
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use serde_json::json;

    // Seguridad: la revisión detecta una variante ausente incluso si el navegador solo elige la foto principal.
    #[test]
    fn todos_los_recursos_adaptables_existen() {
        let mut sitio = Sitio::new();
        let img = activos::agregar(&mut sitio, "medios/imagen.webp", vec![1]);
        let alt = activos::agregar(&mut sitio, "medios/alternativa.webp", vec![2]);
        let video = activos::agregar(&mut sitio, "medios/video.mp4", vec![3]);
        let doc = Html::parse_document(&format!(
            r#"<img srcset="./{img} 390w, ./{alt} 800w"><video data-src="./{video}"></video>"#
        ));
        assert!(recursos_adaptables(&doc, "./", &sitio));
        for ruta in [img, alt, video] {
            let contenido = sitio.remove(&ruta).unwrap();
            assert!(!recursos_adaptables(&doc, "./", &sitio));
            sitio.insert(ruta, contenido);
        }
    }

    /// Ensaya el mismo HTML antes y después de romper una condición por vez.
    #[test]
    fn se_rechaza_el_html_defectuoso() -> Result<(), String> {
        // Aceptación: 033-R1 033-R2
        // Seguridad: una casilla marcada o ausente no permite entregar la página.
        let c = json!({"codigo":"test","base":"/l/test/","registro":"formulario","titular":"Evento",
          "preguntas":[{"id":"n","paso":1,"tipo":"nombre"},{"id":"t","paso":1,"tipo":"whatsapp"}],
          "consentimiento":{"texto":"Acepto","version":"1"},"sesiones":[{"inicia_en":"2030-05-05T11:30:00Z","termina_en":"2030-05-05T12:30:00Z","lugar":"Auditorio central","ciudad":"Lima"}],"ponentes":[]});
        let sitio = crate::kit::renderizar(&c, &Default::default())?;
        let mut rev = Revision::default();
        revisar(&c, &sitio, &mut rev);
        assert_eq!(rev.bloqueo(), None, "{:?}", rev.0);
        for (id, antes, despues) in [
            ("accesibilidad", "</h1>", "</h1><h1>Otro</h1>"),
            (
                "casilla_paso_1",
                "name=\"acepta_privacidad\"",
                "checked name=\"acepta_privacidad\"",
            ),
            ("datos", "Auditorio central", "Sala inventada"),
            ("datos", "2030-05-05T11:30:00Z", "2030-05-06T11:30:00Z"),
            ("kit", "data-kit=\"pie\"", ""),
            ("base", "data-base=", "data-rota="),
            ("relleno", "<main id=\"top\">", "<main id=\"top\">Lorem"),
            ("peso", "</main>", &"X".repeat(1536 * 1024)),
        ] {
            let mut copia = sitio.clone();
            copia.insert(
                "index.html".into(),
                String::from_utf8_lossy(&sitio["index.html"])
                    .replace(antes, despues)
                    .into_bytes(),
            );
            let mut rev = Revision::default();
            revisar(&c, &copia, &mut rev);
            assert!(rev.0.iter().any(|v| v.id == id && !v.ok && v.bloquea), "{id}");
        }
        // El editor puede seguir trabajando cuando una regla pierde su destino.
        let mut cambios = c.clone();
        cambios["ajustes"] = json!({"reglas":[
            {"id":"titulo","pagina":"landing","selector":"h1"},
            {"id":"oculto","pagina":"gracias","selector":"#sin-destino"}]});
        let mut rev = Revision::default();
        revisar(&cambios, &sitio, &mut rev);
        assert!(
            rev.0
                .iter()
                .any(|v| v.id == "ajustes" && v.pagina == "landing#titulo" && v.ok)
        );
        assert!(
            rev.0
                .iter()
                .any(|v| v.id == "ajustes" && v.pagina == "gracias#oculto" && !v.ok)
        );
        assert_eq!(rev.bloqueo(), None);
        let mut rev = Revision::default();
        revisar(&c, &Sitio::new(), &mut rev);
        assert!(rev.bloqueo().is_some());
        Ok(())
    }
}
