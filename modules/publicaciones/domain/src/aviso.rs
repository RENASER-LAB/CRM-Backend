//! Avisos de las reglas deterministas: n8n los guarda como texto en `qa.warnings` y no bloquea (el equipo decide);
//! aquí son un tipo y [`Aviso::mensaje`] devuelve el mismo texto que escribe n8n. Los producen `caption`, `hashtags`,
//! `laminas`, `cita` y `flyer`; los lee quien guarda la publicación para dejarlos junto a ella.

use crate::flyer::CampoCritico;

/// Una advertencia sobre una publicación. No impide guardarla: la persona que aprueba decide.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Aviso {
    /// El caption supera el tope de la red (`build_workflows.py:731`).
    CaptionSuperaLimite { max: usize },
    /// Promesa que la marca no puede hacer (`:724`, `:732`).
    PromesaNoPermitida,
    /// Quedó un marcador `[COMPLETAR` sin llenar (`:733`).
    FaltanDatosPorCompletar,
    /// Menos hashtags de los esperados (`:2461`, `:2488`).
    HashtagsIncompletos { esperados: usize, quedaron: usize },
    /// Cantidad de láminas fuera del rango pedido, en modo plantillas (`:2449-2450`).
    LaminasFueraDeRango { llegaron: usize },
    /// Se esperaba una sola lámina (`:2495-2497`).
    LaminaUnicaEsperada { llegaron: usize },
    /// Un carrusel con menos láminas que el mínimo (`:2495-2497`).
    CarruselCorto { minimo: usize, llegaron: usize },
    /// La cita literal no está tal cual en la fuente (`:2451-2452`, `:2498-2499`).
    CitaLiteralNoCoincide,
    /// El fragmento investigado no se encontró en la transcripción (`:2453`, `:2500`).
    FragmentoSinVerificar,
    /// La biblioteca no tenía fuentes para el tema y el carrusel se redactó solo con el tema y el brief (spec 012, decisión 25).
    SinFuenteDeBiblioteca,
    /// Un dato crítico del flyer no cabe en el diseño (`:6611`).
    DatoCriticoMuyLargo { campo: CampoCritico, largo: usize },
    /// El caption no copia exactos fecha, hora, lugar o precio del evento (`:6618-6619`).
    CaptionSinDatosExactos { campos: Vec<CampoCritico> },
    /// Kicker, subtítulo o viñetas más largos de lo recomendado (`:6617`).
    TextosDelFlyerLargos,
    /// El texto trae un enlace o teléfono cuando el enlace lo pone el sistema (`:6621-6622`).
    EnlaceOTelefonoEnTexto,
}

impl Aviso {
    /// El texto del aviso, igual al que escribe n8n en `qa.warnings`.
    pub fn mensaje(&self) -> String {
        match self {
            Self::CaptionSuperaLimite { max } => format!("caption supera {max} caracteres"),
            Self::PromesaNoPermitida => "posible promesa no permitida".to_owned(),
            Self::FaltanDatosPorCompletar => "faltan datos por completar".to_owned(),
            Self::HashtagsIncompletos { esperados, quedaron } => {
                format!("se esperaban {esperados} hashtags y quedaron {quedaron}")
            }
            Self::LaminasFueraDeRango { llegaron } => {
                format!("cantidad de láminas fuera del rango pedido: {llegaron}")
            }
            Self::LaminaUnicaEsperada { llegaron } => {
                format!("se esperaba 1 lámina y llegaron {llegaron}")
            }
            Self::CarruselCorto { minimo, llegaron } => {
                format!("un carrusel necesita al menos {minimo} láminas y llegaron {llegaron}")
            }
            Self::CitaLiteralNoCoincide => {
                "la cita literal no coincide exactamente con el fragmento investigado".to_owned()
            }
            Self::FragmentoSinVerificar => {
                "el fragmento de la investigación no se pudo verificar en la transcripción".to_owned()
            }
            Self::SinFuenteDeBiblioteca => {
                "Sin fuente de la biblioteca: el carrusel se redactó solo con el tema y el brief.".to_owned()
            }
            Self::DatoCriticoMuyLargo { campo, largo } => format!(
                "{} muy largo para el flyer ({largo} caracteres)",
                campo.etiqueta().to_lowercase()
            ),
            Self::CaptionSinDatosExactos { campos } => format!(
                "el texto de publicación no copia exactos: {}",
                campos
                    .iter()
                    .map(|c| c.etiqueta().to_lowercase())
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
            Self::TextosDelFlyerLargos => "textos del flyer más largos de lo recomendado".to_owned(),
            Self::EnlaceOTelefonoEnTexto => {
                "el texto trae un enlace o un teléfono: el enlace lo pone el sistema según la cuenta"
                    .to_owned()
            }
        }
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn los_mensajes_son_los_de_n8n() {
        assert_eq!(
            Aviso::CaptionSuperaLimite { max: 2200 }.mensaje(),
            "caption supera 2200 caracteres"
        );
        assert_eq!(
            Aviso::HashtagsIncompletos {
                esperados: 10,
                quedaron: 7
            }
            .mensaje(),
            "se esperaban 10 hashtags y quedaron 7"
        );
        assert_eq!(
            Aviso::CarruselCorto {
                minimo: 3,
                llegaron: 2
            }
            .mensaje(),
            "un carrusel necesita al menos 3 láminas y llegaron 2"
        );
        assert_eq!(
            Aviso::LaminaUnicaEsperada { llegaron: 0 }.mensaje(),
            "se esperaba 1 lámina y llegaron 0"
        );
        assert_eq!(
            Aviso::LaminasFueraDeRango { llegaron: 12 }.mensaje(),
            "cantidad de láminas fuera del rango pedido: 12"
        );
        assert_eq!(
            Aviso::PromesaNoPermitida.mensaje(),
            "posible promesa no permitida"
        );
        assert_eq!(
            Aviso::FaltanDatosPorCompletar.mensaje(),
            "faltan datos por completar"
        );
        assert!(
            Aviso::CitaLiteralNoCoincide
                .mensaje()
                .starts_with("la cita literal")
        );
        assert!(Aviso::FragmentoSinVerificar.mensaje().contains("transcripción"));
        assert_eq!(
            Aviso::SinFuenteDeBiblioteca.mensaje(),
            "Sin fuente de la biblioteca: el carrusel se redactó solo con el tema y el brief."
        );
        assert_eq!(
            Aviso::DatoCriticoMuyLargo {
                campo: CampoCritico::Inscripcion,
                largo: 75
            }
            .mensaje(),
            "inscripción muy largo para el flyer (75 caracteres)"
        );
        assert_eq!(
            Aviso::CaptionSinDatosExactos {
                campos: vec![CampoCritico::Fecha, CampoCritico::Hora]
            }
            .mensaje(),
            "el texto de publicación no copia exactos: fecha, hora"
        );
        assert_eq!(
            Aviso::TextosDelFlyerLargos.mensaje(),
            "textos del flyer más largos de lo recomendado"
        );
        assert!(
            Aviso::EnlaceOTelefonoEnTexto
                .mensaje()
                .contains("enlace lo pone el sistema")
        );
    }
}
