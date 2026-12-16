//! Valores de un contacto que se validan al construirse: ninguno puede existir inválido (arquitectura §7).

/// Un dato que no cumple su regla: qué campo y por qué.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{campo}: {motivo}")]
pub struct ErrorDato {
    pub campo: &'static str,
    pub motivo: String,
}

impl ErrorDato {
    /// Arma el error de un campo con su motivo.
    pub(crate) fn de(campo: &'static str, motivo: &str) -> Self {
        Self {
            campo,
            motivo: motivo.into(),
        }
    }
}

/// Lo más largo que se mira de un texto antes de normalizarlo: un valor enorme se rechaza sin recorrerlo entero.
const TOPE_DE_ENTRADA: usize = 400;

/// Teléfono en E.164: `+`, un primer dígito del 1 al 9 y de 8 a 15 dígitos en total. Es la clave con la que se reconoce
/// al contacto en la empresa.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Telefono(String);

impl Telefono {
    const MENSAJE: &'static str = "escribe el teléfono con su código de país, como +51987654321";

    /// Quita espacios, guiones, puntos y paréntesis y revisa que lo que queda sea `+` y de 8 a 15 dígitos, sin empezar en 0.
    /// No asume ningún país: sin `+` no hay forma de saber cuál es.
    pub fn nuevo(texto: &str) -> Result<Self, ErrorDato> {
        if texto.len() > TOPE_DE_ENTRADA {
            return Err(ErrorDato::de("telefono", Self::MENSAJE));
        }
        let limpio: String = texto
            .chars()
            .filter(|c| !(c.is_whitespace() || matches!(c, '-' | '.' | '(' | ')')))
            .collect();
        let digitos = limpio.strip_prefix('+').unwrap_or("");
        let valido = (8..=15).contains(&digitos.len())
            && digitos.bytes().all(|b| b.is_ascii_digit())
            && !digitos.starts_with('0');
        if valido {
            Ok(Self(limpio))
        } else {
            Err(ErrorDato::de("telefono", Self::MENSAJE))
        }
    }

    /// El teléfono E.164 ya limpio, tal como se guarda y se compara. Lo usan los adaptadores de salida y las vistas.
    pub fn como_texto(&self) -> &str {
        &self.0
    }
}

/// Correo del contacto, en minúsculas y sin espacios.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Correo(String);

impl Correo {
    pub const MAX: usize = 254;

    /// Normaliza (minúsculas, sin espacios al borde) y revisa la forma `nombre@dominio.algo`.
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
            Err(ErrorDato::de(
                "correo",
                "escribe un correo como nombre@empresa.com",
            ))
        }
    }

    /// El correo en minúsculas, tal como se guarda y se compara. Lo usan los adaptadores de salida y las vistas.
    pub fn como_texto(&self) -> &str {
        &self.0
    }
}

/// El id con que WhatsApp reconoce a la persona: de 1 a 100 caracteres, sin espacios ni caracteres de control.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IdWhatsapp(String);

impl IdWhatsapp {
    pub const MAX: usize = 100;

    /// Quita los espacios del borde y revisa el largo y los caracteres.
    pub fn nuevo(texto: &str) -> Result<Self, ErrorDato> {
        let t = texto.trim();
        let largo = t.chars().count();
        if (1..=Self::MAX).contains(&largo) && !t.chars().any(|c| c.is_whitespace() || c.is_control()) {
            Ok(Self(t.to_owned()))
        } else {
            Err(ErrorDato::de(
                "whatsapp_id",
                "debe tener de 1 a 100 caracteres, sin espacios",
            ))
        }
    }

    /// El id de WhatsApp sin espacios, tal como se guarda y se compara. Lo usan los adaptadores de salida y las vistas.
    pub fn como_texto(&self) -> &str {
        &self.0
    }
}

/// Nombre del contacto: de 2 a 120 caracteres, sin espacios de más ni caracteres de control.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NombreContacto(String);

impl NombreContacto {
    /// Valida y limpia el nombre: quita espacios al borde y junta los repetidos.
    pub fn nuevo(texto: &str) -> Result<Self, ErrorDato> {
        if texto.len() > TOPE_DE_ENTRADA {
            return Err(ErrorDato::de("nombre", "debe tener entre 2 y 120 caracteres"));
        }
        let limpio = texto.split_whitespace().collect::<Vec<_>>().join(" ");
        let largo = limpio.chars().count();
        if !(2..=120).contains(&largo) || limpio.chars().any(char::is_control) {
            return Err(ErrorDato::de("nombre", "debe tener entre 2 y 120 caracteres"));
        }
        Ok(Self(limpio))
    }

    /// El nombre ya limpio, tal como se guarda. Lo usan los adaptadores de salida y las vistas.
    pub fn como_texto(&self) -> &str {
        &self.0
    }
}

