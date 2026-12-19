//! La propuesta puede ordenar las secciones y elegir un acento. Los datos y las acciones son del kit.
use serde_json::Value;
use std::collections::BTreeMap;

const COMPONENTES: &[&str] = &[
    "BotonRegistro",
    "Sesiones",
    "Ponente",
    "Imagen",
    "VideoLigero",
    "VideoExterno",
    "Cifras",
    "Testimonios",
    "CuentaRegresiva",
    "AgregarCalendario",
    "Precio",
    "BotonPlan",
    "BotonWhatsApp",
    "Registro",
];

/// Lee únicamente llamadas vacías de la lista. El encabezado, la compra y los avisos son fijos.
pub(super) fn componer(archivos: &BTreeMap<String, String>) -> Result<Vec<&'static str>, String> {
    let Some(landing) = archivos.get("landing/index.html") else {
        return Ok(COMPONENTES.to_vec());
    };
    let mut piezas = Vec::new();
    let mut resto = landing.trim();
    let error = "La portada solo admite llamadas a componentes del kit.";
    while !resto.is_empty() {
        let (llamada, fin) = resto
            .strip_prefix("{{")
            .and_then(|s| s.split_once("}}"))
            .ok_or(error)?;
        let nombre = llamada.trim().strip_suffix("()").ok_or(error)?;
        let pieza = COMPONENTES.iter().copied().find(|&p| p == nombre).ok_or(error)?;
        if piezas.contains(&pieza) {
            return Err("La portada repite un componente.".into());
        }
        piezas.push(pieza);
        resto = fin.trim();
    }
    if !piezas.contains(&"BotonRegistro") || !piezas.contains(&"Registro") {
        return Err("Falta el botón de portada o el registro.".into());
    }
    Ok(piezas)
}

/// Admite un solo color de seis dígitos, con el contraste del texto y de la acción principal.
pub(super) fn acento(css: Option<&String>) -> Result<Option<&str>, String> {
    let Some(css) = css.map(|s| s.trim()).filter(|s| !s.is_empty()) else {
        return Ok(None);
    };
    let error = "El tema requiere un acento hexadecimal legible sobre el fondo de la marca.";
    let color = css
        .strip_prefix(":root")
        .and_then(|v| v.trim().strip_prefix('{'))
        .and_then(|v| v.trim().strip_suffix('}'))
        .and_then(|v| v.trim().strip_prefix("--rn-acento"))
        .and_then(|v| v.trim().strip_prefix(':'))
        .map(|v| v.trim().trim_end_matches(';').trim())
        .and_then(|v| v.strip_prefix('#'))
        .filter(|v| v.len() == 6 && v.bytes().all(|b| b.is_ascii_hexdigit()))
        .ok_or(error)?;
    let mut luminancia = 0.0;
    for (i, peso) in [0.2126, 0.7152, 0.0722].into_iter().enumerate() {
        let canal = f64::from(u8::from_str_radix(&color[2 * i..2 * i + 2], 16).map_err(|_| error)?) / 255.;
        luminancia += peso
            * if canal <= 0.04045 {
                canal / 12.92
            } else {
                ((canal + 0.055) / 1.055).powf(2.4)
            };
    }
    if luminancia < 0.22 {
        return Err(error.into());
    }
    Ok(Some(color))
}

/// Solo se sirven recursos del paquete y enlaces HTTPS activados por la persona.
pub(super) fn medios(c: &mut Value) -> Result<(), String> {
    let base = c["base"].as_str().unwrap_or_default().to_owned();
    for campo in ["link_pago", "video_externo", "link_whatsapp"] {
        if let Some(url) = c[campo].as_str().filter(|url| !url.is_empty())
            && !https(url)
        {
            return Err("El enlace de la campaña debe usar HTTPS.".into());
        }
    }
    for red in c["redes"].as_array().into_iter().flatten() {
        let enlace = red["url"].as_str().unwrap_or_default();
        if !https(enlace) || red["nombre"].as_str().is_none_or(|s| s.trim().is_empty()) {
            return Err("La red social necesita un nombre y un enlace HTTPS.".into());
        }
    }
    fotos(c, &base)?;
    if let Some(ponentes) = c["ponentes"].as_array_mut() {
        for ponente in ponentes {
            fotos(ponente, &base)?;
        }
    }
    for video in c["videos"].as_array_mut().into_iter().flatten() {
        for campo in ["src", "poster"] {
            video[campo] = recurso(video[campo].as_str().unwrap_or_default(), &base)?.into();
        }
    }
    if let Some(video) = c["video"].as_str() {
        c["video"] = recurso(video, &base)?.into();
    }
    Ok(())
}

/// Aplica la misma restricción de destino a las redes, el video y el pago del kit.
fn https(url: &str) -> bool {
    url.starts_with("https://") && !url.contains(['\\', '@']) && !url.chars().any(char::is_whitespace)
}

/// Resuelve cada foto del evento o del ponente y exige su alternativa textual.
fn fotos(c: &mut Value, base: &str) -> Result<(), String> {
    if let Some(fotos) = c["fotos"].as_array_mut() {
        for foto in fotos {
            if foto["alt"].as_str().is_none_or(|a| a.trim().is_empty()) {
                return Err("La foto necesita una descripción.".into());
            }
            for variante in foto["variantes"].as_array_mut().into_iter().flatten() {
                if !matches!(variante["ancho"].as_u64(), Some(1..=2000)) {
                    return Err("El ancho de la variante de foto no es válido.".into());
                }
                variante["src"] = recurso(variante["src"].as_str().unwrap_or_default(), base)?.into();
            }
            foto["src"] = recurso(foto["src"].as_str().unwrap_or_default(), base)?.into();
        }
    }
    Ok(())
}

/// Evita rutas de otros sitios, segmentos vacíos, saltos de directorio y escapes URL.
fn recurso(ruta: &str, base: &str) -> Result<String, String> {
    let archivo = ruta.strip_prefix(base).unwrap_or(ruta);
    if archivo.split('/').any(|p| p.is_empty() || p.starts_with('.'))
        || !archivo
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'/' | b'.' | b'-' | b'_'))
    {
        return Err("El recurso debe pertenecer al sitio generado.".into());
    }
    Ok(archivo.to_owned())
}

/// Conserva las palabras del título y la última línea destacada del cartel de referencia.
pub(super) fn titulo(titular: &str) -> [String; 3] {
    let mut palabras = titular.split_whitespace();
    let primera = palabras.next().unwrap_or_default();
    let ultima = palabras.next_back().unwrap_or_default();
    let medio = palabras.collect::<Vec<_>>().join(" ");
    if medio.chars().count() > 15 {
        [format!("{primera} {medio}"), String::new(), ultima.into()]
    } else {
        [primera.into(), medio, ultima.into()]
    }
}
