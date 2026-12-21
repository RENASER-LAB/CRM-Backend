//! Dominio de anuncios (spec 024, B1): las cuentas que anuncian y los recursos que B1 registra (Pixels de Meta y textos de
//! marca). Los ponentes, fotos, cifras y testimonios llegan con el generador (B2). Sin base ni HTTP (ARCH-01).

/// Un dato que no cumple su regla; `campo` es el nombre de la API.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{campo}: {motivo}")]
pub struct ErrorDato {
    pub campo: &'static str,
    pub motivo: &'static str,
}

fn error(campo: &'static str, motivo: &'static str) -> ErrorDato {
    ErrorDato { campo, motivo }
}

/// Un texto de 1 a `max` caracteres sin caracteres de control, sin espacios al borde.
fn texto(campo: &'static str, t: &str, max: usize, motivo: &'static str) -> Result<String, ErrorDato> {
    let t = t.trim();
    let n = t.chars().count();
    if n == 0 || n > max || t.chars().any(char::is_control) {
        return Err(error(campo, motivo));
    }
    Ok(t.to_owned())
}

/// La plataforma de una cuenta.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Plataforma {
    Meta,
    Tiktok,
}

impl Plataforma {
    pub const fn como_texto(self) -> &'static str {
        match self {
            Self::Meta => "meta",
            Self::Tiktok => "tiktok",
        }
    }

    pub fn desde_texto(t: &str) -> Result<Self, ErrorDato> {
        match t {
            "meta" => Ok(Self::Meta),
            "tiktok" => Ok(Self::Tiktok),
            _ => Err(error("plataforma", "meta o tiktok")),
        }
    }
}

/// Una cuenta que anuncia, lista para guardar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NuevaCuenta {
    pub plataforma: Plataforma,
    pub nombre: String,
    pub id_externo: String,
}

impl NuevaCuenta {
    /// Nombre de 1 a 200 caracteres; el id de la plataforma, de 1 a 60 letras, dígitos o `_` (como `act_123`).
    pub fn nueva(plataforma: &str, nombre: &str, id_externo: &str) -> Result<Self, ErrorDato> {
        let id = id_externo.trim();
        if id.is_empty() || id.len() > 60 || !id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
            return Err(error("id_externo", "de 1 a 60 letras, dígitos o _"));
        }
        Ok(Self {
            plataforma: Plataforma::desde_texto(plataforma)?,
            nombre: texto("nombre", nombre, 200, "el nombre tiene de 1 a 200 caracteres")?,
            id_externo: id.to_owned(),
        })
    }
}

/// El nombre válido de una cuenta al cambiarlo.
pub fn nombre_de_cuenta(nombre: &str) -> Result<String, ErrorDato> {
    texto("nombre", nombre, 200, "el nombre tiene de 1 a 200 caracteres")
}

/// Lo que B1 registra en la biblioteca de una marca.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NuevoRecurso {
    Ponente {
        nombre: String,
        texto: String,
        aprobado: bool,
    },
    /// Un Pixel de Meta: su id (solo dígitos) y su nombre.
    Pixel { id_meta: String, nombre: String },
    /// Un texto de marca con nombre fijo (privacidad, WhatsApp de consultas, dominio propio, redes) y `borrador` si todavía no
    /// está aprobado (`tiene_permiso = false`).
    Texto {
        nombre: String,
        texto: String,
        aprobado: bool,
    },
}

/// Los nombres fijos de los textos de marca (plan §4.3).
pub const TEXTOS_DE_MARCA: [&str; 9] = [
    "politica_de_privacidad",
    "whatsapp_consultas",
    "whatsapp_mensaje",
    "dominio_propio",
    "red_instagram",
    "red_facebook",
    "red_tiktok",
    "red_youtube",
    "embudo_por_defecto",
];

impl NuevoRecurso {
    /// Valida el nombre y la semblanza. Sin permiso expreso queda fuera del generador.
    pub fn ponente(nombre: &str, semblanza: &str, aprobado: bool) -> Result<Self, ErrorDato> {
        Ok(Self::Ponente {
            nombre: texto("nombre", nombre, 200, "el nombre tiene de 1 a 200 caracteres")?,
            texto: texto(
                "texto",
                semblanza,
                5000,
                "la presentación tiene de 1 a 5 000 caracteres",
            )?,
            aprobado,
        })
    }

