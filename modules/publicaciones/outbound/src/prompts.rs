//! Los prompts vigentes, embebidos en el binario con `include_str!`. Son los de `N8NPublicaciones/prompts/registry.json`
//! con estado ACTIVE, copiados a `prompts/` junto con su esquema JSON; los viejos no se copian. `prompts/vigentes.json`
//! guarda las filas del registro de las que salen, y una prueba comprueba que coincidan con esta tabla. Implementa
//! [`Prompts`]; lo usa el caso de uso `producir`.

use publicaciones_application::ports::outbound::{ClavePrompt, PromptVigente, Prompts};

/// Una fila de la tabla: de qué clave es, su versión, su texto y su esquema (si el modelo debe responder JSON), más los
/// nombres de archivo para poder cotejarlos con el registro.
// `clave`, `archivo` y `archivo_esquema` solo los lee la prueba que coteja la tabla con el registro.
#[allow(dead_code)]
struct Entrada {
    clave: ClavePrompt,
    version: &'static str,
    archivo: &'static str,
    archivo_esquema: Option<&'static str>,
    texto: &'static str,
    esquema: Option<&'static str>,
}

/// Arma una [`Entrada`] leyendo los archivos de `prompts/` en la compilación.
macro_rules! entrada {
    ($clave:expr, $version:literal, $archivo:literal, sin_esquema) => {
        Entrada {
            clave: $clave,
            version: $version,
            archivo: $archivo,
            archivo_esquema: None,
            texto: include_str!(concat!("../prompts/", $archivo)),
            esquema: None,
        }
    };
    ($clave:expr, $version:literal, $archivo:literal, $esquema:literal) => {
        Entrada {
            clave: $clave,
            version: $version,
            archivo: $archivo,
            archivo_esquema: Some($esquema),
            texto: include_str!(concat!("../prompts/", $archivo)),
            esquema: Some(include_str!(concat!("../prompts/", $esquema))),
        }
    };
}

/// Un prompt por cada [`ClavePrompt`], en el mismo orden que [`ClavePrompt::TODAS`] (el índice lo fija [`entrada_de`]).
const TABLA: [Entrada; 12] = [
    entrada!(
        ClavePrompt::CarruselEditorial,
        "1.6.0",
        "carousel_editorial.v1.6.0.md",
        "carousel_editorial.v1.3.schema.json"
    ),
    entrada!(
        ClavePrompt::PostCreativo,
        "1.4.0",
        "creative_post.v1.4.0.md",
        "creative_post.v1.3.schema.json"
    ),
    entrada!(
        ClavePrompt::FlyerEditorial,
        "1.1.0",
        "flyer_editorial.v1.1.md",
        "flyer_editorial.schema.json"
    ),
    entrada!(
        ClavePrompt::LaminaVisual,
        "1.2.0",
        "slide_visual.v1.2.md",
        sin_esquema
    ),
    entrada!(
        ClavePrompt::FlyerVisual,
        "1.1.0",
        "flyer_visual.v1.1.md",
        sin_esquema
    ),
    entrada!(
        ClavePrompt::LaminaQa,
        "1.3.0",
        "slide_qa.v1.3.md",
        "slide_qa.v1.3.schema.json"
    ),
    entrada!(
        ClavePrompt::FlyerQa,
        "1.1.0",
        "flyer_qa.v1.1.md",
        "flyer_qa.schema.json"
    ),
    entrada!(
        ClavePrompt::ImagenVisual,
        "1.0.0",
        "image_visual.v1.md",
        sin_esquema
    ),
    entrada!(
        ClavePrompt::FuenteDeInvestigacion,
        "1.1.1",
        "research_source.v1.1.1.md",
        "research_source.v1.1.schema.json"
    ),
    entrada!(
        ClavePrompt::CarruselPlantillas,
        "1.1.0",
        "carousel_template.v1.1.0.md",
        "carousel_template.v1.schema.json"
    ),
    entrada!(
        ClavePrompt::CorregirLamina,
        "1.0.0",
        "slide_fix.v1.md",
        "slide_fix.schema.json"
    ),
    entrada!(
        ClavePrompt::FlyerReferencia,
        "1.0.0",
        "flyer_reference.v1.md",
        "flyer_reference.schema.json"
    ),
];

/// Los prompts vigentes embebidos. No tiene estado: se crea con [`PromptsEmbebidos::nuevo`] y se clona gratis.
#[derive(Debug, Clone, Copy, Default)]
pub struct PromptsEmbebidos;

impl PromptsEmbebidos {
    pub fn nuevo() -> Self {
        Self
    }
}

