//! El consentimiento: si el contacto aceptó o dejó de aceptar que le escriban, para qué y por qué canal. Es un historial:
//! solo se agregan filas; el vigente de cada par (finalidad, canal) es el último.

use crate::valores::ErrorDato;
use time::OffsetDateTime;

/// Para qué se le escribe.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Finalidad {
    Promociones,
    Recordatorios,
    Reclutamiento,
}

impl Finalidad {
    /// El texto que se guarda en la base y viaja por la API.
    pub const fn como_texto(self) -> &'static str {
        match self {
            Self::Promociones => "promociones",
            Self::Recordatorios => "recordatorios",
            Self::Reclutamiento => "reclutamiento",
        }
    }

    /// Lee la finalidad desde su texto exacto; otro es un dato inválido.
    pub fn desde_texto(texto: &str) -> Result<Self, ErrorDato> {
        match texto {
            "promociones" => Ok(Self::Promociones),
            "recordatorios" => Ok(Self::Recordatorios),
            "reclutamiento" => Ok(Self::Reclutamiento),
            _ => Err(ErrorDato::de(
                "finalidad",
                "usa promociones, recordatorios o reclutamiento",
            )),
        }
    }
}

/// Por dónde se le escribe.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Canal {
    Whatsapp,
    Email,
    Llamada,
}

impl Canal {
    /// El texto que se guarda en la base y viaja por la API.
    pub const fn como_texto(self) -> &'static str {
        match self {
            Self::Whatsapp => "whatsapp",
            Self::Email => "email",
            Self::Llamada => "llamada",
        }
    }

    /// Lee el canal desde su texto exacto; otro es un dato inválido.
    pub fn desde_texto(texto: &str) -> Result<Self, ErrorDato> {
        match texto {
            "whatsapp" => Ok(Self::Whatsapp),
            "email" => Ok(Self::Email),
            "llamada" => Ok(Self::Llamada),
            _ => Err(ErrorDato::de("canal", "usa whatsapp, email o llamada")),
        }
    }
}

/// De dónde salió el consentimiento (`manual`, `formulario`, `whatsapp`…): de 1 a 60 caracteres, sin controles.
fn fuente_valida(texto: &str) -> Result<String, ErrorDato> {
    let limpio = texto.split_whitespace().collect::<Vec<_>>().join(" ");
    let largo = limpio.chars().count();
    if (1..=60).contains(&largo) && !limpio.chars().any(char::is_control) && texto.len() <= 400 {
        Ok(limpio)
    } else {
        Err(ErrorDato::de("fuente", "debe tener de 1 a 60 caracteres"))
    }
}

/// Lo necesario para registrar un consentimiento, ya validado. La hora la pone el servidor, no quien pide.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NuevoConsentimiento {
    pub finalidad: Finalidad,
    pub canal: Canal,
    /// `true` acepta; `false` retira (una baja).
    pub otorgado: bool,
    pub fuente: String,
}

impl NuevoConsentimiento {
    /// Valida cada texto con su tipo y devuelve el primer error.
    pub fn validar(finalidad: &str, canal: &str, otorgado: bool, fuente: &str) -> Result<Self, ErrorDato> {
        Ok(Self {
            finalidad: Finalidad::desde_texto(finalidad)?,
            canal: Canal::desde_texto(canal)?,
            otorgado,
            fuente: fuente_valida(fuente)?,
        })
    }
}

/// Un consentimiento ya registrado. Se arma desde el almacén.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Consentimiento {
    pub finalidad: Finalidad,
    pub canal: Canal,
    pub otorgado: bool,
    pub fuente: String,
    pub registrado_en: OffsetDateTime,
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn un_consentimiento_valido_se_arma_y_limpia_la_fuente() {
        let c =
            NuevoConsentimiento::validar("promociones", "whatsapp", true, "  formulario   de la landing ")
                .unwrap();
        assert_eq!(c.finalidad, Finalidad::Promociones);
        assert_eq!(c.canal, Canal::Whatsapp);
        assert!(c.otorgado);
        assert_eq!(c.fuente, "formulario de la landing");
    }

    #[test]
    fn la_finalidad_el_canal_y_la_fuente_fuera_de_lista_se_rechazan_con_su_campo() {
        let casos = [
            (("ofertas", "whatsapp", "manual"), "finalidad"),
            (("Promociones", "whatsapp", "manual"), "finalidad"),
            (("promociones", "sms", "manual"), "canal"),
            (("promociones", "WhatsApp", "manual"), "canal"),
            (("promociones", "whatsapp", ""), "fuente"),
            (("promociones", "whatsapp", "   "), "fuente"),
            (("promociones", "whatsapp", "a\u{0}b"), "fuente"),
        ];
        for ((f, c, fu), campo) in casos {
            assert_eq!(
                NuevoConsentimiento::validar(f, c, true, fu).unwrap_err().campo,
                campo,
                "{f} {c} {fu:?}"
            );
        }
        let larga = "x".repeat(61);
        assert_eq!(
            NuevoConsentimiento::validar("promociones", "email", false, &larga)
                .unwrap_err()
                .campo,
            "fuente"
        );
        assert!(NuevoConsentimiento::validar("promociones", "email", false, &"x".repeat(60)).is_ok());
    }

    #[test]
    fn las_listas_vuelven_a_su_texto() {
        for f in [
            Finalidad::Promociones,
            Finalidad::Recordatorios,
            Finalidad::Reclutamiento,
        ] {
            assert_eq!(Finalidad::desde_texto(f.como_texto()).unwrap(), f);
        }
        for c in [Canal::Whatsapp, Canal::Email, Canal::Llamada] {
            assert_eq!(Canal::desde_texto(c.como_texto()).unwrap(), c);
        }
    }
}
