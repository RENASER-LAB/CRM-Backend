//! Lo que se busca en la lista de contactos: el texto tal cual (para el nombre) y sus dígitos (para el teléfono). Es solo
//! de lectura: no nombra ninguna entidad del dominio.

use contactos_domain::ErrorDato;

/// Cuántos dígitos hacen falta para buscar por teléfono: con menos, casi todos los teléfonos coinciden y la búsqueda
/// no sirve.
pub const MIN_DIGITOS: usize = 3;

/// La búsqueda ya normalizada. El adaptador de salida la manda como parámetros, nunca dentro del SQL.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BusquedaContactos {
    /// Se busca dentro del nombre, sin distinguir mayúsculas.
    pub texto: Option<String>,
    /// Se busca dentro de los teléfonos; solo si el texto trae [`MIN_DIGITOS`] o más dígitos.
    pub digitos: Option<String>,
}

impl BusquedaContactos {
    /// Lo más largo que puede ser el texto buscado.
    pub const MAX: usize = 100;

    /// Limpia el texto (espacios al borde y repetidos), lo rechaza si pasa [`Self::MAX`] o trae caracteres de control, y saca
    /// sus dígitos. Un texto vacío es «sin búsqueda». `%` y `_` valen como texto: no hay `LIKE`.
    pub fn desde(q: Option<&str>) -> Result<Self, ErrorDato> {
        let Some(q) = q else { return Ok(Self::default()) };
        let limpio = q.split_whitespace().collect::<Vec<_>>().join(" ");
        if limpio.is_empty() {
            return Ok(Self::default());
        }
        if limpio.chars().count() > Self::MAX || limpio.chars().any(char::is_control) {
            return Err(ErrorDato {
                campo: "q",
                motivo: "debe tener hasta 100 caracteres, sin caracteres de control".into(),
            });
        }
        let digitos: String = limpio.chars().filter(char::is_ascii_digit).collect();
        Ok(Self {
            digitos: (digitos.len() >= MIN_DIGITOS).then_some(digitos),
            texto: Some(limpio),
        })
    }
}

/// Las letras con tilde y sus pares sin ella, en el mismo orden: el adaptador las pasa a `translate()` de PostgreSQL y
/// [`plegar`] hace lo mismo en Rust, así el nombre y el texto buscado se comparan igual.
pub const CON_TILDE: &str = "áéíóúüàèìòùäëïöâêîôûñç";
pub const SIN_TILDE: &str = "aeiouuaeiouaeioaeiounc";

/// Cuántos dígitos finales del teléfono hacen falta para buscar por él en [`BusquedaPorPersona`].
pub const MIN_DIGITOS_FINALES: usize = 4;

/// En minúsculas y sin tildes ([`CON_TILDE`] → [`SIN_TILDE`]).
pub fn plegar(texto: &str) -> String {
    texto
        .to_lowercase()
        .chars()
        .map(|c| {
            CON_TILDE
                .chars()
                .position(|t| t == c)
                .and_then(|i| SIN_TILDE.chars().nth(i))
                .unwrap_or(c)
        })
        .collect()
}

/// Lo que se busca para encontrar a una persona (la puerta del check-in): el nombre plegado, el documento y los dígitos
/// finales del teléfono. Parte de [`BusquedaContactos::desde`], que limpia y rechaza lo que no sirve.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BusquedaPorPersona {
    /// Se busca dentro del nombre plegado ([`plegar`]).
    pub nombre: String,
    /// El número exacto del documento: de 4 a 20 letras o dígitos, en mayúsculas.
    pub documento: Option<String>,
    /// Si el texto son solo dígitos (con espacios, `+` o `-`) y hay [`MIN_DIGITOS_FINALES`] o más: el final de un teléfono.
    pub digitos: Option<String>,
}

