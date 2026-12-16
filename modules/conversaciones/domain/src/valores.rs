//! Los textos del módulo de chats que se validan al construirse: nunca existe uno inválido. Todos rechazan los caracteres
//! de control (el NUL ni siquiera cabe en un `text` de PostgreSQL) y cuentan caracteres, no bytes.

use crate::error::ErrorDato;

/// ¿El texto trae un carácter de control que no sea salto de línea ni tabulación? El NUL (`\0`) es uno de ellos.
fn tiene_control(texto: &str) -> bool {
    texto.chars().any(|c| c.is_control() && c != '\n' && c != '\t')
}

/// Revisa un texto libre: sin espacios de más al borde, entre `min` y `max` caracteres y sin caracteres de control.
fn texto_libre(campo: &'static str, texto: &str, min: usize, max: usize) -> Result<String, ErrorDato> {
    let limpio = texto.trim();
    let largo = limpio.chars().count();
    if !(min..=max).contains(&largo) || tiene_control(limpio) {
        return Err(ErrorDato::nuevo(
            campo,
            format!("debe tener entre {min} y {max} caracteres y no llevar caracteres de control"),
        ));
    }
    Ok(limpio.to_owned())
}

/// Declara un texto validado con su campo, su largo y su `nuevo` / `como_texto`.
macro_rules! texto_validado {
    ($(#[$meta:meta])* $nombre:ident, $campo:literal, $min:expr, $max:expr) => {
        $(#[$meta])*
        #[derive(Debug, Clone, PartialEq, Eq)]
        pub struct $nombre(String);

        impl $nombre {
            /// El largo mínimo y el máximo, en caracteres.
            pub const MIN: usize = $min;
            pub const MAX: usize = $max;

            /// Valida el texto con [`texto_libre`]: limpia los bordes y revisa el largo y los caracteres.
            pub fn nuevo(texto: &str) -> Result<Self, ErrorDato> {
                texto_libre($campo, texto, Self::MIN, Self::MAX).map(Self)
            }

            /// El texto ya validado.
            pub fn como_texto(&self) -> &str {
                &self.0
            }
        }
    };
}

texto_validado!(
    /// El texto de un mensaje de chat. 4096 caracteres es el tope de un mensaje de texto de WhatsApp.
    TextoMensaje,
    "contenido",
    1,
    4096
);
texto_validado!(
    /// Un apunte del equipo sobre una persona.
    Nota,
    "texto",
    1,
    2000
);
texto_validado!(
    /// La nota con que una persona pasa un chat a otra: obligatoria.
    NotaDePase,
    "nota",
    1,
    500
);
texto_validado!(
    /// El motivo por el que el bot pide el pase a una persona.
    MotivoDePase,
    "motivo",
    1,
    500
);
texto_validado!(
    /// Lo que entendió la IA del chat, para quien lo atienda sin leer todo el hilo.
    ResumenDePase,
    "resumen",
    1,
    2000
);
texto_validado!(
    /// Por qué la IA calificó así a la persona.
    RazonDeCalificacion,
    "razon",
    1,
    1000
);

texto_validado!(
    /// El nombre con que el equipo reconoce un número de WhatsApp.
    NombreDeLinea,
    "nombre",
    1,
    120
);
texto_validado!(
    /// El nombre con que el equipo reconoce un canal de una red social.
    NombreDeCanal,
    "nombre",
    1,
    120
);
texto_validado!(
    /// Un valor con que se llena una plantilla (`{{1}}`, `{{2}}`…).
    VariableDePlantilla,
    "variables",
    1,
    1024
);
texto_validado!(
    /// Para qué sirve un número: eventos, cursos, contratación…
    UsoDeLinea,
    "usos",
    1,
    120
);
texto_validado!(
    /// El título de una respuesta rápida.
    TituloDeRespuesta,
    "titulo",
    1,
    80
);
texto_validado!(
    /// El texto de una respuesta rápida.
    TextoDeRespuesta,
    "texto",
    1,
    4096
);
texto_validado!(
    /// El nombre de una plantilla de WhatsApp.
    NombreDePlantilla,
    "nombre",
    1,
    120
);
texto_validado!(
    /// El cuerpo de una plantilla de WhatsApp (1024 caracteres es el tope de Meta).
    CuerpoDePlantilla,
    "cuerpo",
    1,
    1024
);

/// El idioma de una plantilla: de 2 a 12 letras, con `_` o `-` (`es`, `es_PE`, `en-US`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IdiomaDePlantilla(String);

impl IdiomaDePlantilla {
    /// Valida la forma del código de idioma.
    pub fn nuevo(texto: &str) -> Result<Self, ErrorDato> {
        let t = texto.trim();
        let valido = (2..=12).contains(&t.len())
            && t.bytes()
                .all(|b| b.is_ascii_alphabetic() || b == b'_' || b == b'-')
            && t.bytes().next().is_some_and(|b| b.is_ascii_alphabetic());
        if valido {
            Ok(Self(t.to_owned()))
        } else {
            Err(ErrorDato::nuevo(
                "idioma",
                "escribe el código del idioma, por ejemplo es o es_PE",
            ))
        }
    }

    /// El código ya validado.
    pub fn como_texto(&self) -> &str {
        &self.0
    }
}

/// El `client_id` del cliente de Keycloak de la cuenta de servicio de un número: de 1 a 100 caracteres ASCII visibles.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClienteDeBot(String);

impl ClienteDeBot {
    pub const MAX: usize = 100;

    /// Valida que sea de 1 a 100 caracteres visibles, sin espacios: así no entra nada raro a un índice ni a una traza.
    pub fn nuevo(texto: &str) -> Result<Self, ErrorDato> {
        if texto.is_empty() || texto.len() > Self::MAX || !texto.bytes().all(|b| b.is_ascii_graphic()) {
            return Err(ErrorDato::nuevo(
                "client_id",
                "debe tener de 1 a 100 caracteres visibles, sin espacios ni acentos",
            ));
        }
        Ok(Self(texto.to_owned()))
    }

    /// El `client_id` ya validado.
    pub fn como_texto(&self) -> &str {
        &self.0
    }
}

/// El id que da WhatsApp a un mensaje: identifica un mensaje de la empresa y evita duplicados (de 1 a 200 caracteres
/// visibles, sin espacios).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IdExterno(String);

impl IdExterno {
    pub const MAX: usize = 200;

    /// Valida que sea de 1 a 200 caracteres ASCII visibles, tal como llegó (sin recortar): así no entra nada raro a un
    /// índice ni a una traza, y dos ids que difieren en un espacio no se confunden.
    pub fn nuevo(texto: &str) -> Result<Self, ErrorDato> {
        let limpio = texto;
        if limpio.is_empty() || limpio.len() > Self::MAX || !limpio.bytes().all(|b| b.is_ascii_graphic()) {
            return Err(ErrorDato::nuevo(
                "id_externo",
                "debe tener de 1 a 200 caracteres visibles, sin espacios ni acentos",
            ));
        }
        Ok(Self(limpio.to_owned()))
    }

    /// El id ya validado.
    pub fn como_texto(&self) -> &str {
        &self.0
    }
}

/// El número de una línea de WhatsApp en E.164 (`+51987654321`): el `+` y de 8 a 15 dígitos, sin ceros a la izquierda. Es
/// lo que el bot manda para decir en qué número escribió la persona.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TelefonoDeLinea(String);

impl TelefonoDeLinea {
    /// Valida la forma E.164 con las mismas reglas que la base (`telefono_e164`).
    pub fn nuevo(texto: &str) -> Result<Self, ErrorDato> {
        let t = texto.trim();
        let digitos = t.strip_prefix('+').unwrap_or("");
        let valido = (8..=15).contains(&digitos.len())
            && digitos.bytes().all(|b| b.is_ascii_digit())
            && !digitos.starts_with('0');
        if !valido {
            return Err(ErrorDato::nuevo(
                "linea",
                "escribe el número de la línea en formato internacional, por ejemplo +51987654321",
            ));
        }
        Ok(Self(t.to_owned()))
    }

    /// El número ya validado.
    pub fn como_texto(&self) -> &str {
        &self.0
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn un_texto_se_limpia_y_respeta_su_largo() {
        assert_eq!(
            TextoMensaje::nuevo("  hola\ncomo estás  ").unwrap().como_texto(),
            "hola\ncomo estás"
        );
        assert!(TextoMensaje::nuevo("").is_err());
        assert!(TextoMensaje::nuevo("   \n ").is_err());
        assert!(TextoMensaje::nuevo(&"a".repeat(TextoMensaje::MAX)).is_ok());
        assert!(TextoMensaje::nuevo(&"a".repeat(TextoMensaje::MAX + 1)).is_err());
        // Cuenta caracteres, no bytes.
        assert!(TextoMensaje::nuevo(&"ñ".repeat(TextoMensaje::MAX)).is_ok());
    }

    #[test]
    fn los_caracteres_de_control_se_rechazan_en_todos_los_textos() {
        for malo in ["hola\0mundo", "a\u{7}b", "a\u{1b}[31mb", "a\u{85}b", "a\r\nb"] {
            assert!(TextoMensaje::nuevo(malo).is_err(), "{malo:?}");
            assert!(Nota::nuevo(malo).is_err(), "{malo:?}");
            assert!(NotaDePase::nuevo(malo).is_err(), "{malo:?}");
        }
        // El salto de línea y la tabulación sí son parte de un mensaje.
        assert!(TextoMensaje::nuevo("línea 1\n\tlínea 2").is_ok());
    }

    #[test]
    fn los_textos_con_sql_o_comodines_son_solo_texto() {
        for raro in [
            "'; DROP TABLE conversaciones.mensajes; --",
            "100% seguro_",
            "\"comillas\" y 'simples'",
        ] {
            assert_eq!(TextoMensaje::nuevo(raro).unwrap().como_texto(), raro);
        }
    }

    #[test]
    fn cada_texto_tiene_su_tope() {
        assert!(Nota::nuevo(&"a".repeat(2001)).is_err());
        assert!(NotaDePase::nuevo(&"a".repeat(501)).is_err());
        assert!(NotaDePase::nuevo("  ").is_err());
        assert!(MotivoDePase::nuevo(&"a".repeat(501)).is_err());
        assert!(ResumenDePase::nuevo(&"a".repeat(2001)).is_err());
        assert!(RazonDeCalificacion::nuevo(&"a".repeat(1001)).is_err());
        assert_eq!(NotaDePase::nuevo("").unwrap_err().campo, "nota");
    }

    #[test]
    fn el_id_externo_es_ascii_visible_y_corto() {
        assert_eq!(
            IdExterno::nuevo("wamid.HBgM123").unwrap().como_texto(),
            "wamid.HBgM123"
        );
        for malo in [
            "",
            "  ",
            " wamid.1",
            "con espacio",
            "ñandú",
            "salto\n",
            &"a".repeat(201),
        ] {
            assert!(IdExterno::nuevo(malo).is_err(), "{malo:?}");
        }
    }

    #[test]
    fn el_telefono_de_la_linea_es_e164() {
        assert_eq!(
            TelefonoDeLinea::nuevo("+51987654321").unwrap().como_texto(),
            "+51987654321"
        );
        for malo in [
            "51987654321",
            "+0123456789",
            "+5198765",
            "+5198765432112345",
            "+51 987 654 321",
            "+51abc",
            "",
        ] {
            assert!(TelefonoDeLinea::nuevo(malo).is_err(), "{malo:?}");
        }
    }
}