/// La fila de una clave. El `match` es exhaustivo: una clave nueva no compila hasta que tenga su fila; una prueba comprueba
/// que cada índice apunte a su propia clave.
fn entrada_de(clave: ClavePrompt) -> &'static Entrada {
    let indice = match clave {
        ClavePrompt::CarruselEditorial => 0,
        ClavePrompt::PostCreativo => 1,
        ClavePrompt::FlyerEditorial => 2,
        ClavePrompt::LaminaVisual => 3,
        ClavePrompt::FlyerVisual => 4,
        ClavePrompt::LaminaQa => 5,
        ClavePrompt::FlyerQa => 6,
        ClavePrompt::ImagenVisual => 7,
        ClavePrompt::FuenteDeInvestigacion => 8,
        ClavePrompt::CarruselPlantillas => 9,
        ClavePrompt::CorregirLamina => 10,
        ClavePrompt::FlyerReferencia => 11,
    };
    &TABLA[indice]
}

impl Prompts for PromptsEmbebidos {
    /// Da la fila de la clave con [`entrada_de`]: su versión, su texto y su esquema.
    fn vigente(&self, clave: ClavePrompt) -> PromptVigente {
        let e = entrada_de(clave);
        PromptVigente {
            clave,
            version: e.version,
            texto: e.texto,
            esquema_json: e.esquema,
        }
    }
}

#[cfg(test)]
mod pruebas {
    #![allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]
    use super::*;
    use serde_json::Value;
    use std::collections::BTreeSet;
    use std::path::Path;

    /// Las filas de `prompts/vigentes.json`, copia de las ACTIVE de `registry.json` que se usan.
    fn registro() -> Vec<Value> {
        let texto = include_str!("../prompts/vigentes.json");
        serde_json::from_str(texto).unwrap_or_default()
    }

    #[test]
    fn cada_clave_tiene_su_fila_en_su_lugar() {
        for (i, clave) in ClavePrompt::TODAS.iter().enumerate() {
            assert_eq!(TABLA[i].clave, *clave, "la fila {i}");
            assert_eq!(entrada_de(*clave).clave, *clave);
        }
    }

    #[test]
    fn la_tabla_coincide_con_las_filas_vigentes_del_registro() {
        let filas = registro();
        assert_eq!(filas.len(), TABLA.len());
        for e in &TABLA {
            let fila = filas
                .iter()
                .find(|f| f["prompt_key"] == e.clave.clave_del_registro())
                .unwrap_or_else(|| panic!("falta {} en vigentes.json", e.clave.clave_del_registro()));
            assert_eq!(fila["status"], "ACTIVE");
            assert_eq!(fila["version"], e.version, "{}", e.clave.clave_del_registro());
            assert_eq!(fila["system_file"], e.archivo);
            assert_eq!(
                fila["schema_file"],
                e.archivo_esquema.map_or(Value::Null, Value::from)
            );
        }
    }

    #[test]
    fn cada_texto_trae_contenido_y_cada_esquema_es_un_json_valido() {
        let p = PromptsEmbebidos::nuevo();
        for clave in ClavePrompt::TODAS {
            let v = p.vigente(clave);
            assert!(v.texto.trim().len() > 100, "{clave:?} sin texto");
            assert!(!v.version.is_empty());
            if let Some(esquema) = v.esquema_json {
                let json: Value = serde_json::from_str(esquema).unwrap_or(Value::Null);
                assert!(json.is_object(), "el esquema de {clave:?} no es un objeto JSON");
            }
        }
    }

    #[test]
    fn solo_los_de_respuesta_json_traen_esquema() {
        let p = PromptsEmbebidos::nuevo();
        for clave in [
            ClavePrompt::LaminaVisual,
            ClavePrompt::FlyerVisual,
            ClavePrompt::ImagenVisual,
        ] {
            assert_eq!(
                p.vigente(clave).esquema_json,
                None,
                "{clave:?} describe una imagen, no responde JSON"
            );
        }
        for clave in [
            ClavePrompt::CarruselEditorial,
            ClavePrompt::LaminaQa,
            ClavePrompt::FlyerQa,
        ] {
            assert!(p.vigente(clave).esquema_json.is_some(), "{clave:?}");
        }
    }

    #[test]
    fn la_carpeta_no_guarda_versiones_viejas() {
        let esperados: BTreeSet<String> = TABLA
            .iter()
            .flat_map(|e| [Some(e.archivo), e.archivo_esquema])
            .flatten()
            .chain(["vigentes.json"])
            .map(str::to_owned)
            .collect();
        let carpeta = Path::new(env!("CARGO_MANIFEST_DIR")).join("prompts");
        let hay: BTreeSet<String> = std::fs::read_dir(carpeta)
            .unwrap()
            .map(|f| f.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(hay, esperados);
    }
}