/// Qué documento es: DNI, carné de extranjería, RUC o pasaporte. Cada uno tiene su regla de número (decisión del dueño,
/// 2026-12-16): ver [`TipoDocumento::regla`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TipoDocumento {
    Dni,
    Ce,
    Ruc,
    Pasaporte,
}

impl TipoDocumento {
    /// El texto que se guarda y viaja por la API.
    pub const fn como_texto(self) -> &'static str {
        match self {
            Self::Dni => "dni",
            Self::Ce => "ce",
            Self::Ruc => "ruc",
            Self::Pasaporte => "pasaporte",
        }
    }

    /// Lee el tipo desde su texto exacto; otro es un dato inválido.
    pub fn desde_texto(texto: &str) -> Result<Self, ErrorDato> {
        match texto {
            "dni" => Ok(Self::Dni),
            "ce" => Ok(Self::Ce),
            "ruc" => Ok(Self::Ruc),
            "pasaporte" => Ok(Self::Pasaporte),
            _ => Err(ErrorDato::de("tipo_documento", "usa dni, ce, ruc o pasaporte")),
        }
    }

    /// La regla del número de este tipo: cuántos caracteres (mínimo y máximo) y si son solo dígitos o también letras. Es la
    /// misma que exige el CHECK `contactos_documento_por_tipo` de la base: DNI, 8 dígitos; carné de extranjería, de 9 a 12
    /// letras o dígitos; RUC, 11 dígitos; pasaporte, de 6 a 12 letras o dígitos.
    pub const fn regla(self) -> (usize, usize, bool) {
        match self {
            Self::Dni => (8, 8, true),
            Self::Ce => (9, 12, false),
            Self::Ruc => (11, 11, true),
            Self::Pasaporte => (6, 12, false),
        }
    }

    /// Lo que se le dice a quien escribió mal el número de este tipo.
    const fn mensaje(self) -> &'static str {
        match self {
            Self::Dni => "un DNI tiene 8 dígitos",
            Self::Ce => "un carné de extranjería tiene de 9 a 12 letras o dígitos",
            Self::Ruc => "un RUC tiene 11 dígitos",
            Self::Pasaporte => "un pasaporte tiene de 6 a 12 letras o dígitos",
        }
    }
}

/// Número del documento, ya validado contra la regla de su tipo y en mayúsculas.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NumeroDocumento(String);

impl NumeroDocumento {
    /// Quita los espacios del borde, pasa a mayúsculas y revisa la regla del `tipo` ([`TipoDocumento::regla`]): largo y
    /// solo letras y dígitos ASCII (solo dígitos para DNI y RUC). Un número no se valida sin su tipo.
    pub fn nuevo(tipo: TipoDocumento, texto: &str) -> Result<Self, ErrorDato> {
        let t = texto.trim().to_ascii_uppercase();
        let (minimo, maximo, solo_digitos) = tipo.regla();
        let alfabeto = |b: u8| {
            if solo_digitos {
                b.is_ascii_digit()
            } else {
                b.is_ascii_alphanumeric()
            }
        };
        if (minimo..=maximo).contains(&t.len()) && t.bytes().all(alfabeto) {
            Ok(Self(t))
        } else {
            Err(ErrorDato::de("numero_documento", tipo.mensaje()))
        }
    }

    /// El número en mayúsculas, tal como se guarda y se compara. Lo usan los adaptadores de salida y las vistas.
    pub fn como_texto(&self) -> &str {
        &self.0
    }
}

/// El documento de un contacto: su tipo y su número, siempre juntos.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Documento {
    pub tipo: TipoDocumento,
    pub numero: NumeroDocumento,
}

