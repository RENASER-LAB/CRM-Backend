//! El código público de una campaña: 8 caracteres del alfabeto de `CodigoPublico` de hoy (`0-9a-hjkmnp-tv-z`, sin `i`, `l`, `o`
//! ni `u`, que se confunden). Lo arma [`CodigoPublico::desde_azar`] con 40 bits que trae quien llama (ARCH-05).

use crate::error::{ErrorCampanas, dato};

/// Los 32 caracteres permitidos, en orden: cada uno vale 5 bits.
pub const ALFABETO: &[u8; 32] = b"0123456789abcdefghjkmnpqrstvwxyz";
const LARGO: usize = 8;

/// Un código público válido. Solo se arma por [`CodigoPublico::desde_azar`] o [`CodigoPublico::leer`].
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct CodigoPublico(String);

impl CodigoPublico {
    /// Convierte 5 bytes de azar (40 bits) en 8 caracteres de 5 bits cada uno, del más alto al más bajo.
    pub fn desde_azar(azar: [u8; 5]) -> Self {
        let mut n = azar.iter().fold(0u64, |a, b| (a << 8) | u64::from(*b));
        let mut c = [0u8; LARGO];
        for i in (0..LARGO).rev() {
            c[i] = ALFABETO[(n & 31) as usize];
            n >>= 5;
        }
        Self(c.iter().map(|b| char::from(*b)).collect())
    }

    /// Lee un código que llega de afuera (la ruta pública): exactamente 8 caracteres del alfabeto. Un `%` o `_` no pasa.
    pub fn leer(texto: &str) -> Result<Self, ErrorCampanas> {
        if texto.len() == LARGO && texto.bytes().all(|b| ALFABETO.contains(&b)) {
            Ok(Self(texto.to_owned()))
        } else {
            Err(dato("codigo", "el código tiene 8 caracteres de 0-9a-hjkmnp-tv-z"))
        }
    }

    /// El texto del código.
    pub fn como_texto(&self) -> &str {
        &self.0
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn el_azar_da_ocho_caracteres_del_alfabeto_y_se_vuelve_a_leer() {
        for azar in [[0u8; 5], [255; 5], [1, 2, 3, 4, 5]] {
            let c = CodigoPublico::desde_azar(azar);
            assert_eq!(c.como_texto().len(), 8);
            assert_eq!(CodigoPublico::leer(c.como_texto()).unwrap(), c);
        }
        assert_eq!(CodigoPublico::desde_azar([0; 5]).como_texto(), "00000000");
        assert_eq!(CodigoPublico::desde_azar([255; 5]).como_texto(), "zzzzzzzz");
    }

    #[test]
    fn un_codigo_hostil_no_se_lee() {
        for malo in [
            "",
            "abc",
            "abcdefgi",
            "abcdefgo",
            "ABCDEFGH",
            "abcd%fgh",
            "abcd_fgh",
            "abcdefghj",
            "abcdefg\u{0}",
        ] {
            assert!(CodigoPublico::leer(malo).is_err(), "{malo:?}");
        }
    }
}
