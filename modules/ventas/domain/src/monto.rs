//! Dinero sin decimales flotantes: céntimos en un `i64` con su moneda. Cada operación es comprobada: una moneda distinta, un
//! resultado negativo o que no cabe en `numeric(12,2)` es un error, nunca un valor equivocado en silencio.

use crate::error::ErrorVentas;
use std::cmp::Ordering;

/// El mayor monto que cabe en `numeric(12,2)`: 9 999 999 999,99 en céntimos.
pub const MAX_CENTIMOS: i64 = 999_999_999_999;

/// Moneda de un producto, un pedido o un pago: solo soles o dólares (CHECK de la migración, plan §2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Moneda {
    Pen,
    Usd,
}

impl Moneda {
    /// El código que se guarda en la base (`char(3)`).
    pub const fn como_texto(self) -> &'static str {
        match self {
            Self::Pen => "PEN",
            Self::Usd => "USD",
        }
    }

    /// Lee el código exacto; cualquier otro (incluida otra moneda) es un dato inválido del campo `moneda`.
    pub fn desde_texto(texto: &str) -> Result<Self, ErrorVentas> {
        match texto {
            "PEN" => Ok(Self::Pen),
            "USD" => Ok(Self::Usd),
            _ => Err(ErrorVentas::dato("moneda", "debe ser PEN o USD")),
        }
    }
}

/// Una cantidad de dinero, entre 0 y [`MAX_CENTIMOS`], en céntimos y con moneda. Es inmutable: cada operación devuelve otro.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Monto {
    centimos: i64,
    moneda: Moneda,
}

impl Monto {
    /// Arma un monto desde céntimos; negativo o más que [`MAX_CENTIMOS`] no se puede construir. Lo usan todos los demás tipos.
    pub fn nuevo(centimos: i64, moneda: Moneda) -> Result<Self, ErrorVentas> {
        if (0..=MAX_CENTIMOS).contains(&centimos) {
            Ok(Self { centimos, moneda })
        } else {
            Err(ErrorVentas::MontoFueraDeRango)
        }
    }

    /// El monto cero de una moneda: el pagado de quien no ha pagado, el saldo de quien ya terminó.
    pub const fn cero(moneda: Moneda) -> Self {
        Self { centimos: 0, moneda }
    }

    /// Los céntimos, para guardar en la base (`numeric(12,2)` = céntimos / 100).
    pub const fn centimos(self) -> i64 {
        self.centimos
    }

    /// La moneda del monto.
    pub const fn moneda(self) -> Moneda {
        self.moneda
    }

    /// ¿Es cero?
    pub const fn es_cero(self) -> bool {
        self.centimos == 0
    }

    /// Falla si las monedas difieren; la usan las operaciones entre dos montos.
    pub(crate) fn misma_moneda(self, otro: Self) -> Result<(), ErrorVentas> {
        if self.moneda == otro.moneda {
            return Ok(());
        }
        Err(ErrorVentas::MonedaDistinta {
            izquierda: self.moneda.como_texto(),
            derecha: otro.moneda.como_texto(),
        })
    }

    /// Suma dos montos de la misma moneda; si no caben en `numeric(12,2)` es un error. La usan el total y lo pagado.
    pub fn sumar(self, otro: Self) -> Result<Self, ErrorVentas> {
        self.misma_moneda(otro)?;
        let suma = self
            .centimos
            .checked_add(otro.centimos)
            .ok_or(ErrorVentas::MontoFueraDeRango)?;
        Self::nuevo(suma, self.moneda)
    }

    /// Resta `otro`; si el resultado sería negativo es un error. Para el saldo usa [`Monto::restar_hasta_cero`].
    pub fn restar(self, otro: Self) -> Result<Self, ErrorVentas> {
        self.misma_moneda(otro)?;
        let resta = self
            .centimos
            .checked_sub(otro.centimos)
            .ok_or(ErrorVentas::MontoFueraDeRango)?;
        Self::nuevo(resta, self.moneda)
    }

    /// Resta `otro` y, si sobra más de lo que había, deja cero: el saldo nunca es negativo (020-V2).
    pub fn restar_hasta_cero(self, otro: Self) -> Result<Self, ErrorVentas> {
        self.misma_moneda(otro)?;
        Ok(Self {
            centimos: self.centimos.saturating_sub(otro.centimos).max(0),
            moneda: self.moneda,
        })
    }

    /// Multiplica por una cantidad (precio unitario × cantidad); si no cabe es un error.
    pub fn por_cantidad(self, cantidad: u32) -> Result<Self, ErrorVentas> {
        let producto = self
            .centimos
            .checked_mul(i64::from(cantidad))
            .ok_or(ErrorVentas::MontoFueraDeRango)?;
        Self::nuevo(producto, self.moneda)
    }

    /// El porcentaje de este monto, redondeado hacia arriba al céntimo: la separación mínima. `pagado >= minimo` equivale a
    /// `pagado × 100 >= total × porcentaje`, así que no hay redondeos que regalen cobro.
    pub fn porcentaje_hacia_arriba(self, porcentaje: u8) -> Result<Self, ErrorVentas> {
        let por_cien = self
            .centimos
            .checked_mul(i64::from(porcentaje))
            .ok_or(ErrorVentas::MontoFueraDeRango)?;
        let arriba = por_cien / 100 + i64::from(por_cien % 100 != 0);
        Self::nuevo(arriba, self.moneda)
    }

    /// Compara dos montos de la misma moneda. Los montos no implementan `Ord` para que no se comparen monedas distintas.
    pub fn comparar(self, otro: Self) -> Result<Ordering, ErrorVentas> {
        self.misma_moneda(otro)?;
        Ok(self.centimos.cmp(&otro.centimos))
    }

    /// Lee un monto escrito como «280», «280.5» o «280.50»: sin signo, sin separador de miles y con hasta dos decimales.
    pub fn desde_texto(texto: &str, moneda: Moneda) -> Result<Self, ErrorVentas> {
        let formato = || ErrorVentas::dato("monto", "debe ser un número con hasta 2 decimales, como 280.50");
        let (entero, decimal) = texto.split_once('.').unwrap_or((texto, ""));
        let digitos = |t: &str| t.bytes().all(|b| b.is_ascii_digit());
        if entero.is_empty() || !digitos(entero) || !digitos(decimal) || decimal.len() > 2 {
            return Err(formato());
        }
        if texto.contains('.') && decimal.is_empty() {
            return Err(formato());
        }
        let enteros: i64 = entero.parse().map_err(|_| ErrorVentas::MontoFueraDeRango)?;
        let decimales: i64 = format!("{decimal:0<2}").parse().map_err(|_| formato())?;
        let centimos = enteros.checked_mul(100).and_then(|c| c.checked_add(decimales));
        Self::nuevo(centimos.ok_or(ErrorVentas::MontoFueraDeRango)?, moneda)
    }

    /// El monto como texto con dos decimales («280.00»), para la API y la base; sin símbolo de moneda.
    pub fn como_texto(self) -> String {
        format!("{}.{:02}", self.centimos / 100, self.centimos % 100)
    }
}