impl Documento {
    /// Valida el tipo y el número juntos y devuelve el primer error.
    pub fn nuevo(tipo: &str, numero: &str) -> Result<Self, ErrorDato> {
        let tipo = TipoDocumento::desde_texto(tipo)?;
        Ok(Self {
            tipo,
            numero: NumeroDocumento::nuevo(tipo, numero)?,
        })
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn el_telefono_e164_se_acepta_y_se_limpia() {
        for (entrada, esperado) in [
            ("+51987654321", "+51987654321"),
            (" +51 987 654 321 ", "+51987654321"),
            ("+51-987-654-321", "+51987654321"),
            ("+51 (987) 654.321", "+51987654321"),
            ("+12025550123", "+12025550123"),
            ("+12345678", "+12345678"),
            ("+123456789012345", "+123456789012345"),
        ] {
            assert_eq!(
                Telefono::nuevo(entrada).unwrap().como_texto(),
                esperado,
                "{entrada}"
            );
        }
    }

    #[test]
    fn el_telefono_que_no_es_e164_se_rechaza_con_su_campo() {
        for malo in [
            "",
            "987654321",
            "51987654321",
            "+",
            "+0987654321",
            "+5198765",
            "+1234567890123456",
            "+51abc654321",
            "+51 987 654 32x",
            "++51987654321",
            "+51987654321+",
            "+٥١٩٨٧٦٥٤٣٢١",
            "'; DROP TABLE contactos.contactos; --",
            &format!("+{}", "9".repeat(5000)),
        ] {
            let e = Telefono::nuevo(malo).unwrap_err();
            assert_eq!(e.campo, "telefono", "{malo:?}");
        }
    }

    #[test]
    fn el_correo_se_normaliza_y_la_mala_forma_se_rechaza() {
        assert_eq!(
            Correo::nuevo("  Rosa.Quispe@Renaser.PE ").unwrap().como_texto(),
            "rosa.quispe@renaser.pe"
        );
        for malo in [
            "rosa",
            "@renaser.pe",
            "rosa@",
            "rosa@renaser",
            "ro sa@renaser.pe",
            "a@b@c.pe",
            "rosa@.pe",
            "rosa@renaser.pe\u{0}",
        ] {
            assert_eq!(Correo::nuevo(malo).unwrap_err().campo, "correo", "{malo:?}");
        }
        assert!(Correo::nuevo(&format!("{}@renaser.pe", "a".repeat(250))).is_err());
    }

    #[test]
    fn el_id_de_whatsapp_no_admite_espacios_ni_controles_ni_mas_de_100() {
        assert_eq!(
            IdWhatsapp::nuevo(" 51987654321 ").unwrap().como_texto(),
            "51987654321"
        );
        for malo in ["", "   ", "51 987", "a\tb", "a\u{0}b", &"x".repeat(101)] {
            assert_eq!(
                IdWhatsapp::nuevo(malo).unwrap_err().campo,
                "whatsapp_id",
                "{malo:?}"
            );
        }
        assert!(IdWhatsapp::nuevo(&"x".repeat(100)).is_ok());
    }

    #[test]
    fn el_nombre_se_limpia_y_respeta_su_largo() {
        assert_eq!(
            NombreContacto::nuevo(" Rosa   Quispe ").unwrap().como_texto(),
            "Rosa Quispe"
        );
        for malo in ["R", "", "   ", "Ro\u{7}sa", &"x".repeat(121), &"x".repeat(5000)] {
            assert_eq!(
                NombreContacto::nuevo(malo).unwrap_err().campo,
                "nombre",
                "{malo:?}"
            );
        }
        assert!(NombreContacto::nuevo("Ñandú Ríos").is_ok());
    }

    #[test]
    fn cada_tipo_de_documento_acepta_su_regla_y_pasa_el_numero_a_mayusculas() {
        // 015-A21: DNI 8 dígitos, CE de 9 a 12, RUC 11 dígitos, pasaporte de 6 a 12.
        for (tipo, numero, esperado) in [
            ("dni", " 01234567 ", "01234567"),
            ("ruc", "20123456789", "20123456789"),
            ("ce", "a12345678", "A12345678"),
            ("ce", "123456789", "123456789"),
            ("ce", "abcdefgh1234", "ABCDEFGH1234"),
            ("pasaporte", "ab1234", "AB1234"),
            ("pasaporte", "ab1234567890", "AB1234567890"),
        ] {
            let d = Documento::nuevo(tipo, numero).unwrap();
            assert_eq!(
                (d.tipo.como_texto(), d.numero.como_texto()),
                (tipo, esperado),
                "{tipo} {numero}"
            );
        }
    }

    #[test]
    fn un_numero_que_no_cumple_la_regla_de_su_tipo_se_rechaza() {
        for (tipo, malo) in [
            ("dni", "1234567"),
            ("dni", "123456789"),
            ("dni", "1234567A"),
            ("dni", "1234 5678"),
            ("dni", "１２３４５６７８"),
            ("dni", ""),
            ("ruc", "2012345678"),
            ("ruc", "201234567890"),
            ("ruc", "2012345678A"),
            ("ce", "12345678"),
            ("ce", "1234567890123"),
            ("ce", "A1234-5678"),
            ("ce", "ñandú12345"),
            ("pasaporte", "AB123"),
            ("pasaporte", "AB12345678901"),
            ("pasaporte", "AB 1234"),
            ("pasaporte", &"1".repeat(5000)),
        ] {
            assert_eq!(
                Documento::nuevo(tipo, malo).unwrap_err().campo,
                "numero_documento",
                "{tipo} {malo:?}"
            );
        }
    }

    #[test]
    fn un_tipo_de_documento_desconocido_se_rechaza_con_su_campo() {
        for malo in ["DNI", "licencia", "", "dni ", "RUC", "carnet"] {
            assert_eq!(
                Documento::nuevo(malo, "12345678").unwrap_err().campo,
                "tipo_documento",
                "{malo:?}"
            );
        }
    }

    #[test]
    fn cada_tipo_de_documento_vuelve_a_su_texto() {
        for t in [
            TipoDocumento::Dni,
            TipoDocumento::Ce,
            TipoDocumento::Ruc,
            TipoDocumento::Pasaporte,
        ] {
            assert_eq!(TipoDocumento::desde_texto(t.como_texto()).unwrap(), t);
        }
    }
}
