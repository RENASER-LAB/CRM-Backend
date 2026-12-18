//! Valores de un archivo que se validan al construirse: no pueden existir inválidos (arquitectura, sección 7).

/// Un dato que no cumple su regla: qué campo y por qué.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{campo}: {motivo}")]
pub struct ErrorDato {
    pub campo: &'static str,
    pub motivo: String,
}

/// Arma el error de un campo.
pub(crate) fn error(campo: &'static str, motivo: &str) -> ErrorDato {
    ErrorDato {
        campo,
        motivo: motivo.into(),
    }
}

/// Los únicos tipos que guarda el módulo: lo que produce el agente de publicaciones (imágenes PNG, JPEG y WEBP, y video
/// MP4). Sumar uno es una decisión del dueño y una migración nueva (la base repite la lista con una restricción).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TipoMime {
    Png,
    Jpeg,
    Webp,
    Mp4,
    /// Una página HTML de una landing subida a mano (spec 024, B1).
    Html,
    /// Página y fuentes de diseño del generador de campañas.
    Zip,
}

impl TipoMime {
    /// Lee el tipo como llega (`image/png`…): sin espacios al borde y sin distinguir mayúsculas. Cualquier otro texto,
    /// con parámetros incluidos (`image/png; x=y`), no se acepta.
    pub fn desde_texto(texto: &str) -> Result<Self, ErrorDato> {
        match texto.trim().to_ascii_lowercase().as_str() {
            "image/png" => Ok(Self::Png),
            "image/jpeg" => Ok(Self::Jpeg),
            "image/webp" => Ok(Self::Webp),
            "video/mp4" => Ok(Self::Mp4),
            "text/html" => Ok(Self::Html),
            "application/zip" => Ok(Self::Zip),
            _ => Err(error(
                "tipo_mime",
                "solo se guardan image/png, image/jpeg, image/webp, video/mp4, text/html y application/zip",
            )),
        }
    }

    /// El texto que se guarda en la base y se devuelve a quien lee.
    pub const fn como_texto(self) -> &'static str {
        match self {
            Self::Png => "image/png",
            Self::Jpeg => "image/jpeg",
            Self::Webp => "image/webp",
            Self::Mp4 => "video/mp4",
            Self::Html => "text/html",
            Self::Zip => "application/zip",
        }
    }
}

/// La huella SHA-256 del contenido, en 64 caracteres hexadecimales en minúscula. Identifica el contenido dentro de una
/// empresa (el mismo contenido no se guarda dos veces) y, por su forma fija, es seguro como nombre de archivo en el disco:
/// no puede llevar `/`, `..` ni nada que salga del directorio.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Huella(String);

impl Huella {
    /// Largo de una huella SHA-256 en hexadecimal.
    pub const LARGO: usize = 64;

    /// Acepta solo 64 caracteres entre `0-9` y `a-f`. La huella la calcula PostgreSQL; esto la vuelve a revisar al
    /// recibirla y al leerla de la base.
    pub fn desde_texto(texto: &str) -> Result<Self, ErrorDato> {
        let valida = texto.len() == Self::LARGO
            && texto
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b));
        if valida {
            Ok(Self(texto.to_owned()))
        } else {
            Err(error(
                "huella",
                "debe ser un SHA-256 de 64 caracteres hexadecimales en minúscula",
            ))
        }
    }

    /// La huella como texto.
    pub fn como_texto(&self) -> &str {
        &self.0
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn los_seis_tipos_permitidos_se_aceptan_y_vuelven_a_su_texto() {
        for t in [
            "image/png",
            "image/jpeg",
            "image/webp",
            "video/mp4",
            "text/html",
            "application/zip",
        ] {
            assert_eq!(TipoMime::desde_texto(t).unwrap().como_texto(), t);
        }
    }

    #[test]
    fn el_tipo_se_normaliza_sin_espacios_ni_mayusculas() {
        assert_eq!(TipoMime::desde_texto("  IMAGE/PNG ").unwrap(), TipoMime::Png);
    }

    #[test]
    fn un_tipo_no_permitido_se_rechaza() {
        for t in [
            "image/gif",
            "image/svg+xml",
            "application/pdf",
            "video/webm",
            "application/x-zip",
            "text/html; charset=utf-8",
            "image/png; charset=x",
            "image/",
            "",
        ] {
            let e = TipoMime::desde_texto(t).unwrap_err();
            assert_eq!(e.campo, "tipo_mime", "{t}");
        }
    }

    #[test]
    fn la_huella_de_64_hexadecimales_en_minuscula_se_acepta() {
        let h = "0123456789abcdef".repeat(4);
        assert_eq!(Huella::desde_texto(&h).unwrap().como_texto(), h);
    }

    #[test]
    fn una_huella_con_otra_forma_se_rechaza() {
        let buena = "a".repeat(64);
        let casos = [
            "a".repeat(63),
            "a".repeat(65),
            "A".repeat(64),
            "g".repeat(64),
            format!("{}/", "a".repeat(63)),
            format!("../{}", "a".repeat(61)),
            format!("{}\n", "a".repeat(63)),
            String::new(),
        ];
        assert!(Huella::desde_texto(&buena).is_ok());
        for c in casos {
            assert_eq!(Huella::desde_texto(&c).unwrap_err().campo, "huella", "{c:?}");
        }
    }
}
