//! Crear el producto de un evento y el pedido de una inscripción DENTRO de la transacción de otro módulo (eventos), para que
//! «crear evento» e «inscribir» sean todo o nada: si lo que sigue falla, al deshacer la transacción no queda ni producto, ni
//! pedido, ni su auditoría. Son funciones de infraestructura: reciben la conexión de una transacción ya abierta y fijada a la
//! empresa, no la abren ni la cierran, y aplican las reglas del dominio con [`armar_producto_de_evento`] y [`armar_pedido`].
//! Eventos define su propio puerto y `apps/api` lo une con estas funciones (eventos-outbound no depende de este crate). El
//! autor de la auditoría lo pone quien llama: la persona que pidió el cambio, o el sistema solo si de verdad no hay nadie detrás.

use crate::actualizar::anular_pedido_del_item;
use crate::escritura::{actualizar_producto, cargar_productos, insertar_producto};
use crate::pedidos::insertar_pedido;
use kernel::{Autor, EmpresaId};
use sqlx::PgConnection;
use ventas_api::{
    EdicionDeProducto, ErrorVentasApi, ItemPedidoId, NuevoProductoDeEvento, PedidoCreado, PedidoNuevo,
    ProductoId,
};
use ventas_application::ports::outbound::PedidoPorGuardar;
use ventas_application::{ErrorServicioVentas, armar_pedido, armar_producto_de_evento};

/// Crea un producto de tipo evento, ya a la venta, con su auditoría a nombre de `autor`, en la transacción de `conexion`. La marca y el responsable
/// tienen que ser de la empresa; nombre, moneda y precio se validan con el dominio. No confirma: quien abrió la transacción
/// decide.
pub async fn crear_producto_de_evento_en(
    conexion: &mut PgConnection,
    autor: &Autor,
    empresa: EmpresaId,
    nuevo: &NuevoProductoDeEvento,
) -> Result<ProductoId, ErrorVentasApi> {
    let producto = armar_producto_de_evento(nuevo).map_err(ErrorServicioVentas::from)?;
    let id = insertar_producto(conexion, autor, empresa, &producto)
        .await
        .map_err(ErrorServicioVentas::from)?;
    Ok(id)
}

/// Crea el pedido de una inscripción con sus ítems y su auditoría a nombre de `autor`, en la transacción de `conexion`. Los productos tienen que ser
/// de la empresa y estar a la venta (se leen con esa misma conexión, así que ve también el que acaba de crearse); el contacto y
/// la oportunidad (que debe ser de ese contacto), también. No confirma.
pub async fn crear_pedido_en(
    conexion: &mut PgConnection,
    autor: &Autor,
    empresa: EmpresaId,
    nuevo: &PedidoNuevo,
) -> Result<PedidoCreado, ErrorVentasApi> {
    let ids: Vec<ProductoId> = nuevo.items.iter().map(|i| i.producto).collect();
    let productos = cargar_productos(conexion, empresa, &ids).await?;
    let pedido = armar_pedido(&nuevo.moneda, &nuevo.items, &productos)?;
    let guardado = insertar_pedido(
        conexion,
        autor,
        empresa,
        PedidoPorGuardar {
            pedido: &pedido,
            contacto: nuevo.contacto,
            oportunidad: nuevo.oportunidad,
            creado_por: nuevo.creado_por,
        },
    )
    .await
    .map_err(ErrorServicioVentas::from)?;
    Ok(PedidoCreado {
        pedido: guardado.id,
        items: guardado.items,
        total_centimos: pedido.total().centimos(),
    })
}

/// Cambia el nombre, el precio o los dos de un producto en la transacción de `conexion`, con su auditoría a nombre de `autor`. Bloquea la fila
/// (`FOR UPDATE`) y compara con lo que se leyó: si el producto ya no está como `antes` (otra persona lo cambió), responde
/// [`ErrorVentasApi::Conflicto`] y no cambia nada. Las reglas (nombre válido, moneda que no cambia, producto cerrado que no se edita)
/// son las del dominio. No confirma. La usa eventos al editar un evento.
pub async fn cambiar_producto_en(
    conexion: &mut PgConnection,
    autor: &Autor,
    empresa: EmpresaId,
    producto: ProductoId,
    edicion: &EdicionDeProducto,
) -> Result<(), ErrorVentasApi> {
    let mut conflicto = false;
    let cambiar = |p: &mut ventas_domain::Producto| -> Result<(), ventas_domain::ErrorVentas> {
        let nombre_cambio = edicion
            .nombre
            .as_ref()
            .is_some_and(|(antes, _)| p.nombre() != antes);
        let precio_cambio = edicion
            .precio_centimos
            .is_some_and(|(antes, _)| p.precio().centimos() != antes);
        if nombre_cambio || precio_cambio {
            conflicto = true;
            return Ok(());
        }
        if let Some((_, nuevo)) = &edicion.nombre {
            p.renombrar(nuevo)?;
        }
        if let Some((_, nuevo)) = edicion.precio_centimos {
            p.cambiar_precio(ventas_domain::Monto::nuevo(nuevo, p.precio().moneda())?)?;
        }
        Ok(())
    };
    actualizar_producto(conexion, autor, empresa, producto, cambiar)
        .await
        .map_err(ErrorServicioVentas::from)?;
    if conflicto {
        return Err(ErrorVentasApi::Conflicto("el producto"));
    }
    Ok(())
}

/// Anula el pedido de un ítem en la transacción de `conexion`, con su auditoría a nombre de `autor` (con
/// [`crate::actualizar::anular_pedido_del_item`]). Ya anulado, no hace nada. No confirma. La usa eventos al cancelar una inscripción
/// con pedido (aclarado 22 de la spec 020): lo cobrado queda como excepción para devolverlo y ningún pago suyo se puede aprobar.
pub async fn anular_pedido_del_item_en(
    conexion: &mut PgConnection,
    autor: &Autor,
    empresa: EmpresaId,
    item: ItemPedidoId,
) -> Result<(), ErrorVentasApi> {
    anular_pedido_del_item(conexion, autor, empresa, item)
        .await
        .map_err(ErrorServicioVentas::from)?;
    Ok(())
}