    /// Un Pixel: el id de Meta de 1 a 30 dígitos y un nombre de 1 a 300 caracteres.
    pub fn pixel(id_meta: &str, nombre: &str) -> Result<Self, ErrorDato> {
        let id = id_meta.trim();
        if id.is_empty() || id.len() > 30 || !id.bytes().all(|b| b.is_ascii_digit()) {
            return Err(error("texto", "el id del Pixel son de 1 a 30 dígitos"));
        }
        Ok(Self::Pixel {
            id_meta: id.to_owned(),
            nombre: texto(
                "detalle",
                nombre,
                300,
                "el nombre del Pixel tiene de 1 a 300 caracteres",
            )?,
        })
    }

    /// Un texto de marca: el nombre es uno de [`TEXTOS_DE_MARCA`] y el texto, de 1 a 5 000 caracteres.
    pub fn texto(nombre: &str, valor: &str, aprobado: bool) -> Result<Self, ErrorDato> {
        if !TEXTOS_DE_MARCA.contains(&nombre) {
            return Err(error("nombre", "no es un texto de marca conocido"));
        }
        let t = valor.trim();
        let n = t.chars().count();
        if n == 0 || n > 5_000 {
            return Err(error("texto", "el texto tiene de 1 a 5 000 caracteres"));
        }
        Ok(Self::Texto {
            nombre: nombre.to_owned(),
            texto: t.to_owned(),
            aprobado,
        })
    }
}

/// Descarta los eventos que no forman parte del historial de la landing (024-R29).
pub fn evento_de_pixel(evento: &str) -> bool {
    matches!(evento, "Lead" | "PageView")
        || evento.strip_prefix("Etapa_").is_some_and(|nombre| {
            (1..=44).contains(&nombre.len()) && nombre.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
        })
}

/// Recupera las tres últimas horas corregibles, dentro de los siete días de estadísticas de Meta.
pub fn inicio_de_lectura(ahora: i64, ultima_hora: Option<i64>) -> i64 {
    let limite = ahora - 7 * 24 * 3600;
    ultima_hora.map_or(limite, |hora| (hora - 3 * 3600).max(limite))
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn la_cuenta_se_valida() {
        assert!(NuevaCuenta::nueva("meta", "Renaser", "act_123").is_ok());
        assert!(NuevaCuenta::nueva("google", "Renaser", "act_123").is_err());
        assert!(NuevaCuenta::nueva("meta", " ", "act_123").is_err());
        for malo in ["", "act 1", "act;--", &"1".repeat(61)] {
            assert!(NuevaCuenta::nueva("meta", "R", malo).is_err(), "{malo}");
        }
    }

    #[test]
    fn el_pixel_y_los_textos_se_validan() {
        assert!(NuevoRecurso::pixel("123456", "Pixel Renaser").is_ok());
        for malo in ["", "12a", "1'; DROP", &"1".repeat(31)] {
            assert!(NuevoRecurso::pixel(malo, "P").is_err(), "{malo}");
        }
        assert!(NuevoRecurso::texto("whatsapp_consultas", "+51987654321", true).is_ok());
        assert!(NuevoRecurso::texto("otro", "x", true).is_err());
        assert!(NuevoRecurso::texto("red_instagram", "  ", true).is_err());
    }
}

#[cfg(test)]
mod pruebas_de_pixel {
    use super::{evento_de_pixel, inicio_de_lectura};

    /// Los topes de la ventana se aplican también al reanudar el trabajo tras varios días.
    #[test]
    fn ventana_de_relectura() {
        // Aceptación: 024-A71
        let ahora = 200 * 3600;
        assert_eq!(inicio_de_lectura(ahora, None), 32 * 3600);
        assert_eq!(inicio_de_lectura(ahora, Some(199 * 3600)), 196 * 3600);
        assert_eq!(inicio_de_lectura(ahora, Some(34 * 3600)), 32 * 3600);
    }

    /// El filtro de estadísticas solo admite las claves de evento del historial.
    #[test]
    fn solo_eventos_de_medicion() {
        // Seguridad: evita importar campos arbitrarios del proveedor.
        for evento in ["PageView", "Lead", "Etapa_Taller_Entro"] {
            assert!(evento_de_pixel(evento));
        }
        for evento in [
            "Etapa_",
            "Etapa_@correo",
            "CompleteRegistration",
            "Etapa_á",
            &"Etapa_x".repeat(8),
        ] {
            assert!(!evento_de_pixel(evento));
        }
    }
}
