//! El código de entrada (`TAL-0001`): el que va en el QR y se escribe a mano en la puerta. Porta `normalizarCodigo` del
//! frontend (`pagos/reglas.ts`), pero como tipo que no existe mal formado. Lo usan [`crate::Inscripcion`] y, para buscar en
//! la puerta, los casos de uso de eventos.

use crate::error::ErrorEventos;
use std::fmt;

/// Cuántas letras admite el prefijo como máximo (tope propio; el frontend no lo limita).
pub const MAX_LETRAS_PREFIJO: usize = 10;
/// Cuántas letras toma el prefijo del nombre del evento (aclarado 12 de la spec 020).
const LETRAS_DEL_NOMBRE: usize = 3;
/// El prefijo de un evento cuyo nombre no tiene ninguna letra (por ejemplo «2027»).
pub const PREFIJO_SIN_LETRAS: &str = "EVE";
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

    /// El prefijo automático de un evento: sus 3 primeras letras en mayúscula y sin tildes («Taller de liderazgo» → `TAL`).
    /// Salta lo que no sea letra; con menos de 3 usa las que haya y sin ninguna usa [`PREFIJO_SIN_LETRAS`]. Cumple la
    /// misma regla que [`PrefijoCodigo::nuevo`].
    pub fn del_nombre(nombre: &str) -> Self {
        let letras: String = nombre
            .chars()
            .filter_map(sin_tilde)
            .take(LETRAS_DEL_NOMBRE)
            .collect();
        if letras.is_empty() {
            return Self(PREFIJO_SIN_LETRAS.to_owned());
        }
        Self(letras)
    }

    /// El prefijo como texto (`TAL`).
    pub fn como_texto(&self) -> &str {
        &self.0
    }
}

/// La letra A–Z en mayúscula de un carácter: las vocales con tilde, la ü y la ñ se traducen a mano (sin crates); cualquier
/// otro carácter que no sea una letra ASCII da `None` y se salta.
fn sin_tilde(c: char) -> Option<char> {
    let base = match c {
        'á' | 'Á' | 'à' | 'À' | 'ä' | 'Ä' => 'A',
        'é' | 'É' | 'è' | 'È' | 'ë' | 'Ë' => 'E',
        'í' | 'Í' | 'ì' | 'Ì' | 'ï' | 'Ï' => 'I',
        'ó' | 'Ó' | 'ò' | 'Ò' | 'ö' | 'Ö' => 'O',
        'ú' | 'Ú' | 'ù' | 'Ù' | 'ü' | 'Ü' => 'U',
        'ñ' | 'Ñ' => 'N',
        otro => otro.to_ascii_uppercase(),
    };
    base.is_ascii_uppercase().then_some(base)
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

    #[test]
    fn el_prefijo_sale_de_las_tres_primeras_letras_del_nombre() {
        // Aceptación: 020-E1
        // Aclarado 12 del dueño: «Taller de liderazgo» → TAL, sin tildes, la ñ queda N.
        let caso = |nombre: &str| PrefijoCodigo::del_nombre(nombre).como_texto().to_owned();
        assert_eq!(caso("Taller de liderazgo"), "TAL");
        assert_eq!(caso("Retiro"), "RET");
        assert_eq!(caso("Máster en Finanzas"), "MAS");
        assert_eq!(caso("Éxito"), "EXI");
        assert_eq!(caso("Ñandú"), "NAN");
        assert_eq!(caso("Pingüino"), "PIN");
        assert_eq!(caso("ÁÉÍÓÚ"), "AEI");
        assert_eq!(caso("  ¡Gran retiro!"), "GRA");
        assert_eq!(caso("3 de Oro"), "DEO", "salta lo que no es letra");
        assert_eq!(caso("a-b-c-d"), "ABC");
    }

    #[test]
    fn con_menos_de_tres_letras_usa_las_que_hay_y_sin_letras_usa_eve() {
        // Aceptación: 020-E1
        let caso = |nombre: &str| PrefijoCodigo::del_nombre(nombre).como_texto().to_owned();
        assert_eq!(caso("Ya"), "YA");
        assert_eq!(caso("X"), "X");
        assert_eq!(caso("2027"), PREFIJO_SIN_LETRAS);
        assert_eq!(caso(""), "EVE");
        assert_eq!(caso("¡¿ 12 ?!"), "EVE");
        assert_eq!(
            caso("漢字"),
            "EVE",
            "una letra que no es del alfabeto latino no cuenta"
        );
        // El prefijo automático siempre cumple la regla de PrefijoCodigo::nuevo.
        assert_eq!(
            PrefijoCodigo::nuevo(&caso("Taller")),
            Ok(PrefijoCodigo::del_nombre("Taller"))
        );
    }
}
