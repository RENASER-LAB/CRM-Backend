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

/// Qué documento es: DNI, carné de extranjería o pasaporte.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TipoDocumento {
    Dni,
    Ce,
    Pasaporte,
}

impl TipoDocumento {
    /// El texto que se guarda y viaja por la API.
    pub const fn como_texto(self) -> &'static str {
        match self {
            Self::Dni => "dni",
            Self::Ce => "ce",
            Self::Pasaporte => "pasaporte",
        }
    }

    /// Lee el tipo desde su texto exacto; otro es un dato inválido.
    pub fn desde_texto(texto: &str) -> Result<Self, ErrorDato> {
        match texto {
            "dni" => Ok(Self::Dni),
            "ce" => Ok(Self::Ce),
            "pasaporte" => Ok(Self::Pasaporte),
            _ => Err(ErrorDato::de("tipo_documento", "usa dni, ce o pasaporte")),
        }
    }
}

/// Número del documento: de 4 a 20 letras y dígitos, en mayúsculas.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NumeroDocumento(String);

impl NumeroDocumento {
    /// Quita los espacios del borde, pasa a mayúsculas y revisa el largo y que sean solo letras y dígitos ASCII.
    pub fn nuevo(texto: &str) -> Result<Self, ErrorDato> {
        let t = texto.trim().to_ascii_uppercase();
        if (4..=20).contains(&t.len()) && t.bytes().all(|b| b.is_ascii_alphanumeric()) {
            Ok(Self(t))
        } else {
            Err(ErrorDato::de(
                "numero_documento",
                "debe tener de 4 a 20 letras o dígitos",
            ))
        }
    }

    /// El número de documento en mayúsculas, tal como se guarda y se compara. Lo usan los adaptadores de salida y las vistas.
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
        Ok(Self {
            tipo: TipoDocumento::desde_texto(tipo)?,
            numero: NumeroDocumento::nuevo(numero)?,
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
    fn el_documento_pide_tipo_conocido_y_numero_de_4_a_20_letras_o_digitos() {
        let d = Documento::nuevo("dni", " 0123456a ").unwrap();
        assert_eq!(d.tipo, TipoDocumento::Dni);
        assert_eq!(d.numero.como_texto(), "0123456A");
        assert_eq!(
            Documento::nuevo("DNI", "12345678").unwrap_err().campo,
            "tipo_documento"
        );
        assert_eq!(
            Documento::nuevo("licencia", "12345678").unwrap_err().campo,
            "tipo_documento"
        );
        for malo in ["123", "", "1234 5678", "12-345678", "ñandú1234", &"1".repeat(21)] {
            assert_eq!(
                Documento::nuevo("ce", malo).unwrap_err().campo,
                "numero_documento",
                "{malo:?}"
            );
        }
    }

    #[test]
    fn cada_tipo_de_documento_vuelve_a_su_texto() {
        for t in [TipoDocumento::Dni, TipoDocumento::Ce, TipoDocumento::Pasaporte] {
            assert_eq!(TipoDocumento::desde_texto(t.como_texto()).unwrap(), t);
        }
    }
}
