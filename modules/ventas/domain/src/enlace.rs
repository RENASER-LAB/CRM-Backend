//! El enlace de pago que se registra a mano: un monto por cobrar y la dirección a la que se manda a la persona. Mientras no haya
//! pasarela, el enlace se crea fuera y aquí solo se anota (spec 020, aclarado 1).

use crate::error::ErrorVentas;
use crate::monto::Monto;

/// La dirección más larga que se acepta, en caracteres: la de [`kernel::MAX_ENLACE`].
pub const MAX_URL: usize = kernel::MAX_ENLACE;

/// Un enlace de pago por un monto mayor que 0. Su dirección es `http://` o `https://`, sin espacios ni caracteres de control.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EnlacePago {
    monto: Monto,
    url: String,
}

impl EnlacePago {
    /// Valida el enlace. El monto no puede ser cero ni pasar del `total` del pedido (el mismo `total` de [`crate::Pedido::total`]).
    /// La usa el caso de uso de registrar enlace.
    pub fn nuevo(monto: Monto, total: Monto, url: &str) -> Result<Self, ErrorVentas> {
        if monto.es_cero() {
            return Err(ErrorVentas::dato("monto", "debe ser mayor que 0"));
        }
        if monto.comparar(total)?.is_gt() {
            return Err(ErrorVentas::dato("monto", "no puede pasar del total del pedido"));
        }
        let url = url.trim();
        if !kernel::es_enlace_web(url) {
            return Err(ErrorVentas::dato(
                "url",
                "debe ser una dirección http o https sin espacios, de hasta 2000 caracteres",
            ));
        }
        Ok(Self {
            monto,
            url: url.to_owned(),
        })
    }

    /// Lo que cobra el enlace.
    pub const fn monto(&self) -> Monto {
        self.monto
    }

    /// La dirección del enlace.
    pub fn url(&self) -> &str {
        &self.url
    }
}
