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

#[cfg(test)]
mod pruebas {
    use super::*;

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
