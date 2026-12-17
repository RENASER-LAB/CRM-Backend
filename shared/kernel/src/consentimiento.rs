//! Lo que un consentimiento cubre: para qué se le escribe a la persona y por qué canal. Lo comparten contactos (que guarda el
//! historial) y seguimiento (que dice, en cada registro de una landing, qué cubre el texto que la persona aceptó). Los valores son
//! los de las restricciones `CHECK` de `contactos.consentimientos`; no se agrega ninguno sin cambiar esa tabla.

/// Para qué se le escribe a la persona.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum FinalidadConsentimiento {
    Promociones,
    Recordatorios,
    Reclutamiento,
}

impl FinalidadConsentimiento {
    /// El texto que se guarda en la base y viaja por la API.
    pub const fn como_texto(self) -> &'static str {
        match self {
            Self::Promociones => "promociones",
            Self::Recordatorios => "recordatorios",
            Self::Reclutamiento => "reclutamiento",
        }
    }

    /// Lee la finalidad desde su texto exacto; otro es `None`.
    pub fn desde_texto(texto: &str) -> Option<Self> {
        match texto {
            "promociones" => Some(Self::Promociones),
            "recordatorios" => Some(Self::Recordatorios),
            "reclutamiento" => Some(Self::Reclutamiento),
            _ => None,
        }
    }
}

/// Por dónde se le escribe a la persona.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum CanalConsentimiento {
    Whatsapp,
    Email,
    Llamada,
}

impl CanalConsentimiento {
    /// El texto que se guarda en la base y viaja por la API.
    pub const fn como_texto(self) -> &'static str {
        match self {
            Self::Whatsapp => "whatsapp",
            Self::Email => "email",
            Self::Llamada => "llamada",
        }
    }

    /// Lee el canal desde su texto exacto; otro es `None`.
    pub fn desde_texto(texto: &str) -> Option<Self> {
        match texto {
            "whatsapp" => Some(Self::Whatsapp),
            "email" => Some(Self::Email),
            "llamada" => Some(Self::Llamada),
            _ => None,
        }
    }
}

/// Una cobertura del consentimiento: aceptó que le escriban con esa finalidad por ese canal. Una aceptación puede cubrir varias
/// (según lo que diga el texto de cada landing) y se guarda una fila del historial por cada una.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct CoberturaConsentimiento {
    pub finalidad: FinalidadConsentimiento,
    pub canal: CanalConsentimiento,
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn las_listas_vuelven_a_su_texto_y_otro_texto_no_es_de_la_lista() {
        for f in [
            FinalidadConsentimiento::Promociones,
            FinalidadConsentimiento::Recordatorios,
            FinalidadConsentimiento::Reclutamiento,
        ] {
            assert_eq!(FinalidadConsentimiento::desde_texto(f.como_texto()), Some(f));
        }
        for c in [
            CanalConsentimiento::Whatsapp,
            CanalConsentimiento::Email,
            CanalConsentimiento::Llamada,
        ] {
            assert_eq!(CanalConsentimiento::desde_texto(c.como_texto()), Some(c));
        }
        assert_eq!(FinalidadConsentimiento::desde_texto("Promociones"), None);
        assert_eq!(CanalConsentimiento::desde_texto("sms"), None);
    }
}
