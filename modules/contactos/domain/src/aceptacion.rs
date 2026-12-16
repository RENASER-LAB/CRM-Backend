//! Lo que una persona aceptó al llenar una landing: la prueba de su consentimiento y los datos que dejó. Se valida una vez, en la
//! frontera, y no puede existir inválida. Lo usa el caso de uso de contactos que registra la aceptación (`RegistrarAceptacionDeLanding`).

use crate::valores::{Correo, ErrorDato, NombreContacto};
use std::net::IpAddr;

/// La finalidad con la que se guarda la aceptación de una landing.
pub const FINALIDAD_DE_LANDING: &str = "promociones";
/// El canal con el que se guarda la aceptación de una landing.
pub const CANAL_DE_LANDING: &str = "whatsapp";
/// La fuente de esas filas del historial.
pub const FUENTE_DE_LANDING: &str = "landing";

/// Tope de la versión del texto y del texto mismo.
const MAX_VERSION: usize = 40;
const MAX_TEXTO: usize = 2_000;

/// La aceptación ya validada: nombre y correo limpios (si vinieron), versión y texto sin caracteres de control y la IP.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AceptacionValida {
    pub nombre: Option<NombreContacto>,
    pub correo: Option<Correo>,
    pub version: String,
    pub texto: String,
    pub ip: Option<IpAddr>,
}

/// Un texto de 1 a `max` caracteres sin controles (el texto permite saltos de línea), o el error del campo.
fn texto_valido(campo: &'static str, valor: &str, max: usize, con_saltos: bool) -> Result<String, ErrorDato> {
    let limpio = valor.trim();
    let largo = limpio.chars().count();
    let control = limpio
        .chars()
        .any(|c| c.is_control() && !(con_saltos && (c == '\n' || c == '\r')));
    if (1..=max).contains(&largo) && !control && valor.len() <= max * 4 {
        Ok(limpio.to_owned())
    } else {
        Err(ErrorDato::de(
            campo,
            "texto vacío, muy largo o con caracteres de control",
        ))
    }
}

impl AceptacionValida {
    /// Valida el nombre y el correo (si vinieron) con sus tipos, y la versión y el texto del consentimiento. Devuelve el primer
    /// error con el campo que falló.
    pub fn validar(
        nombre: Option<&str>,
        correo: Option<&str>,
        version: &str,
        texto: &str,
        ip: Option<IpAddr>,
    ) -> Result<Self, ErrorDato> {
        Ok(Self {
            nombre: nombre.map(NombreContacto::nuevo).transpose()?,
            correo: correo.map(Correo::nuevo).transpose()?,
            version: texto_valido("version", version, MAX_VERSION, false)?,
            texto: texto_valido("texto", texto, MAX_TEXTO, true)?,
            ip,
        })
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn una_aceptacion_valida_se_limpia() {
        let a = AceptacionValida::validar(
            Some("  Ana   Pérez "),
            Some(" ANA@Correo.com "),
            "2026-11-v1",
            " Autorizo a RENASER. ",
            Some("203.0.113.9".parse().unwrap()),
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
        let casos: [(Option<&str>, Option<&str>, &str, &str, &str); 8] = [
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
                AceptacionValida::validar(n, c, v, t, None).unwrap_err().campo,
                campo,
                "{campo}"
            );
        }
        assert!(AceptacionValida::validar(None, None, "v1", "a\u{7}b", None).is_err());
        assert!(AceptacionValida::validar(None, None, "v1", "línea 1\nlínea 2", None).is_ok());
    }
}
