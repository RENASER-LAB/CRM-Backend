//! Kit de la 024. Solo las plantillas incluidas al compilar llegan a MiniJinja.
use minijinja::{AutoEscape, Environment, value::Serde};
use serde_json::{Value, json};
use std::collections::BTreeMap;

pub(crate) mod activos;
mod diseno;
#[cfg(test)]
mod original;
#[cfg(test)]
mod original_portada;
#[cfg(test)]
mod original_secundarias;
#[cfg(test)]
mod pruebas;
pub(crate) mod redaccion;
pub(crate) mod sesiones;

const PAGINA: &str = concat!(
    include_str!("../kit/medios.html"),
    include_str!("../kit/componentes.html"),
    include_str!("../kit/registro.html"),
    include_str!("../kit/original/portada.html"),
    include_str!("../kit/original/secundarias.html"),
    include_str!("../kit/base.html"),
);

const ESTILOS: &str = concat!(
    "@layer theme, base, rn-kit, components, utilities;\n",
    include_str!("../kit/marca.css"),
    include_str!("../kit/tema.css"),
    include_str!("../kit/registro.css"),
    include_str!("../kit/pie.css"),
);

const ORIGINAL: &str = concat!(
    include_str!("../kit/web/compilado/base.css"),
    "html { scroll-behavior: smooth; }",
    include_str!("../kit/original/portada.css"),
    include_str!("../kit/original/secundarias.css"),
    include_str!("../kit/original/opcionales.css"),
);

pub(crate) const MOTOR: &str = concat!(
    include_str!("../kit/js/seguimiento.js"),
    include_str!("../kit/js/portada.js"),
    include_str!("../kit/js/registro.js"),
    include_str!("../kit/original/portada.js"),
    include_str!("../kit/original/secundarias.js"),
);

/// Devuelve el sitio para empaquetar. La composición validada es un dato, nunca código de plantilla.
pub fn renderizar(
    contexto: &Value,
    archivos: &BTreeMap<String, String>,
) -> Result<BTreeMap<String, Vec<u8>>, String> {
    componer(contexto, archivos, false)
}

/// La vista privada usa las mismas plantillas y estilos, pero no depende del acceso a archivos públicos.
pub(crate) fn vistas(
    contexto: &Value,
    archivos: &BTreeMap<String, String>,
) -> Result<BTreeMap<String, Vec<u8>>, String> {
    let privadas = componer(contexto, archivos, true)?;
    for (ruta, html) in &privadas {
        if html.len() > super::paquete::limite_vista(ruta) {
            return Err("La vista previa supera el tamaño permitido. Reduce el peso de las fotos.".into());
        }
    }
    Ok(privadas)
}

/// Un sitio comparte todos sus recursos entre páginas, con rutas relativas a cada documento.
fn componer(
    contexto: &Value,
    archivos: &BTreeMap<String, String>,
    privada: bool,
) -> Result<BTreeMap<String, Vec<u8>>, String> {
    let mut datos = datos_publicos(contexto, archivos)?;
    let ajustes: Option<generador_domain::ajustes::Ajustes> =
        serde_json::from_value(contexto["ajustes"].clone()).map_err(|_| "Ajustes del editor inválidos.")?;
    let mut entorno = Environment::new();
    entorno.set_auto_escape_callback(|_| AutoEscape::Html);
    entorno.add_template("base.html", PAGINA).map_err(error_kit)?;
    let plantilla = entorno.get_template("base.html").map_err(error_kit)?;
    let mut sitio = BTreeMap::new();
    let css = activos::estilos_del_sitio(
        datos["acento"].as_str(),
        privada,
        contexto["original"].is_object(),
    );
    datos["privada"] = privada.into();
    if privada {
        datos["estilos"] = css.into();
    } else {
        activos::incorporar(&mut sitio, &mut datos, css);
    }
    for pagina in ["landing", "registro", "gracias", "privacidad"] {
        if (privada && !matches!(pagina, "landing" | "gracias"))
            || (pagina == "registro" && datos["c"]["registro"] == "formulario")
        {
            continue;
        }
        datos["pagina"] = pagina.into();
        if let Some(a) = &ajustes {
            datos["ajustes_css"] = a.css(pagina).map_err(|e| e.1)?.into();
        }
        datos["c"]["base"] = if pagina == "landing" { "./" } else { "../" }.into();
        let html = plantilla.render(Serde(&datos)).map_err(error_kit)?;
        let ruta = match pagina {
            "landing" => "index.html".to_owned(),
            _ => format!("{pagina}/index.html"),
        };
        sitio.insert(ruta, html.into_bytes());
    }
    Ok(sitio)
}

/// Conserva una ubicación de diagnóstico sin exponer el contexto, los campos ni el código de la plantilla.
fn error_kit(error: minijinja::Error) -> String {
    format!(
        "No se pudo componer la página en la línea {}.",
        error.line().unwrap_or_default()
    )
}

/// Comprueba el origen del formulario y prepara la composición y el tema bajo control del kit.
fn datos_publicos(c: &Value, archivos: &BTreeMap<String, String>) -> Result<Value, String> {
    let codigo = c["codigo"].as_str().unwrap_or_default();
    if codigo.is_empty()
        || !codigo
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
        || c["base"] != format!("/l/{codigo}/")
        || !matches!(c["registro"].as_str(), Some("cuestionario" | "formulario"))
    {
        return Err("La ruta o el tipo de registro de la página no son válidos.".into());
    }
    for campo in [
        &c["titular"],
        &c["consentimiento"]["texto"],
        &c["consentimiento"]["version"],
    ] {
        if campo.as_str().is_none_or(|s| s.trim().is_empty()) {
            return Err("Falta el título o el consentimiento de la página.".into());
        }
    }
    let piezas = diseno::componer(archivos)?;
    let acento = diseno::acento(archivos.get("tema.css"))?;
    let mut publico = c.clone();
    diseno::medios(&mut publico)?;
    sesiones::preparar(&mut publico)?;
    Ok(json!({
        "c": publico, "piezas": piezas, "pasos": pasos(c)?, "acento": acento,
        "titulo": diseno::titulo(c["titular"].as_str().unwrap_or_default()),
        "destino": if c["registro"] == "formulario" { "#registro".to_owned() } else {"./registro/".to_owned()}
    }))
}

/// Agrupa por paso y orden del cuestionario validado. El contacto siempre acompaña a la casilla.
fn pasos(c: &Value) -> Result<Vec<Vec<&Value>>, String> {
    let mut pasos = BTreeMap::<i64, Vec<&Value>>::new();
    for q in c["preguntas"].as_array().ok_or("Falta el cuestionario.")? {
        let paso = q["paso"].as_i64().ok_or("Falta el paso de una pregunta.")?;
        pasos.entry(paso).or_default().push(q);
    }
    let contacto = pasos.get(&1).ok_or("Falta el primer paso.")?;
    if ["nombre", "whatsapp"]
        .iter()
        .any(|tipo| !contacto.iter().any(|q| q["tipo"] == *tipo))
        || (pasos.len() != 1 && c["registro"] == "formulario")
        || !pasos.keys().copied().eq(1..=pasos.len() as i64)
    {
        return Err("Revisa el orden y los datos de contacto del registro.".into());
    }
    for preguntas in pasos.values_mut() {
        preguntas.sort_by_key(|q| q["orden"].as_i64());
    }
    Ok(pasos.into_values().collect())
}
