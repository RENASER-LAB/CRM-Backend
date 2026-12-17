//! Valores de una persona que se validan al construirse.

/// Un dato que no cumple su regla: qué campo y por qué.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{campo}: {motivo}")]
pub struct ErrorDato {
    pub campo: &'static str,
    pub motivo: String,
}

/// Correo de la persona, en minúsculas y sin espacios: con él se la reconoce en todas sus empresas.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Correo(String);

impl Correo {
    pub const MAX: usize = 254;

    /// Normaliza (minúsculas, sin espacios al borde) y revisa la forma `nombre@dominio.algo`, sin espacios ni caracteres de control
    /// (un salto de línea o un nulo en un correo podría colarse en una cabecera). Lo mismo exigen `Correo` de notificaciones y de
    /// contactos; `apps/api/tests/correo_comun.rs` comprueba que los tres decidan igual.
    pub fn nuevo(texto: &str) -> Result<Self, ErrorDato> {
        let c = texto.trim().to_lowercase();
        let forma_valida = c.len() <= Self::MAX
            && !c.chars().any(|ch| ch.is_whitespace() || ch.is_control())
            && c.split_once('@').is_some_and(|(local, dominio)| {
                !local.is_empty()
                    && !dominio.contains('@')
                    && dominio.contains('.')
                    && !dominio.starts_with('.')
                    && !dominio.ends_with('.')
            });
        if forma_valida {
            Ok(Self(c))
        } else {
            Err(ErrorDato {
                campo: "correo",
                motivo: "escribe un correo como nombre@empresa.com".into(),
            })
        }
    }

    pub fn como_texto(&self) -> &str {
        &self.0
    }
}

/// Nombre de la persona: de 2 a 120 caracteres, sin espacios de más ni caracteres de control.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NombrePersona(String);

impl NombrePersona {
    /// Valida y limpia el nombre: quita espacios al borde y junta los repetidos.
    pub fn nuevo(texto: &str) -> Result<Self, ErrorDato> {
        let limpio = texto.split_whitespace().collect::<Vec<_>>().join(" ");
        let largo = limpio.chars().count();
        if !(2..=120).contains(&largo) || limpio.chars().any(char::is_control) {
            return Err(ErrorDato {
                campo: "nombre",
                motivo: "debe tener entre 2 y 120 caracteres".into(),
            });
        }
        Ok(Self(limpio))
    }

    pub fn como_texto(&self) -> &str {
        &self.0
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn correo_se_normaliza_a_minusculas() {
        assert_eq!(
            Correo::nuevo("  Rosa.Quispe@Renaser.PE ").unwrap().como_texto(),
            "rosa.quispe@renaser.pe"
        );
    }

    #[test]
    fn correo_con_mala_forma_se_rechaza() {
        for malo in [
            "rosa",
            "@renaser.pe",
            "rosa@",
            "rosa@renaser",
            "ro sa@renaser.pe",
            "a@b@c.pe",
            "rosa@.pe",
            "rosa\u{0}@renaser.pe",
            "rosa@renaser.pe\u{0}",
            "ro\u{1b}sa@renaser.pe",
            "rosa\u{7f}@renaser.pe",
            "rosa@renaser.pe\r\nBcc: otro@x.pe",
        ] {
            assert!(Correo::nuevo(malo).is_err(), "{malo:?} debería fallar");
        }
    }

    #[test]
    fn nombre_de_persona_se_limpia_y_respeta_su_largo() {
        assert_eq!(
            NombrePersona::nuevo(" Rosa   Quispe ").unwrap().como_texto(),
            "Rosa Quispe"
        );
        assert!(NombrePersona::nuevo("R").is_err());
    }
}
