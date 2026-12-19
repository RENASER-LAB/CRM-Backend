//! Reglas de selección y presentación de la página de una campaña.
pub mod revision;
pub mod ajustes;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, HashSet};
use uuid::Uuid;

#[derive(Clone, Deserialize, Serialize)]
pub struct Origen {
    pub version: i32,
    pub archivo: Option<Uuid>,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Referencia {
    pub referencia: String,
    pub modo: String,
}

#[derive(Clone, Default, Deserialize, Serialize)]
pub struct Seleccion {
    /// La asigna el servidor al encolar y nunca se recalcula al retomar una reserva.
    #[serde(default)]
    pub origen: Option<Origen>,
    pub ponentes: Vec<Uuid>,
    #[serde(default)]
    pub fotos: Vec<Uuid>,
    #[serde(default)]
    pub videos: Vec<Uuid>,
    #[serde(default)]
    pub referencias: Vec<Referencia>,
    pub indicaciones: String,
    #[serde(default)]
    pub cantidad_fotos_ia: Option<u8>,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Dato(pub &'static str, pub &'static str);

impl Seleccion {
    /// Solo se piden personas concretas de la marca, sin duplicados.
    pub fn validar(&self) -> Result<(), Dato> {
        revision::validar_seleccion(&self.referencias, &self.videos)?;
        if let Some(n) = self.cantidad_fotos_ia
            && (!(1..=3).contains(&n) || self.ponentes.len() != 1 || self.fotos.len() > 4)
        {
            return Err(Dato(
                "cantidad",
                "Elige un ponente, hasta cuatro referencias y de una a tres fotos.",
            ));
        }
        if self.ponentes.is_empty()
            || self.ponentes.iter().collect::<HashSet<_>>().len() != self.ponentes.len()
        {
            return Err(Dato("ponentes", "Elige al menos un ponente y evita repetirlo."));
        }
        if self.fotos.iter().collect::<HashSet<_>>().len() != self.fotos.len() {
            return Err(Dato("fotos", "Evita repetir una foto."));
        }
        if self.indicaciones.chars().count() > 5000 || self.indicaciones.contains('\0') {
            return Err(Dato(
                "indicaciones",
                "Las indicaciones admiten hasta 5 000 caracteres de texto.",
            ));
        }
        Ok(())
    }

    /// La primera línea selecciona variantes del kit. El texto libre nunca se interpreta como código.
    pub fn estilos(&self) -> Vec<&str> {
        let linea = self
            .indicaciones
            .lines()
            .next()
            .and_then(|l| l.strip_prefix("Estilos: "))
            .unwrap_or_default();
        let mut estilos: Vec<_> = linea
            .split(',')
            .filter(|s| matches!(*s, "sobrio" | "energia" | "premium" | "menos-texto" | "claros"))
            .collect();
        if estilos.contains(&"claros") {
            estilos.retain(|&s| s != "premium");
        }
        estilos
    }

    /// El diseñador de ensayo ofrece composiciones deterministas a partir de variantes conocidas.
    pub fn diseno_de_ensayo(&self) -> BTreeMap<String, String> {
        let estilos = self.estilos();
        let color = if estilos.contains(&"premium") {
            "#fad85d"
        } else {
            "#4fb3ff"
        };
        let piezas = if estilos.contains(&"energia") {
            "{{ BotonRegistro() }}{{ Ponente() }}{{ Sesiones() }}{{ Imagen() }}{{ Registro() }}"
        } else {
            "{{ BotonRegistro() }}{{ Sesiones() }}{{ Ponente() }}{{ Imagen() }}{{ Registro() }}"
        };
        let piezas = if self.videos.is_empty() {
            piezas.to_string()
        } else {
            piezas.replace("{{ Registro() }}", "{{ VideoLigero() }}{{ Registro() }}")
        };
        BTreeMap::from([
            ("landing/index.html".into(), piezas),
            ("tema.css".into(), format!(":root {{ --rn-acento: {color}; }}")),
        ])
    }
}

/// La ausencia de datos opcionales produce avisos. Las preguntas y el consentimiento son obligatorios.
pub fn validar_contexto(contexto: &Value) -> Result<Vec<String>, Dato> {
    if contexto["preguntas"].as_array().is_none_or(Vec::is_empty) {
        return Err(Dato(
            "preguntas",
            "Guarda las preguntas del registro antes de generar la página.",
        ));
    }
    if ["version", "texto"].iter().any(|k| {
        contexto["consentimiento"][k]
            .as_str()
            .is_none_or(|s| s.trim().is_empty())
    }) {
        return Err(Dato(
            "consentimiento",
            "Guarda el consentimiento antes de generar la página.",
        ));
    }
    let mut avisos = Vec::new();
    if contexto["sesiones"].as_array().is_none_or(Vec::is_empty) {
        avisos.push("Se omitió la agenda porque el evento aún no tiene sesiones.".into());
    }
    if contexto["fotos"].as_array().is_none_or(Vec::is_empty) {
        avisos.push("Se omitió la galería porque no hay fotos autorizadas.".into());
    }
    Ok(avisos)
}

/// El diseñador no puede sustituir la base, el formulario, el seguimiento ni archivos fuera del kit.
pub fn validar_fuentes(archivos: &BTreeMap<String, String>) -> Result<(), Dato> {
    if !archivos.contains_key("landing/index.html")
        || archivos.iter().any(|(ruta, c)| {
            !matches!(ruta.as_str(), "landing/index.html" | "tema.css")
                || c.len() > 500 * 1024
                || c.contains('\0')
        })
    {
        return Err(Dato(
            "diseno",
            "La propuesta intenta reemplazar una parte fija de la página.",
        ));
    }
    Ok(())
}

#[cfg(test)]
mod pruebas {
    use super::*;

    /// Ni una ruta relativa ni el reemplazo directo del registro pueden entrar en el paquete.
    #[test]
    fn fuentes_limitadas_al_diseno() {
        // Aceptación: 033-R10
        // Seguridad: el diseñador no puede publicar ficheros propios.
        let mut seleccion = Seleccion {
            origen: None,
            cantidad_fotos_ia: None,
            ponentes: vec![Uuid::nil()],
            fotos: Vec::new(),
            videos: Vec::new(),
            referencias: Vec::new(),
            indicaciones: "Estilos: claros,premium,energia\n<script>".into(),
        };
        assert_eq!(seleccion.estilos(), vec!["claros", "energia"]);
        let fuentes = seleccion.diseno_de_ensayo();
        assert!(validar_fuentes(&fuentes).is_ok());
        for ruta in [
            "../index.html",
            "registro/index.html",
            "base.html",
            "script.js",
            "/tema.css",
        ] {
            let mut alteradas = fuentes.clone();
            alteradas.insert(ruta.into(), "html".into());
            assert!(validar_fuentes(&alteradas).is_err());
        }
        seleccion.ponentes.push(Uuid::nil());
        assert!(seleccion.validar().is_err());
    }
}
