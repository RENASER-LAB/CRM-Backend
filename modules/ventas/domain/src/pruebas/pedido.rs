//! El total del pedido y las reglas de sus ítems. Frontend: `precio` de `EventoPago` (un solo ítem sin descuento); lo demás sale
//! del diseño (`pedido_items`) y del plan §2 (`cantidad > 0`, `descuento <= precio_unitario * cantidad`).

use super::pen;
use crate::{ErrorVentas, ItemPedido, Moneda, Monto, Pedido};
use uuid::Uuid;

fn producto(n: u128) -> Uuid {
    Uuid::from_u128(n)
}

fn item(n: u128, cantidad: u32, precio: i64, descuento: i64) -> ItemPedido {
    ItemPedido::nuevo(producto(n), cantidad, pen(precio), pen(descuento)).unwrap()
}

#[test]
fn el_total_suma_precio_por_cantidad_menos_descuento() {
    // Aceptación: 020-V1
    let pedido = Pedido::nuevo(Moneda::Pen, vec![item(1, 2, 28_000, 5_000), item(2, 1, 9_000, 0)]).unwrap();
    assert_eq!(item(1, 2, 28_000, 5_000).subtotal(), pen(51_000));
    assert_eq!(pedido.total(), pen(60_000), "(280 × 2 − 50) + 90");
}

#[test]
fn un_solo_item_sin_descuento_es_el_precio_del_frontend() {
    // Aceptación: 020-V1
    let pedido = Pedido::nuevo(Moneda::Pen, vec![item(1, 1, 28_000, 0)]).unwrap();
    assert_eq!(pedido.total(), pen(28_000));
}

#[test]
fn el_descuento_puede_ser_todo_el_item_pero_no_mas() {
    // Aceptación: 020-V1
    assert_eq!(
        item(1, 2, 1_000, 2_000).subtotal(),
        pen(0),
        "borde: descuento igual al bruto"
    );
    let mas = ItemPedido::nuevo(producto(1), 2, pen(1_000), pen(2_001));
    assert_eq!(
        mas,
        Err(ErrorVentas::dato(
            "descuento",
            "no puede ser mayor que precio × cantidad"
        ))
    );
}

#[test]
fn cantidad_cero_no_se_construye() {
    // Aceptación: 020-V1
    let cero = ItemPedido::nuevo(producto(1), 0, pen(1_000), pen(0));
    assert_eq!(cero, Err(ErrorVentas::dato("cantidad", "debe ser mayor que 0")));
}

#[test]
fn un_item_no_mezcla_monedas() {
    // Aceptación: 020-V1
    let dolares = Monto::nuevo(0, Moneda::Usd).unwrap();
    let mezcla = ItemPedido::nuevo(producto(1), 1, pen(1_000), dolares);
    assert_eq!(
        mezcla,
        Err(ErrorVentas::MonedaDistinta {
            izquierda: "PEN",
            derecha: "USD"
        })
    );
}

#[test]
fn un_pedido_no_mezcla_monedas_ni_repite_productos_ni_va_vacio() {
    // Aceptación: 020-V1
    let en_dolares = Pedido::nuevo(Moneda::Usd, vec![item(1, 1, 1_000, 0)]);
    assert_eq!(
        en_dolares,
        Err(ErrorVentas::MonedaDistinta {
            izquierda: "USD",
            derecha: "PEN"
        })
    );
    let repetido = Pedido::nuevo(Moneda::Pen, vec![item(1, 1, 1_000, 0), item(1, 2, 1_000, 0)]);
    assert_eq!(
        repetido,
        Err(ErrorVentas::dato(
            "items",
            "un producto no puede repetirse en el pedido"
        ))
    );
    let vacio = Pedido::nuevo(Moneda::Pen, vec![]);
    assert_eq!(
        vacio,
        Err(ErrorVentas::dato("items", "el pedido necesita al menos un ítem"))
    );
}

#[test]
fn el_total_que_no_cabe_en_numeric_es_un_error() {
    // Aceptación: 020-V1
    let grande = pen(crate::MAX_CENTIMOS);
    let a = ItemPedido::nuevo(producto(1), 1, grande, pen(0)).unwrap();
    let b = ItemPedido::nuevo(producto(2), 1, pen(1), pen(0)).unwrap();
    assert_eq!(
        Pedido::nuevo(Moneda::Pen, vec![a, b]),
        Err(ErrorVentas::MontoFueraDeRango)
    );
}
