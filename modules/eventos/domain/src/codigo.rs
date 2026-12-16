//! El código de entrada (`TAL-0001`): el que va en el QR y se escribe a mano en la puerta. Porta `normalizarCodigo` del
//! frontend (`pagos/reglas.ts`), pero como tipo que no existe mal formado. Lo usan [`crate::Inscripcion`] y, para buscar en
//! la puerta, los casos de uso de eventos.

use crate::error::ErrorEventos;
use std::fmt;

/// Cuántas letras admite el prefijo como máximo (tope propio; el frontend no lo limita).
pub const MAX_LETRAS_PREFIJO: usize = 10;
/// Cuántos dígitos se muestran como mínimo (`0001`).
const DIGITOS_MINIMOS: usize = 4;

/// El prefijo de un código: de 1 a 10 letras A–Z en mayúscula (`TAL`).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct PrefijoCodigo(String);

impl PrefijoCodigo {
    /// Limpia (quita espacios y pasa a mayúscula) y exige solo letras A–Z, de 1 a 10.
    pub fn nuevo(texto: &str) -> Result<Self, ErrorEventos> {
        let limpio = texto.trim().to_ascii_uppercase();
        let largo = limpio.chars().count();
        if largo == 0 || largo > MAX_LETRAS_PREFIJO || !limpio.chars().all(|c| c.is_ascii_uppercase()) {
            return Err(ErrorEventos::dato(
                "prefijo",
                "debe tener de 1 a 10 letras de la A a la Z",
            ));
        }
        Ok(Self(limpio))
    }

    /// El prefijo como texto (`TAL`).
    pub fn como_texto(&self) -> &str {
        &self.0
    }
}

/// Un código de entrada: prefijo y número desde 1, que se muestra con 4 dígitos como mínimo (`TAL-0001`).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct CodigoEntrada {
    prefijo: PrefijoCodigo,
    numero: u32,
}

impl CodigoEntrada {
    /// Arma el código de un número ya asignado (el siguiente de su prefijo); el 0 no existe.
    pub fn nuevo(prefijo: PrefijoCodigo, numero: u32) -> Result<Self, ErrorEventos> {
        if numero == 0 {
            return Err(ErrorEventos::dato("codigo", "el número empieza en 1"));
        }
        Ok(Self { prefijo, numero })
    }

    /// Lee lo que se escribe o se escanea: «tal 1», «TAL-0001» y « tal-0001 » son el mismo código. Lo mal formado
    /// (sin letras, sin número, con otros signos) es un error, no un código raro.
    pub fn leer(texto: &str) -> Result<Self, ErrorEventos> {
        let limpio = texto.trim();
        let fin_letras = limpio
            .find(|c: char| !c.is_ascii_alphabetic())
            .unwrap_or(limpio.len());
        let (letras, resto) = limpio.split_at(fin_letras);
        let digitos = resto.trim_start_matches(|c: char| c.is_whitespace() || c == '-');
        if digitos.is_empty() || !digitos.chars().all(|c| c.is_ascii_digit()) {
            return Err(ErrorEventos::dato(
                "codigo",
                "debe ser letras y un número, como TAL-0001",
            ));
        }
        let numero = digitos
            .parse::<u32>()
            .map_err(|_| ErrorEventos::dato("codigo", "el número es demasiado grande"))?;
        Self::nuevo(PrefijoCodigo::nuevo(letras)?, numero)
    }

    /// El prefijo del código.
    pub fn prefijo(&self) -> &PrefijoCodigo {
        &self.prefijo
    }

    /// El número, sin ceros a la izquierda.
    pub const fn numero(&self) -> u32 {
        self.numero
    }
}

impl fmt::Display for CodigoEntrada {
    /// Lo que va en el QR y en la base: `PREFIJO-` y el número con 4 dígitos como mínimo.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{}-{:0ancho$}",
            self.prefijo.como_texto(),
            self.numero,
            ancho = DIGITOS_MINIMOS
        )
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn el_codigo_escrito_a_mano_se_normaliza() {
        // Aceptación: 020-E1
        // Mismos casos de «entradas con QR» y «búsqueda por código» de scripts/probar-pagos.mjs del frontend.
        for texto in ["tal 1", "TAL-0001", " tal-0001 ", "TAL1", "tal - 1", "Tal  0001"] {
            assert_eq!(
                CodigoEntrada::leer(texto).unwrap().to_string(),
                "TAL-0001",
                "{texto}"
            );
        }
        assert_eq!(CodigoEntrada::leer("ret 12").unwrap().to_string(), "RET-0012");
        assert_eq!(CodigoEntrada::leer("MAS-12345").unwrap().to_string(), "MAS-12345");
        assert_eq!(
            CodigoEntrada::leer("tal-00001").unwrap().to_string(),
            "TAL-0001",
            "ceros de más se quitan"
        );
        let c = CodigoEntrada::leer("tal 7").unwrap();
        assert_eq!((c.prefijo().como_texto(), c.numero()), ("TAL", 7));
    }

    #[test]
    fn el_codigo_mal_formado_no_se_construye() {
        // Aceptación: 020-E1
        // El frontend devuelve «XYZ-0009» para «XYZ-9»; lo que no tiene forma de código lo rechaza este tipo.
        for texto in [
            "",
            "   ",
            "1234",
            "TAL",
            "TAL-",
            "TAL-0",
            "TAL-0000",
            "TAL-1A",
            "TAL--1x",
            "T4L-1",
            "TÁL-1",
            "TAL-1-2",
            "TAL-99999999999",
            "ABCDEFGHIJK-1",
            "-1",
        ] {
            assert!(CodigoEntrada::leer(texto).is_err(), "{texto:?} no debe leerse");
        }
        assert_eq!(CodigoEntrada::leer("XYZ-9").unwrap().to_string(), "XYZ-0009");
    }

    #[test]
    fn el_prefijo_exige_letras_de_la_a_a_la_z() {
        // Aceptación: 020-E1
        assert_eq!(PrefijoCodigo::nuevo(" tal ").unwrap().como_texto(), "TAL");
        for texto in ["", "T1", "TÁL", "TA L", "ABCDEFGHIJK"] {
            assert!(PrefijoCodigo::nuevo(texto).is_err(), "{texto:?}");
        }
        assert!(CodigoEntrada::nuevo(PrefijoCodigo::nuevo("TAL").unwrap(), 0).is_err());
    }
}
