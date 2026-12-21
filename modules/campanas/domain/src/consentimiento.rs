//! La casilla de consentimiento de una landing (`landings.consentimiento`): su versión, su texto y lo que cubre. Son los límites
//! de la firma de seguimiento (`RegistrarDesdeLanding`): versión de 1 a 40, texto de 1 a 2 000 y al menos una cobertura. La 024
//! solo admite `promociones` o `recordatorios` por `whatsapp` o `email` (plan §4.3).

use crate::error::{ErrorCampanas, dato};
use kernel::{CanalConsentimiento, CoberturaConsentimiento, FinalidadConsentimiento};

/// Largo máximo de la versión, en caracteres.
pub const VERSION_MAX: usize = 40;
/// Largo máximo del texto, en caracteres.
pub const TEXTO_MAX: usize = 2_000;

/// Lo que dice y cubre la casilla. Solo existe válido: se arma con [`ConsentimientoDeLanding::nuevo`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConsentimientoDeLanding {
    version: String,
    texto: String,
    cubre: Vec<CoberturaConsentimiento>,
}

impl ConsentimientoDeLanding {
    /// Valida versión, texto y coberturas (sin repetidas, ordenadas) contra los límites de arriba.
    pub fn nuevo(
        version: &str,
        texto: &str,
        mut cubre: Vec<CoberturaConsentimiento>,
    ) -> Result<Self, ErrorCampanas> {
        let version = version.trim();
        let n = version.chars().count();
        if n == 0 || n > VERSION_MAX || version.chars().any(char::is_control) {
            return Err(dato(
                "consentimiento.version",
                "la versión tiene de 1 a 40 caracteres",
            ));
        }
        let t = texto.trim();
        let n = t.chars().count();
        if n == 0 || n > TEXTO_MAX {
            return Err(dato(
                "consentimiento.texto",
                "el texto tiene de 1 a 2 000 caracteres",
            ));
        }
        cubre.sort();
        cubre.dedup();
        if cubre.is_empty() {
            return Err(dato(
                "consentimiento.cubre",
                "la casilla cubre al menos una finalidad por un canal",
            ));
        }
        let admitida = |c: &CoberturaConsentimiento| {
            matches!(
                c.finalidad,
                FinalidadConsentimiento::Promociones | FinalidadConsentimiento::Recordatorios
            ) && matches!(
                c.canal,
                CanalConsentimiento::Whatsapp | CanalConsentimiento::Email
            )
        };
        if !cubre.iter().all(admitida) {
            return Err(dato(
                "consentimiento.cubre",
                "solo promociones o recordatorios, por whatsapp o email",
            ));
        }
        Ok(Self {
            version: version.to_owned(),
            texto: t.to_owned(),
            cubre,
        })
    }

    pub fn version(&self) -> &str {
        &self.version
    }

    pub fn texto(&self) -> &str {
        &self.texto
    }

    pub fn cubre(&self) -> &[CoberturaConsentimiento] {
        &self.cubre
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    fn c(f: FinalidadConsentimiento, k: CanalConsentimiento) -> CoberturaConsentimiento {
        CoberturaConsentimiento {
            finalidad: f,
            canal: k,
        }
    }

    #[test]
    fn promociones_por_whatsapp_se_acepta_y_sin_cobertura_no() {
        // Aceptación: 024-A44
        // Aceptación: 024-A77
        let w = c(
            FinalidadConsentimiento::Promociones,
            CanalConsentimiento::Whatsapp,
        );
        let ok = ConsentimientoDeLanding::nuevo("v1", "Acepto", vec![w, w]).unwrap();
        assert_eq!(ok.cubre(), &[w]);
        assert!(ConsentimientoDeLanding::nuevo("v1", "Acepto", vec![]).is_err());
        let llamada = c(FinalidadConsentimiento::Promociones, CanalConsentimiento::Llamada);
        assert!(ConsentimientoDeLanding::nuevo("v1", "Acepto", vec![llamada]).is_err());
        let reclut = c(FinalidadConsentimiento::Reclutamiento, CanalConsentimiento::Email);
        assert!(ConsentimientoDeLanding::nuevo("v1", "Acepto", vec![reclut]).is_err());
    }

    #[test]
    fn version_y_texto_respetan_sus_limites() {
        let w = c(FinalidadConsentimiento::Recordatorios, CanalConsentimiento::Email);
        assert!(ConsentimientoDeLanding::nuevo("", "x", vec![w]).is_err());
        assert!(ConsentimientoDeLanding::nuevo(&"v".repeat(41), "x", vec![w]).is_err());
        assert!(ConsentimientoDeLanding::nuevo(&"v".repeat(40), "x", vec![w]).is_ok());
        assert!(ConsentimientoDeLanding::nuevo("v1", "  ", vec![w]).is_err());
        assert!(ConsentimientoDeLanding::nuevo("v1", &"t".repeat(2_001), vec![w]).is_err());
    }
}
