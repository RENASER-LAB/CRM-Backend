//! El pedido y sus ítems: el total sale de los ítems (precio × cantidad − descuento) y no se guarda. El pedido pasa por tres
//! estados: abierto → confirmado → anulado, y también abierto → anulado (decisión 7 y aclarado 10 de la spec 020).

use crate::error::ErrorVentas;
use crate::monto::{Moneda, Monto};
use uuid::Uuid;

/// Una línea del pedido: un producto, cuántos y a qué precio del día. Existe solo si la cantidad es mayor que 0, el descuento
/// no pasa de lo que cuesta la línea y todo va en la misma moneda (020-V1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ItemPedido {
    producto: Uuid,
    cantidad: u32,
    precio_unitario: Monto,
    descuento: Monto,
    subtotal: Monto,
}

impl ItemPedido {
    /// Valida la línea y calcula su subtotal con aritmética comprobada. La usa [`Pedido::nuevo`] y el caso de uso de crear pedido.
    pub fn nuevo(
        producto: Uuid,
        cantidad: u32,
        precio_unitario: Monto,
        descuento: Monto,
    ) -> Result<Self, ErrorVentas> {
        if cantidad == 0 {
            return Err(ErrorVentas::dato("cantidad", "debe ser mayor que 0"));
        }
        let bruto = precio_unitario.por_cantidad(cantidad)?;
        if descuento.moneda() != precio_unitario.moneda() {
            return Err(ErrorVentas::MonedaDistinta {
                izquierda: precio_unitario.moneda().como_texto(),
                derecha: descuento.moneda().como_texto(),
            });
        }
        let subtotal = bruto
            .restar(descuento)
            .map_err(|_| ErrorVentas::dato("descuento", "no puede ser mayor que precio × cantidad"))?;
        Ok(Self {
            producto,
            cantidad,
            precio_unitario,
            descuento,
            subtotal,
        })
    }

    /// El producto de la línea.
    pub const fn producto(&self) -> Uuid {
        self.producto
    }

    /// Cuántas unidades (siempre mayor que 0).
    pub const fn cantidad(&self) -> u32 {
        self.cantidad
    }

    /// El precio de una unidad el día del pedido.
    pub const fn precio_unitario(&self) -> Monto {
        self.precio_unitario
    }

    /// El descuento de la línea.
    pub const fn descuento(&self) -> Monto {
        self.descuento
    }

    /// Precio × cantidad − descuento.
    pub const fn subtotal(&self) -> Monto {
        self.subtotal
    }
}

/// En qué punto de su vida está un pedido.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EstadoPedido {
    Abierto,
    Confirmado,
    Anulado,
}

impl EstadoPedido {
    /// El texto que se guarda en la base.
    pub const fn como_texto(self) -> &'static str {
        match self {
            Self::Abierto => "abierto",
            Self::Confirmado => "confirmado",
            Self::Anulado => "anulado",
        }
    }

    /// Lee el texto de la base; otro valor es un dato inválido del campo `estado`.
    pub fn desde_texto(texto: &str) -> Result<Self, ErrorVentas> {
        [Self::Abierto, Self::Confirmado, Self::Anulado]
            .into_iter()
            .find(|e| e.como_texto() == texto)
            .ok_or_else(|| ErrorVentas::dato("estado", "debe ser abierto, confirmado o anulado"))
    }
}

/// Un pedido: una moneda, sus ítems y su estado. El total se calcula al armarlo y siempre es la suma de los subtotales.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pedido {
    moneda: Moneda,
    estado: EstadoPedido,
    items: Vec<ItemPedido>,
    total: Monto,
}

impl Pedido {
    /// Arma un pedido abierto. Pide al menos un ítem, todos en la moneda del pedido y sin repetir producto (la base lo exige
    /// con `UNIQUE (empresa_id, pedido_id, producto_id)`). La usa el caso de uso de crear pedido.
    pub fn nuevo(moneda: Moneda, items: Vec<ItemPedido>) -> Result<Self, ErrorVentas> {
        Self::desde_guardado(moneda, EstadoPedido::Abierto, items)
    }

    /// Arma un pedido con el estado que ya tenía en la base, con las mismas validaciones que [`Pedido::nuevo`]. La usan los
    /// repositorios al leerlo para aplicarle una transición.
    pub fn desde_guardado(
        moneda: Moneda,
        estado: EstadoPedido,
        items: Vec<ItemPedido>,
    ) -> Result<Self, ErrorVentas> {
        if items.is_empty() {
            return Err(ErrorVentas::dato("items", "el pedido necesita al menos un ítem"));
        }
        for (i, item) in items.iter().enumerate() {
            if items[..i].iter().any(|antes| antes.producto == item.producto) {
                return Err(ErrorVentas::dato(
                    "items",
                    "un producto no puede repetirse en el pedido",
                ));
            }
        }
        let total = items
            .iter()
            .try_fold(Monto::cero(moneda), |suma, item| suma.sumar(item.subtotal))?;
        Ok(Self {
            moneda,
            estado,
            items,
            total,
        })
    }

    /// La moneda del pedido.
    pub const fn moneda(&self) -> Moneda {
        self.moneda
    }

    /// El estado del pedido.
    pub const fn estado(&self) -> EstadoPedido {
        self.estado
    }

    /// Los ítems, en el orden en que se armó el pedido.
    pub fn items(&self) -> &[ItemPedido] {
        &self.items
    }

    /// Σ (precio × cantidad − descuento): lo que se debe cobrar. Alimenta a [`crate::Cobro::calcular`].
    pub const fn total(&self) -> Monto {
        self.total
    }

    /// Pasa de abierto a confirmado (el cliente llegó a la separación). Quien lo llama comprueba antes con
    /// [`crate::Cobro::alcanza_separacion`]. Desde otro estado falla.
    pub fn confirmar(&mut self) -> Result<(), ErrorVentas> {
        self.pasar_a(EstadoPedido::Abierto, EstadoPedido::Confirmado)
    }

    /// Pasa a anulado desde abierto (aún sin pagos) o desde confirmado (aclarado 10 de la spec 020). Un anulado no vuelve.
    pub fn anular(&mut self) -> Result<(), ErrorVentas> {
        let desde = if self.estado == EstadoPedido::Abierto {
            EstadoPedido::Abierto
        } else {
            EstadoPedido::Confirmado
        };
        self.pasar_a(desde, EstadoPedido::Anulado)
    }

    /// Cambia de `desde` a `hasta` solo si el pedido está en `desde`; las demás transiciones fallan.
    fn pasar_a(&mut self, desde: EstadoPedido, hasta: EstadoPedido) -> Result<(), ErrorVentas> {
        if self.estado != desde {
            return Err(ErrorVentas::TransicionInvalida {
                de: self.estado.como_texto(),
                a: hasta.como_texto(),
            });
        }
        self.estado = hasta;
        Ok(())
    }
}
