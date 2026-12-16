//! Puerto de salida de los prompts: el texto y el esquema JSON vigentes de cada clave. Los prompts son datos versionados
//! (los de `N8NPublicaciones/prompts/registry.json` con estado ACTIVE), no código: el adaptador de `publicaciones-outbound`
//! los trae embebidos; otro adaptador podría leerlos de la base. Los usa el caso de uso `producir` para armar las
//! instrucciones, el esquema JSON y el prompt de imagen de cada pedido a la IA.

/// Cada prompt que usa el agente. Una clave nueva exige también su archivo y su fila en el registro del adaptador.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ClavePrompt {
    /// Redacta el carrusel (investigación y láminas).
    CarruselEditorial,
    /// Redacta la imagen individual (post).
    PostCreativo,
    /// Redacta el flyer.
    FlyerEditorial,
    /// Describe la imagen de una lámina del carrusel.
    LaminaVisual,
    /// Describe las imágenes del flyer.
    FlyerVisual,
    /// Juez de una lámina.
    LaminaQa,
    /// Juez del flyer.
    FlyerQa,
    /// Describe la imagen del post.
    ImagenVisual,
    /// Elige el fragmento de la biblioteca y su cita literal.
    FuenteDeInvestigacion,
    /// Arma las láminas del carrusel para las plantillas de `render`.
    CarruselPlantillas,
    /// Corrige una lámina que el juez rechazó.
    CorregirLamina,
    /// Lee un flyer de referencia.
    FlyerReferencia,
}

impl ClavePrompt {
    /// Todas las claves, para recorrerlas (por ejemplo en las pruebas del adaptador).
    pub const TODAS: [Self; 12] = [
        Self::CarruselEditorial,
        Self::PostCreativo,
        Self::FlyerEditorial,
        Self::LaminaVisual,
        Self::FlyerVisual,
        Self::LaminaQa,
        Self::FlyerQa,
        Self::ImagenVisual,
        Self::FuenteDeInvestigacion,
        Self::CarruselPlantillas,
        Self::CorregirLamina,
        Self::FlyerReferencia,
    ];

    /// El `prompt_key` tal como está en `registry.json`.
    pub const fn clave_del_registro(self) -> &'static str {
        match self {
            Self::CarruselEditorial => "carousel_editorial",
            Self::PostCreativo => "creative_post",
            Self::FlyerEditorial => "flyer_editorial",
            Self::LaminaVisual => "slide_visual",
            Self::FlyerVisual => "flyer_visual",
            Self::LaminaQa => "slide_qa",
            Self::FlyerQa => "flyer_qa",
            Self::ImagenVisual => "image_visual",
            Self::FuenteDeInvestigacion => "research_source",
            Self::CarruselPlantillas => "carousel_template",
            Self::CorregirLamina => "slide_fix",
            Self::FlyerReferencia => "flyer_reference",
        }
    }
}

/// El prompt vigente de una clave: su versión (para dejarla en la ejecución), el texto del sistema y, si el modelo debe
/// responder JSON, el esquema.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PromptVigente {
    pub clave: ClavePrompt,
    pub version: &'static str,
    pub texto: &'static str,
    pub esquema_json: Option<&'static str>,
}

/// Dar el prompt vigente de cada clave.
pub trait Prompts: Send + Sync {
    /// El prompt vigente. Siempre existe: el adaptador tiene una entrada por cada [`ClavePrompt`] (lo comprueba su prueba).
    fn vigente(&self, clave: ClavePrompt) -> PromptVigente;
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn cada_clave_tiene_un_nombre_de_registro_distinto() {
        let nombres: HashSet<_> = ClavePrompt::TODAS
            .iter()
            .map(|c| c.clave_del_registro())
            .collect();
        assert_eq!(nombres.len(), ClavePrompt::TODAS.len());
    }
}
