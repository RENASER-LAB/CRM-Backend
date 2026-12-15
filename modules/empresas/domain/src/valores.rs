//! Valores de una empresa que se validan al construirse: si existen, son válidos.

/// Un dato que no cumple su regla: qué campo y por qué, en palabras para la persona.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{campo}: {motivo}")]
pub struct ErrorDato {
    pub campo: &'static str,
    pub motivo: String,
}

impl ErrorDato {
    fn nuevo(campo: &'static str, motivo: &str) -> Self {
        Self {
            campo,
            motivo: motivo.to_owned(),
        }
    }
}

/// Nombre visible de la empresa: de 2 a 120 caracteres, sin espacios de más ni caracteres de control.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Nombre(String);

impl Nombre {
    pub const MIN: usize = 2;
    pub const MAX: usize = 120;

    /// Valida y limpia el nombre: quita espacios al borde y junta los repetidos.
    pub fn nuevo(texto: &str) -> Result<Self, ErrorDato> {
        let limpio = texto.split_whitespace().collect::<Vec<_>>().join(" ");
        let largo = limpio.chars().count();
        if !(Self::MIN..=Self::MAX).contains(&largo) {
            return Err(ErrorDato::nuevo("nombre", "debe tener entre 2 y 120 caracteres"));
        }
        if limpio.chars().any(char::is_control) {
            return Err(ErrorDato::nuevo("nombre", "no puede tener caracteres de control"));
        }
        Ok(Self(limpio))
    }

    pub fn como_texto(&self) -> &str {
        &self.0
    }
}

/// Nombre corto para la dirección (`renaser`, `escuela-renaser`): de 3 a 40 letras minúsculas, números y guiones
/// sueltos, sin guion al borde. No cambia una vez creado.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Slug(String);

impl Slug {
    pub const MIN: usize = 3;
    pub const MAX: usize = 40;

    /// Valida el slug tal como llega: no lo corrige, para que la dirección sea la que la persona escribió.
    pub fn nuevo(texto: &str) -> Result<Self, ErrorDato> {
        let valido = (Self::MIN..=Self::MAX).contains(&texto.len())
            && texto
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
            && !texto.starts_with('-')
            && !texto.ends_with('-')
            && !texto.contains("--");
        if valido {
            Ok(Self(texto.to_owned()))
        } else {
            Err(ErrorDato::nuevo(
                "slug",
                "usa de 3 a 40 letras minúsculas, números y guiones sueltos, sin guion al inicio ni al final",
            ))
        }
    }

    pub fn como_texto(&self) -> &str {
        &self.0
    }
}

/// RUC de la empresa: 11 dígitos.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ruc(String);

impl Ruc {
    /// Valida que sean exactamente 11 dígitos, sin espacios.
    pub fn nuevo(texto: &str) -> Result<Self, ErrorDato> {
        if texto.len() == 11 && texto.chars().all(|c| c.is_ascii_digit()) {
            Ok(Self(texto.to_owned()))
        } else {
            Err(ErrorDato::nuevo("ruc", "debe tener exactamente 11 dígitos"))
        }
    }

    pub fn como_texto(&self) -> &str {
        &self.0
    }
}

/// Zona horaria con nombre IANA (`America/Lima`) o `UTC`. Con ella se muestran las horas de la empresa.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ZonaHoraria(String);

impl ZonaHoraria {
    pub const POR_DEFECTO: &'static str = "America/Lima";

    /// Valida la forma `Región/Ciudad` (o `UTC`). Que la zona exista de verdad lo confirma la base al guardar.
    pub fn nueva(texto: &str) -> Result<Self, ErrorDato> {
        let forma_iana = texto.contains('/')
            && !texto.starts_with('/')
            && !texto.ends_with('/')
            && texto.len() <= 64
            && texto
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || "/_-+".contains(c));
        if texto == "UTC" || forma_iana {
            Ok(Self(texto.to_owned()))
        } else {
            Err(ErrorDato::nuevo(
                "zona_horaria",
                "usa un nombre como America/Lima",
            ))
        }
    }

    /// La zona de Lima, la de Renaser.
    pub fn por_defecto() -> Self {
        Self(Self::POR_DEFECTO.to_owned())
    }

    pub fn como_texto(&self) -> &str {
        &self.0
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn nombre_se_limpia_y_respeta_su_largo() {
        assert_eq!(
            Nombre::nuevo("  Escuela   Renaser ").unwrap().como_texto(),
            "Escuela Renaser"
        );
        assert_eq!(Nombre::nuevo("a").unwrap_err().campo, "nombre");
        assert!(Nombre::nuevo(&"x".repeat(121)).is_err());
        assert!(Nombre::nuevo("Hola\u{7}").is_err());
    }

    #[test]
    fn slug_acepta_solo_minusculas_numeros_y_guiones_sueltos() {
        assert!(Slug::nuevo("escuela-renaser-2").is_ok());
        for malo in [
            "ab",
            "Renaser",
            "con espacio",
            "-borde",
            "borde-",
            "doble--guion",
            "ñandu",
        ] {
            assert!(Slug::nuevo(malo).is_err(), "{malo} debería fallar");
        }
    }

    #[test]
    fn ruc_tiene_11_digitos() {
        assert!(Ruc::nuevo("20601234567").is_ok());
        for malo in ["2060123456", "206012345678", "2060123456A", " 20601234567"] {
            assert!(Ruc::nuevo(malo).is_err(), "{malo} debería fallar");
        }
    }

    #[test]
    fn zona_horaria_acepta_iana_o_utc() {
        assert!(ZonaHoraria::nueva("America/Lima").is_ok());
        assert!(ZonaHoraria::nueva("UTC").is_ok());
        for malo in ["Lima", "/Lima", "America/", "America/Lima;DROP"] {
            assert!(ZonaHoraria::nueva(malo).is_err(), "{malo} debería fallar");
        }
        assert_eq!(ZonaHoraria::por_defecto().como_texto(), "America/Lima");
    }
}
