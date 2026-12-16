//! Valores de un correo que se validan al construirse: no pueden existir inválidos (arquitectura, sección 7).

/// Un dato que no cumple su regla: qué campo y por qué.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{campo}: {motivo}")]
pub struct ErrorDato {
    pub campo: &'static str,
    pub motivo: String,
}

/// Arma el error de un campo.
fn error(campo: &'static str, motivo: &str) -> ErrorDato {
    ErrorDato {
        campo,
        motivo: motivo.into(),
    }
}

/// Correo del destinatario, en minúsculas y sin espacios. La misma forma que pide el módulo de usuarios
/// (`nombre@dominio.algo`); la valida cada módulo porque el dominio de uno no depende del de otro.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Correo(String);

impl Correo {
    pub const MAX: usize = 254;

    /// Normaliza (minúsculas, sin espacios al borde) y revisa la forma `nombre@dominio.algo`, sin caracteres de control.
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
            Err(error("correo", "escribe un correo como nombre@empresa.com"))
        }
    }

    /// El correo como texto.
    pub fn como_texto(&self) -> &str {
        &self.0
    }
}

/// Nombre con el que se saluda al destinatario: de 1 a 120 caracteres, sin caracteres de control.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NombreDestinatario(String);

impl NombreDestinatario {
    /// Junta los espacios repetidos y exige de 1 a 120 caracteres sin control (un salto de línea en un nombre podría
    /// colarse en una cabecera del correo).
    pub fn nuevo(texto: &str) -> Result<Self, ErrorDato> {
        if texto.chars().any(char::is_control) {
            return Err(error("nombre", "no puede llevar caracteres de control"));
        }
        let limpio = texto.split_whitespace().collect::<Vec<_>>().join(" ");
        if !(1..=120).contains(&limpio.chars().count()) {
            return Err(error("nombre", "debe tener entre 1 y 120 caracteres"));
        }
        Ok(Self(limpio))
    }

    /// El nombre como texto.
    pub fn como_texto(&self) -> &str {
        &self.0
    }
}

/// Asunto del correo: de 1 a 200 caracteres en una sola línea.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Asunto(String);

impl Asunto {
    pub const MAX: usize = 200;

    /// Quita los espacios al borde y exige una sola línea (sin caracteres de control) de 1 a [`Self::MAX`] caracteres.
    pub fn nuevo(texto: &str) -> Result<Self, ErrorDato> {
        let t = texto.trim();
        if t.chars().any(char::is_control) {
            return Err(error(
                "asunto",
                "debe ser una sola línea, sin caracteres de control",
            ));
        }
        if !(1..=Self::MAX).contains(&t.chars().count()) {
            return Err(error("asunto", "debe tener entre 1 y 200 caracteres"));
        }
        Ok(Self(t.to_owned()))
    }

    /// El asunto como texto.
    pub fn como_texto(&self) -> &str {
        &self.0
    }
}

/// Cuerpo del correo, solo texto plano: de 1 a 10 000 caracteres; admite saltos de línea y tabuladores, no otros
/// caracteres de control.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cuerpo(String);

impl Cuerpo {
    pub const MAX: usize = 10_000;

    /// Exige texto no vacío, de hasta [`Self::MAX`] caracteres y sin caracteres de control salvo `\n`, `\r` y `\t`.
    pub fn nuevo(texto: &str) -> Result<Self, ErrorDato> {
        let sin_control = texto
            .chars()
            .all(|c| !c.is_control() || matches!(c, '\n' | '\r' | '\t'));
        if !sin_control {
            return Err(error("cuerpo", "no puede llevar caracteres de control"));
        }
        if texto.trim().is_empty() || texto.chars().count() > Self::MAX {
            return Err(error("cuerpo", "debe tener entre 1 y 10000 caracteres"));
        }
        Ok(Self(texto.to_owned()))
    }

    /// El cuerpo como texto.
    pub fn como_texto(&self) -> &str {
        &self.0
    }
}

/// Clave de idempotencia de un envío: identifica el hecho que lo origina. De 1 a 200 caracteres de `a-z`, `A-Z`, `0-9`,
/// `:`, `_`, `-` y `.`. El mismo hecho siempre arma la misma clave.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Clave(String);

impl Clave {
    pub const MAX: usize = 200;

    /// Exige de 1 a [`Self::MAX`] caracteres de la lista permitida.
    pub fn nueva(texto: &str) -> Result<Self, ErrorDato> {
        let valida = (1..=Self::MAX).contains(&texto.len())
            && texto
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, ':' | '_' | '-' | '.'));
        if valida {
            Ok(Self(texto.to_owned()))
        } else {
            Err(error(
                "clave",
                "debe tener de 1 a 200 caracteres: letras, números, «:», «_», «-» y «.»",
            ))
        }
    }

    /// La clave como texto.
    pub fn como_texto(&self) -> &str {
        &self.0
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn el_correo_se_normaliza_a_minusculas() {
        assert_eq!(
            Correo::nuevo("  Rosa.Quispe@Renaser.PE ").unwrap().como_texto(),
            "rosa.quispe@renaser.pe"
        );
    }

    #[test]
    fn un_correo_con_mala_forma_o_con_control_se_rechaza() {
        for malo in [
            "rosa",
            "@renaser.pe",
            "rosa@",
            "rosa@renaser",
            "ro sa@renaser.pe",
            "a@b@c.pe",
            "rosa@.pe",
            "rosa@renaser.pe\r\nBcc: otro@x.pe",
            "rosa\u{0}@renaser.pe",
        ] {
            assert!(Correo::nuevo(malo).is_err(), "{malo:?} debería fallar");
        }
        assert!(Correo::nuevo(&format!("{}@renaser.pe", "a".repeat(250))).is_err());
    }

    // Aceptación: 010-R14
    #[test]
    fn el_nombre_se_limpia_y_rechaza_el_control() {
        assert_eq!(
            NombreDestinatario::nuevo(" Rosa   Quispe ").unwrap().como_texto(),
            "Rosa Quispe"
        );
        assert!(NombreDestinatario::nuevo("Rosa\nBcc: x@y.pe").is_err());
        assert!(NombreDestinatario::nuevo("   ").is_err());
        assert!(NombreDestinatario::nuevo(&"a".repeat(121)).is_err());
    }

    // Aceptación: 010-R14
    #[test]
    fn el_asunto_es_una_sola_linea() {
        assert_eq!(Asunto::nuevo("  Hola ").unwrap().como_texto(), "Hola");
        assert!(Asunto::nuevo("Hola\r\nBcc: x@y.pe").is_err());
        assert!(Asunto::nuevo("").is_err());
        assert!(Asunto::nuevo(&"a".repeat(201)).is_err());
        assert!(Asunto::nuevo(&"a".repeat(200)).is_ok());
    }

    // Aceptación: 010-R14
    #[test]
    fn el_cuerpo_admite_saltos_de_linea_pero_no_otros_controles() {
        assert!(Cuerpo::nuevo("Hola\n\nGracias\t.").is_ok());
        assert!(Cuerpo::nuevo("Hola\u{7}").is_err());
        assert!(Cuerpo::nuevo("  \n ").is_err());
        assert!(Cuerpo::nuevo(&"a".repeat(10_001)).is_err());
    }

    #[test]
    fn la_clave_solo_admite_caracteres_simples() {
        assert!(Clave::nueva("persona-agregada:1:2").is_ok());
        for mala in ["", "con espacio", "ñandú", &"a".repeat(201)] {
            assert!(Clave::nueva(mala).is_err(), "{mala:?} debería fallar");
        }
    }
}