impl BusquedaPorPersona {
    /// `None` si el texto limpio tiene menos de 2 caracteres (casi todo coincidiría). Un texto largo o con controles es el
    /// mismo error de [`BusquedaContactos::desde`].
    pub fn desde(texto: &str) -> Result<Option<Self>, ErrorDato> {
        let Some(limpio) = BusquedaContactos::desde(Some(texto))?.texto else {
            return Ok(None);
        };
        if limpio.chars().count() < 2 {
            return Ok(None);
        }
        let junto: String = limpio
            .chars()
            .filter(|c| !c.is_whitespace())
            .collect::<String>()
            .to_ascii_uppercase();
        let documento = (junto.chars().all(|c| c.is_ascii_alphanumeric()) && (4..=20).contains(&junto.len()))
            .then_some(junto);
        let solo_numero = limpio
            .chars()
            .all(|c| c.is_ascii_digit() || matches!(c, ' ' | '+' | '-'));
        let digitos: String = limpio.chars().filter(char::is_ascii_digit).collect();
        Ok(Some(Self {
            nombre: plegar(&limpio),
            documento,
            digitos: (solo_numero && digitos.len() >= MIN_DIGITOS_FINALES).then_some(digitos),
        }))
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn plegar_quita_mayusculas_y_tildes() {
        assert_eq!(CON_TILDE.chars().count(), SIN_TILDE.chars().count());
        assert_eq!(plegar("Rosa María PÉREZ Ñuñez"), "rosa maria perez nunez");
    }

    #[test]
    fn la_busqueda_por_persona_separa_nombre_documento_y_telefono() {
        // Aceptación: 015-A28
        assert_eq!(BusquedaPorPersona::desde("  ").unwrap(), None);
        assert_eq!(BusquedaPorPersona::desde("a").unwrap(), None);
        let b = BusquedaPorPersona::desde("José").unwrap().unwrap();
        assert_eq!(
            (b.nombre.as_str(), b.documento.as_deref(), b.digitos),
            ("jose", None, None)
        );
        let b = BusquedaPorPersona::desde("4567 1234").unwrap().unwrap();
        assert_eq!(
            (b.documento.as_deref(), b.digitos.as_deref()),
            (Some("45671234"), Some("45671234"))
        );
        let b = BusquedaPorPersona::desde("98 7").unwrap().unwrap();
        assert_eq!(b.digitos, None, "con menos de 4 dígitos no se busca por teléfono");
        let b = BusquedaPorPersona::desde("ab12cd").unwrap().unwrap();
        assert_eq!((b.documento.as_deref(), b.digitos), (Some("AB12CD"), None));
        assert!(BusquedaPorPersona::desde("a\u{0}b").is_err());
    }

    #[test]
    fn sin_texto_o_con_solo_espacios_no_hay_busqueda() {
        assert_eq!(
            BusquedaContactos::desde(None).unwrap(),
            BusquedaContactos::default()
        );
        assert_eq!(
            BusquedaContactos::desde(Some("  \t ")).unwrap(),
            BusquedaContactos::default()
        );
    }

    #[test]
    fn el_texto_se_limpia_y_los_digitos_solo_cuentan_desde_tres() {
        let b = BusquedaContactos::desde(Some("  Rosa   Quispe ")).unwrap();
        assert_eq!(b.texto.as_deref(), Some("Rosa Quispe"));
        assert_eq!(b.digitos, None);
        let b = BusquedaContactos::desde(Some("+51 987-654")).unwrap();
        assert_eq!(b.digitos.as_deref(), Some("51987654"));
        let b = BusquedaContactos::desde(Some("a1b2")).unwrap();
        assert_eq!(b.digitos, None);
        assert_eq!(b.texto.as_deref(), Some("a1b2"));
    }

    #[test]
    fn los_comodines_y_el_sql_valen_como_texto() {
        for q in [
            "%",
            "_",
            "'; DROP TABLE contactos.contactos; --",
            "a\\b",
            "\" OR 1=1",
        ] {
            let b = BusquedaContactos::desde(Some(q)).unwrap();
            assert_eq!(b.texto.as_deref(), Some(q));
        }
    }

    #[test]
    fn un_texto_largo_o_con_controles_se_rechaza_con_su_campo() {
        for malo in [&"a".repeat(101), "a\u{0}b", "a\u{7}"] {
            assert_eq!(BusquedaContactos::desde(Some(malo)).unwrap_err().campo, "q");
        }
        assert!(BusquedaContactos::desde(Some(&"a".repeat(100))).is_ok());
    }
}
