//! Armar con el dominio lo que se va a guardar, sin tocar la base: el producto de un evento y el pedido de una inscripción. Lo
//! comparten los comandos (que guardan por puertos) y las funciones de infraestructura de `ventas-outbound` que crean dentro de
//! la transacción de otro módulo (eventos), para que las reglas existan una sola vez.

use super::error::ErrorServicioVentas;
use crate::ports::outbound::ProductoCargado;
use ventas_api::{ItemNuevo, NuevoProductoDeEvento};
use ventas_domain::{ErrorVentas, EstadoProducto, ItemPedido, Moneda, Monto, Pedido, Producto, TipoProducto};

/// Arma el producto de un evento, que nace a la venta (borrador → a la venta con el dominio). Valida nombre, moneda y precio.
pub fn armar_producto_de_evento(n: &NuevoProductoDeEvento) -> Result<Producto, ErrorVentas> {
    let precio = Monto::nuevo(n.precio_centimos, Moneda::desde_texto(&n.moneda)?)?;
    let mut producto = Producto::nuevo(&n.nombre, TipoProducto::Evento, precio, n.marca, n.responsable)?;
    producto.pasar_a(EstadoProducto::ALaVenta)?;
    Ok(producto)
}

/// Arma el pedido con el dominio: cada producto tiene que estar entre los `productos` cargados (si no, no existe en la empresa)
/// y a la venta; un ítem sin precio cobra el de lista. La usan [`super::pedidos`] y `ventas-outbound`.
pub fn armar_pedido(
    moneda: &str,
    items: &[ItemNuevo],
    productos: &[ProductoCargado],
) -> Result<Pedido, ErrorServicioVentas> {
    let moneda = Moneda::desde_texto(moneda)?;
    let mut lineas = Vec::with_capacity(items.len());
    for pedido in items {
        let cargado = productos
            .iter()
            .find(|p| p.id == pedido.producto)
            .ok_or(ErrorServicioVentas::NoExiste("el producto"))?;
        if cargado.producto.estado() != EstadoProducto::ALaVenta {
            return Err(ErrorVentas::dato("producto", "no está a la venta").into());
        }
        let precio = match pedido.precio_unitario_centimos {
            Some(centimos) => Monto::nuevo(centimos, moneda)?,
            None => cargado.producto.precio(),
        };
        let descuento = Monto::nuevo(pedido.descuento_centimos, moneda)?;
        lineas.push(ItemPedido::nuevo(
            pedido.producto.valor(),
            pedido.cantidad,
            precio,
            descuento,
        )?);
    }
    Ok(Pedido::nuevo(moneda, lineas)?)
}
