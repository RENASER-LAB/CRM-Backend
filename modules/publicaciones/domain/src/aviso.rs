//! Avisos de las reglas deterministas: n8n los guarda como texto en `qa.warnings` y no bloquea (el equipo decide);
//! aquí son un tipo y [`Aviso::mensaje`] devuelve el mismo texto que escribe n8n. Los producen `caption`, `hashtags`,
//! `laminas` y `cita`; los lee quien guarda la publicación para dejarlos junto a ella.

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
    }
}
