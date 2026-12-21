//! Contrato del editor de la 024. Solo el kit emite la hoja, nunca el diseñador.
use super::Dato;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};

const PROPIEDADES: &[&str] = &[
    "font-size",
    "font-weight",
    "font-style",
    "line-height",
    "letter-spacing",
    "text-align",
    "text-transform",
    "color",
    "background-color",
    "opacity",
    "width",
    "max-width",
    "height",
    "min-height",
    "object-fit",
    "object-position",
    "border-radius",
    "padding-top",
    "padding-bottom",
    "margin-top",
    "margin-bottom",
    "display",
    "order",
    "flex-direction",
];
const INVALIDO: Dato = Dato(
    "ajustes",
    "Revisa la propiedad, el valor y el selector del editor.",
);

#[derive(Clone, Copy, Default, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "lowercase")]
enum Dispositivo {
    #[default]
    Todos,
    Celular,
    Escritorio,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Regla {
    id: String,
    pagina: String,
    #[serde(default)]
    dispositivo: Dispositivo,
    selector: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    etiqueta: Option<String>,
    propiedades: BTreeMap<String, String>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields, default)]
pub struct Ajustes {
    version: u8,
    tema: BTreeMap<String, String>,
    reglas: Vec<Regla>,
}

impl Default for Ajustes {
    /// La ausencia de edición conserva intacto el resultado anterior del kit.
    fn default() -> Self {
        Self {
            version: 1,
            tema: BTreeMap::new(),
            reglas: vec![],
        }
    }
}

/// El id del panel y cada variable de tema comparten el mismo alfabeto.
fn identificador(s: &str) -> bool {
    !s.is_empty()
        && s.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

/// El selector identifica un elemento del kit. No admite escapes, comentarios ni bloques.
fn selector(s: &str) -> bool {
    !s.trim().is_empty()
        && s.len() <= 400
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b" .-_:[]()=\"'#>+~".contains(&b))
}

/// Los valores simples y las funciones numéricas no pueden abrir recursos, reglas ni etiquetas.
fn valor(s: &str) -> bool {
    if s.trim().is_empty()
        || s.len() > 80
        || s.contains("/*")
        || !s
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"# +-.,%()/*".contains(&b))
    {
        return false;
    }
    let mut nivel = 0;
    for (i, b) in s.bytes().enumerate() {
        if b == b'(' {
            let funcion = s[..i].split(|c: char| !c.is_ascii_alphabetic()).next_back();
            if !matches!(
                funcion,
                Some("clamp" | "calc" | "min" | "max" | "rgb" | "rgba" | "hsl" | "hsla" | "var")
            ) {
                return false;
            }
            nivel += 1;
        } else if b == b')' {
            nivel -= 1;
            if nivel < 0 {
                return false;
            }
        }
    }
    nivel == 0 && !s.to_ascii_lowercase().contains("expression")
}

impl Ajustes {
    /// Valida la edición completa antes de guardarla y al recuperar los datos para el kit.
    pub fn validar(&self) -> Result<(), Dato> {
        if self.version != 1
            || self.reglas.len() > 800
            || !self
                .tema
                .iter()
                .all(|(k, v)| k.strip_prefix("--").is_some_and(identificador) && valor(v))
        {
            return Err(INVALIDO);
        }
        let mut ids = HashSet::new();
        for regla in &self.reglas {
            if !identificador(&regla.id)
                || regla.id.len() > 40
                || !ids.insert(&regla.id)
                || !matches!(
                    regla.pagina.as_str(),
                    "landing" | "registro" | "gracias" | "privacidad"
                )
                || !selector(&regla.selector)
                || regla.etiqueta.as_ref().is_some_and(|e| e.chars().count() > 120)
                || regla.propiedades.is_empty()
                || !regla
                    .propiedades
                    .iter()
                    .all(|(k, v)| PROPIEDADES.contains(&k.as_str()) && valor(v))
            {
                return Err(INVALIDO);
            }
        }
        Ok(())
    }

    /// Las reglas por dispositivo se pintan después de las comunes y solo en su página.
    pub fn css(&self, pagina: &str) -> Result<String, Dato> {
        self.validar()?;
        let mut css = String::new();
        if !self.tema.is_empty() {
            css.push_str(&format!(":root:root{{{}}}\n", declaraciones(&self.tema, "")));
        }
        for (dispositivo, media) in [
            (Dispositivo::Todos, ""),
            (Dispositivo::Celular, "max-width: 899.98px"),
            (Dispositivo::Escritorio, "min-width: 900px"),
        ] {
            let mut grupo = String::new();
            for r in self
                .reglas
                .iter()
                .filter(|r| r.pagina == pagina && r.dispositivo == dispositivo)
            {
                grupo.push_str(&format!(
                    "{}{{{}}}\n",
                    r.selector,
                    declaraciones(&r.propiedades, " !important")
                ));
            }
            if media.is_empty() {
                css.push_str(&grupo);
            } else if !grupo.is_empty() {
                css.push_str(&format!("@media ({media}){{\n{grupo}}}\n"));
            }
        }
        Ok(css)
    }
}

/// El orden estable evita que la huella cambie por el orden de las claves del JSON.
fn declaraciones(campos: &BTreeMap<String, String>, sufijo: &str) -> String {
    campos
        .iter()
        .map(|(k, v)| format!("{k}:{}{sufijo}", v.trim()))
        .collect::<Vec<_>>()
        .join(";")
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod pruebas {
    use super::*;

    /// Las variantes comunes y por dispositivo conservan su prioridad tras recargar.
    #[test]
    fn orden_y_destino() {
        let a:Ajustes = serde_json::from_value(serde_json::json!({"reglas":[
            {"id":"a","pagina":"landing","dispositivo":"celular","selector":"h1","propiedades":{"font-size":"42px"}},
            {"id":"b","pagina":"landing","selector":"h1","propiedades":{"font-size":"clamp(2rem, 6vw, 4rem)"}},
            {"id":"c","pagina":"landing","dispositivo":"escritorio","selector":"h1","propiedades":{"font-size":"60px"}}
        ]})).unwrap();
        assert_eq!(a.css("registro").unwrap(), "");
        let css = a.css("landing").unwrap();
        assert!(css.starts_with("h1{font-size:clamp("));
        assert!(css.contains("max-width: 899.98px") && css.contains("min-width: 900px"));
        assert!(css.find("42px") < css.find("60px"));
    }

    /// Las propiedades y variables del tema pasan por la misma validación.
    #[test]
    fn rechaza_estilos_activos() {
        // Seguridad: nunca se interpolan estilos de red, escapes o bloques libres.
        for v in [
            "URL(a)",
            "uRl (a)",
            r"u\72l(a)",
            "@import",
            ";color:red",
            "/*",
            "expression(a)",
            "</style>",
            "image-set(a)",
            "var(--x, url(a))",
        ] {
            let a = Ajustes {
                tema: BTreeMap::from([("--rn-acento".into(), v.into())]),
                ..Ajustes::default()
            };
            assert_eq!(a.validar(), Err(INVALIDO), "{v}");
        }
        for s in ["h1{color:red}", "</style>", "@import", r"h\31", "/*"] {
            assert!(!selector(s));
        }
    }
}
