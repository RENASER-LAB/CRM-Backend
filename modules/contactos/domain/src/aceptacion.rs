//! Lo que una persona aceptó al llenar una landing: la prueba de su consentimiento y los datos que dejó. Se valida una vez, en la
//! frontera, y no puede existir inválida. Lo usa el caso de uso de contactos que registra la aceptación (`RegistrarAceptacionDeLanding`).

use crate::valores::{Correo, ErrorDato, NombreContacto};
use kernel::CoberturaConsentimiento;
use std::net::IpAddr;

/// La fuente de esas filas del historial.
pub const FUENTE_DE_LANDING: &str = "landing";

/// Tope de la versión del texto y del texto mismo.
const MAX_VERSION: usize = 40;
const MAX_TEXTO: usize = 2_000;

/// La aceptación ya validada: nombre y correo limpios (si vinieron), versión y texto sin caracteres de control, la IP y lo que cubre
/// (al menos una cobertura, sin repetir y en el orden en que llegaron). Su `Debug` no imprime datos personales.
#[derive(Clone, PartialEq, Eq)]
pub struct AceptacionValida {
    pub nombre: Option<NombreContacto>,
    pub correo: Option<Correo>,
    pub version: String,
    pub texto: String,
    pub ip: Option<IpAddr>,
    pub cubre: Vec<CoberturaConsentimiento>,
}

impl std::fmt::Debug for AceptacionValida {
    /// Solo la versión del texto y lo que cubre; nunca el nombre, el correo, el texto ni la IP.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AceptacionValida")
            .field("version", &self.version)
            .field("cubre", &self.cubre)
            .finish_non_exhaustive()
    }
}

/// Un texto de 1 a `max` caracteres sin controles (el texto permite saltos de línea), o el error del campo. Mide los bytes antes
/// de recorrerlo, para rechazar uno gigante sin leerlo.
fn texto_valido(campo: &'static str, valor: &str, max: usize, con_saltos: bool) -> Result<String, ErrorDato> {
    let malo = || ErrorDato::de(campo, "texto vacío, muy largo o con caracteres de control");
    if valor.len() > max * 4 {
        return Err(malo());
    }
    let limpio = valor.trim();
    let control = limpio
        .chars()
        .any(|c| c.is_control() && !(con_saltos && (c == '\n' || c == '\r')));
    if (1..=max).contains(&limpio.chars().count()) && !control {
        Ok(limpio.to_owned())
    } else {
        Err(malo())
    }
}

impl AceptacionValida {
    /// Valida el nombre y el correo (si vinieron) con sus tipos, la versión y el texto del consentimiento y lo que cubre: una lista
    /// vacía es un error del campo `cubre`, y las coberturas repetidas se guardan una sola vez. Devuelve el primer error con el campo
    /// que falló.
    pub fn validar(
        nombre: Option<&str>,
        correo: Option<&str>,
        version: &str,
        texto: &str,
        ip: Option<IpAddr>,
        cubre: &[CoberturaConsentimiento],
    ) -> Result<Self, ErrorDato> {
        let mut sin_repetir = Vec::with_capacity(cubre.len());
        for c in cubre {
            if !sin_repetir.contains(c) {
                sin_repetir.push(*c);
            }
        }
        if sin_repetir.is_empty() {
            return Err(ErrorDato::de(
                "cubre",
                "debe cubrir al menos una finalidad y canal",
            ));
        }
        Ok(Self {
            nombre: nombre.map(NombreContacto::nuevo).transpose()?,
            correo: correo.map(Correo::nuevo).transpose()?,
            version: texto_valido("version", version, MAX_VERSION, false)?,
            texto: texto_valido("texto", texto, MAX_TEXTO, true)?,
            ip,
            cubre: sin_repetir,
        })
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use kernel::{CanalConsentimiento, FinalidadConsentimiento};

    const WHATSAPP: CoberturaConsentimiento = CoberturaConsentimiento {
        finalidad: FinalidadConsentimiento::Promociones,
        canal: CanalConsentimiento::Whatsapp,
    };
    const CORREO: CoberturaConsentimiento = CoberturaConsentimiento {
        finalidad: FinalidadConsentimiento::Promociones,
        canal: CanalConsentimiento::Email,
    };

    #[test]
    fn lo_que_cubre_no_puede_estar_vacio_y_las_repetidas_se_guardan_una_vez() {
        // Aceptación: 027-A14
        let vacia = AceptacionValida::validar(None, None, "v1", "t", None, &[]).unwrap_err();
        assert_eq!(vacia.campo, "cubre");
        let a = AceptacionValida::validar(None, None, "v1", "t", None, &[CORREO, WHATSAPP, CORREO, WHATSAPP])
            .unwrap();
        assert_eq!(
            a.cubre,
            vec![CORREO, WHATSAPP],
            "sin repetir y en el orden de llegada"
        );
    }

    #[test]
    fn una_aceptacion_valida_se_limpia() {
        let a = AceptacionValida::validar(
            Some("  Ana   Pérez "),
            Some(" ANA@Correo.com "),
            "2026-11-v1",
            " Autorizo a RENASER. ",
            Some("203.0.113.9".parse().unwrap()),
            &[WHATSAPP],
        )
        .unwrap();
        assert_eq!(a.nombre.unwrap().como_texto(), "Ana Pérez");
        assert_eq!(a.correo.unwrap().como_texto(), "ana@correo.com");
        assert_eq!(
            (a.version.as_str(), a.texto.as_str()),
            ("2026-11-v1", "Autorizo a RENASER.")
        );
    }

    #[test]
    fn cada_campo_malo_dice_cual_es() {
        let largo = "x".repeat(MAX_TEXTO + 1);
        let casos = [
            (Some("A"), None, "v1", "t", "nombre"),
            (None, Some("sin-arroba"), "v1", "t", "correo"),
            (None, None, "", "t", "version"),
            (None, None, "   ", "t", "version"),
            (None, None, "v\u{0}1", "t", "version"),
            (None, None, &"v".repeat(41), "t", "version"),
            (None, None, "v1", "", "texto"),
            (None, None, "v1", &largo, "texto"),
        ];
        for (n, c, v, t, campo) in casos {
            assert_eq!(
                AceptacionValida::validar(n, c, v, t, None, &[WHATSAPP])
                    .unwrap_err()
                    .campo,
                campo,
                "{campo}"
            );
        }
        assert!(AceptacionValida::validar(None, None, "v1", "a\u{7}b", None, &[WHATSAPP]).is_err());
        assert!(AceptacionValida::validar(None, None, "v1", "línea 1\nlínea 2", None, &[WHATSAPP]).is_ok());
    }
}
