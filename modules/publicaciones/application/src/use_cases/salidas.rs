//! Lo que el modelo devuelve, leído como tipos: el JSON de cada prompt vigente (carrusel, plantillas, post, flyer, fuente
//! y los informes de los jueces). Solo traen los campos que el arnés usa; los demás se ignoran. Un campo obligatorio que
//! falta rompe la lectura y cuenta como salida inválida. El modelo propone; el código decide qué se guarda. Las lee
//! [`super::sesion::Sesion`] y las usan `investigacion`, `carrusel`, `post`, `flyer` y `jueces`.

use serde::Deserialize;
use serde_json::Value;

/// La fuente elegida por el investigador (`research_source`).
#[derive(Debug, Deserialize)]
pub(super) struct SalidaFuente {
    pub source_id: String,
    pub fragment: String,
    #[serde(default)]
    pub idea: String,
    #[serde(default)]
    pub why: String,
    #[serde(default)]
    pub angles: Vec<String>,
    #[serde(default)]
    pub coverage: String,
    #[serde(default)]
    pub course_phase: String,
}

/// La fuente que el redactor dice usar y cómo (`adaptacion` o `cita_literal`).
#[derive(Debug, Default, Deserialize)]
pub(super) struct FuenteCitada {
    #[serde(default)]
    pub fragment: String,
    #[serde(default, rename = "use")]
    pub uso: String,
}

impl FuenteCitada {
    /// Verdadero si el redactor dice citar el fragmento tal cual.
    pub fn es_cita_literal(&self) -> bool {
        self.uso == "cita_literal"
    }
}

/// Una lámina del carrusel escrita por el modelo.
#[derive(Debug, Deserialize)]
pub(super) struct LaminaRedactada {
    pub headline: String,
    #[serde(default)]
    pub support: String,
    #[serde(default)]
    pub visual: String,
    #[serde(default)]
    pub with_person: bool,
}

/// Una publicación del carrusel (`carousel_editorial`).
#[derive(Debug, Deserialize)]
pub(super) struct PublicacionCarrusel {
    #[serde(default)]
    pub hook: String,
    pub caption: String,
    #[serde(default)]
    pub cta: String,
    #[serde(default)]
    pub hashtags: Vec<String>,
    pub slides: Vec<LaminaRedactada>,
    #[serde(default)]
    pub source: Option<FuenteCitada>,
}

/// La salida de `carousel_editorial`: una o más publicaciones; el arnés usa la primera.
#[derive(Debug, Deserialize)]
pub(super) struct SalidaCarrusel {
    pub publications: Vec<PublicacionCarrusel>,
}

/// La salida de `carousel_template`: las láminas son objetos de las plantillas de `render`.
#[derive(Debug, Deserialize)]
pub(super) struct SalidaPlantillas {
    pub family: String,
    #[serde(default)]
    pub title: String,
    pub slides: Vec<Value>,
    #[serde(default)]
    pub hook: String,
    pub caption: String,
    #[serde(default)]
    pub cta: String,
    #[serde(default)]
    pub hashtags: Vec<String>,
    #[serde(default)]
    pub source: Option<FuenteCitada>,
}

/// La variante de un post para una red (`creative_post`).
#[derive(Debug, Deserialize)]
pub(super) struct VariantePost {
    pub platform: String,
    #[serde(default)]
    pub hook: String,
    pub caption: String,
    #[serde(default)]
    pub cta: String,
    #[serde(default)]
    pub hashtags: Vec<String>,
}

/// Una opción del post: su concepto, la escena de la imagen y sus variantes por red.
#[derive(Debug, Deserialize)]
pub(super) struct OpcionPost {
    #[serde(default)]
    pub concept: String,
    #[serde(default)]
    pub visual_brief: String,
    pub variants: Vec<VariantePost>,
}

/// La salida de `creative_post`.
#[derive(Debug, Deserialize)]
pub(super) struct SalidaPost {
    pub options: Vec<OpcionPost>,
}

/// Una propuesta de flyer (`flyer_editorial`).
#[derive(Debug, Deserialize)]
pub(super) struct PublicacionFlyer {
    #[serde(default)]
    pub kicker: String,
    #[serde(default)]
    pub subtitle: String,
    #[serde(default)]
    pub bullets: Vec<String>,
    #[serde(default)]
    pub cta_text: String,
    #[serde(default)]
    pub visual: String,
    #[serde(default)]
    pub hook: String,
    pub caption: String,
    #[serde(default)]
    pub cta: String,
    #[serde(default)]
    pub hashtags: Vec<String>,
}

/// La salida de `flyer_editorial`.
#[derive(Debug, Deserialize)]
pub(super) struct SalidaFlyer {
    pub publications: Vec<PublicacionFlyer>,
}

/// El informe del juez de una lámina (`slide_qa`).
#[derive(Debug, Deserialize)]
pub(super) struct SalidaQaLamina {
    pub verdict: String,
    #[serde(default)]
    pub spelling_errors: Vec<String>,
    #[serde(default)]
    pub fix_instructions: String,
    #[serde(default)]
    pub palette_ok: Option<bool>,
    #[serde(default)]
    pub numbering_ok: Option<bool>,
    #[serde(default)]
    pub unwanted_elements: Vec<String>,
    #[serde(default)]
    pub text_over_face: bool,
    #[serde(default)]
    pub identity_match: Option<String>,
    #[serde(default)]
    pub design_match: Option<String>,
    #[serde(default)]
    pub protected_characters: Vec<String>,
    #[serde(default)]
    pub malformed_letters: Vec<String>,
}

/// Un dato crítico leído por el juez del flyer.
#[derive(Debug, Deserialize)]
pub(super) struct DatoLeido {
    #[serde(default)]
    pub field: String,
    #[serde(default)]
    pub found: String,
}

/// El informe del juez del flyer (`flyer_qa`).
#[derive(Debug, Deserialize)]
pub(super) struct SalidaQaFlyer {
    pub verdict: String,
    #[serde(default)]
    pub fix_instructions: String,
    #[serde(default)]
    pub critical_data: Vec<DatoLeido>,
}
