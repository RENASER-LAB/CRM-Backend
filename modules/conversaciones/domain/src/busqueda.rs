//! La búsqueda de la bandeja (como `buscarContacto` del frontend): con solo dígitos mira solo el teléfono, para que «214» no
//! encuentre a alguien por casualidad; con otra cosa, mira el nombre sin distinguir mayúsculas ni tildes. El texto nunca
//! llega al SQL como comodín: la consulta compara con `strpos`.

use crate::error::ErrorDato;

/// Cuántos caracteres admite lo que se busca.
pub const MAXIMO_BUSQUEDA: usize = 100;

/// Letras con tilde y su equivalente sin ella. Es la misma lista para el texto que se busca (aquí) y para el nombre guardado
/// (la consulta la pasa a `translate`), así las dos partes se normalizan igual.
pub const CON_TILDE: &str = "áàäâéèëêíìïîóòöôúùüû";
pub const SIN_TILDE: &str = "aaaaeeeeiiiioooouuuu";

/// Lo que se busca, ya interpretado.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Busqueda {
    /// Solo dígitos: se busca dentro del teléfono.
    Digitos(String),
    /// Texto: se busca dentro del nombre, ya sin mayúsculas ni tildes.
    Nombre(String),
}

/// Pasa a minúsculas y quita las tildes de la lista [`CON_TILDE`] (la `ñ` es otra letra y se queda).
pub fn normalizar(texto: &str) -> String {
    texto
        .to_lowercase()
        .chars()
        .map(|c| match CON_TILDE.chars().position(|t| t == c) {
            Some(i) => SIN_TILDE.chars().nth(i).unwrap_or(c),
            None => c,
        })
        .collect()
}

impl Busqueda {
    /// Interpreta lo que escribió la persona. `None` si no escribió nada (sin filtro). Con solo dígitos (se admiten `+` y
    /// espacios) busca por teléfono; si no, por nombre. Un texto de más de [`MAXIMO_BUSQUEDA`] caracteres o con
    /// caracteres de control es un dato inválido.
    pub fn interpretar(texto: &str) -> Result<Option<Self>, ErrorDato> {
        let limpio = texto.trim();
        if limpio.is_empty() {
            return Ok(None);
        }
        if limpio.chars().count() > MAXIMO_BUSQUEDA || limpio.chars().any(char::is_control) {
            return Err(ErrorDato::nuevo(
                "q",
                format!("la búsqueda admite hasta {MAXIMO_BUSQUEDA} caracteres y sin caracteres de control"),
            ));
        }
        let digitos: String = limpio.chars().filter(char::is_ascii_digit).collect();
        let sin_separadores = limpio.chars().filter(|c| !c.is_whitespace() && *c != '+').count();
        if !digitos.is_empty() && digitos.len() == sin_separadores {
            return Ok(Some(Self::Digitos(digitos)));
        }
        Ok(Some(Self::Nombre(normalizar(limpio))))
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn sin_texto_no_hay_filtro() {
        assert_eq!(Busqueda::interpretar(""), Ok(None));
        assert_eq!(Busqueda::interpretar("   "), Ok(None));
    }

    #[test]
    fn solo_digitos_busca_en_el_telefono() {
        assert_eq!(
            Busqueda::interpretar("654"),
            Ok(Some(Busqueda::Digitos("654".into())))
        );
        assert_eq!(
            Busqueda::interpretar(" +51 987 654 "),
            Ok(Some(Busqueda::Digitos("51987654".into())))
        );
    }

    #[test]
    fn con_letras_busca_en_el_nombre_sin_mayusculas_ni_tildes() {
        assert_eq!(
            Busqueda::interpretar("ROSÁ"),
            Ok(Some(Busqueda::Nombre("rosa".into())))
        );
        assert_eq!(
            Busqueda::interpretar("Ñandú"),
            Ok(Some(Busqueda::Nombre("ñandu".into())))
        );
        // Dígitos mezclados con letras: es un nombre, no un teléfono.
        assert_eq!(
            Busqueda::interpretar("rosa 2"),
            Ok(Some(Busqueda::Nombre("rosa 2".into())))
        );
    }

    #[test]
    fn los_comodines_y_el_sql_son_texto() {
        for raro in ["%", "_", "'; DROP TABLE x; --", "\\"] {
            assert_eq!(
                Busqueda::interpretar(raro),
                Ok(Some(Busqueda::Nombre(raro.to_lowercase()))),
                "{raro}"
            );
        }
    }

    #[test]
    fn lo_demasiado_largo_o_con_control_se_rechaza() {
        assert!(Busqueda::interpretar(&"a".repeat(MAXIMO_BUSQUEDA)).is_ok());
        assert_eq!(
            Busqueda::interpretar(&"a".repeat(MAXIMO_BUSQUEDA + 1))
                .unwrap_err()
                .campo,
            "q"
        );
        assert!(Busqueda::interpretar("a\0b").is_err());
        assert!(Busqueda::interpretar("a\nb").is_err());
    }

    #[test]
    fn las_dos_listas_de_tildes_miden_lo_mismo() {
        assert_eq!(CON_TILDE.chars().count(), SIN_TILDE.chars().count());
    }
}
