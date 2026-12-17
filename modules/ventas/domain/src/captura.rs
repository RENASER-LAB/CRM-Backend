//! La captura de un pago (la foto del Yape o de la transferencia que sube una persona): su tipo se saca de los bytes, no de lo
//! que dice quien la manda, y tiene que coincidir con el `Content-Type` declarado. Solo imágenes PNG, JPEG y WEBP, hasta un
//! tope de tamaño. Es una regla pura: no guarda nada (lo hace archivos por su API).

use crate::error::ErrorVentas;

/// El tamaño máximo de una captura, en bytes (5 MiB). El adaptador HTTP lo usa también como tope del cuerpo de la ruta.
pub const MAX_BYTES_CAPTURA: usize = 5 * 1024 * 1024;

/// Los tipos de imagen que se aceptan como captura.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TipoCaptura {
    Png,
    Jpeg,
    Webp,
}

impl TipoCaptura {
    /// El tipo MIME con que se guarda y se devuelve.
    pub const fn como_mime(self) -> &'static str {
        match self {
            Self::Png => "image/png",
            Self::Jpeg => "image/jpeg",
            Self::Webp => "image/webp",
        }
    }

    /// Lee el tipo declarado (`Content-Type`), sin parámetros ni mayúsculas; otro valor no se acepta.
    fn declarado(texto: &str) -> Option<Self> {
        let limpio = texto
            .split(';')
            .next()
            .unwrap_or_default()
            .trim()
            .to_ascii_lowercase();
        [Self::Png, Self::Jpeg, Self::Webp]
            .into_iter()
            .find(|t| t.como_mime() == limpio)
    }

    /// El tipo real según los primeros bytes: PNG (`89 50 4E 47 0D 0A 1A 0A`), JPEG (`FF D8 FF`) o WEBP (`RIFF`…`WEBP`).
    fn de_bytes(bytes: &[u8]) -> Option<Self> {
        if bytes.starts_with(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]) {
            Some(Self::Png)
        } else if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
            Some(Self::Jpeg)
        } else if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
            Some(Self::Webp)
        } else {
            None
        }
    }
}

/// Una captura válida: bytes no vacíos, dentro del tope, de un tipo permitido que coincide con el declarado.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Captura {
    tipo: TipoCaptura,
    bytes: Vec<u8>,
}

impl Captura {
    /// Valida la captura con el `Content-Type` declarado y sus bytes. La usa el caso de uso de registrar un pago con captura
    /// antes de guardar nada.
    pub fn nueva(content_type: &str, bytes: Vec<u8>) -> Result<Self, ErrorVentas> {
        if bytes.is_empty() {
            return Err(ErrorVentas::dato("captura", "está vacía"));
        }
        if bytes.len() > MAX_BYTES_CAPTURA {
            return Err(ErrorVentas::dato("captura", "pasa de 5 MiB"));
        }
        let declarado = TipoCaptura::declarado(content_type).ok_or(ErrorVentas::dato(
            "captura",
            "debe ser una imagen PNG, JPEG o WEBP",
        ))?;
        match TipoCaptura::de_bytes(&bytes) {
            Some(real) if real == declarado => Ok(Self { tipo: real, bytes }),
            _ => Err(ErrorVentas::dato(
                "captura",
                "el archivo no es del tipo que dice ser",
            )),
        }
    }

    /// El tipo real de la imagen.
    pub const fn tipo(&self) -> TipoCaptura {
        self.tipo
    }

    /// Los bytes de la imagen.
    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }

    /// Entrega los bytes para guardarlos.
    pub fn into_bytes(self) -> Vec<u8> {
        self.bytes
    }
}
