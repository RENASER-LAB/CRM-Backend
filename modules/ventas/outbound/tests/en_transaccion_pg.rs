//! Crear el producto de un evento y el pedido de una inscripción dentro de la transacción de otro módulo: todo o nada.
//! Necesitan `TEST_DATABASE_URL` y `TEST_DATABASE_URL_MIGRACIONES`; sin ellas se saltan, salvo con `EXIGIR_BD=1`.
#![allow(clippy::unwrap_used, clippy::panic)]

mod comun;

use comun::*;
use kernel::OportunidadId;
use plataforma::bd;
use ventas_api::{ErrorVentasApi, ItemNuevo, NuevoProductoDeEvento, PedidoNuevo};
use ventas_outbound::{cambiar_producto_en, crear_pedido_en, crear_producto_de_evento_en};

/// La persona del equipo que pide el cambio.
fn autor(e: &Entorno) -> kernel::Autor {
    kernel::Autor::equipo(&actor(e, 0, &TODOS))
}

fn evento(e: &Entorno) -> NuevoProductoDeEvento {
    NuevoProductoDeEvento {
        marca: e.marca,
        responsable: Some(e.personas[0]),
        nombre: "Retiro de diciembre".into(),
        precio_centimos: 28_000,
        moneda: "PEN".into(),
    }
}

fn pedido_de(
    e: &Entorno,
    producto: ventas_api::ProductoId,
    oportunidad: Option<OportunidadId>,
) -> PedidoNuevo {
    PedidoNuevo {
        contacto: e.contacto,
        oportunidad,
        creado_por: Some(e.personas[0]),
        moneda: "PEN".into(),
        items: vec![ItemNuevo {
            producto,
            cantidad: 2,
            precio_unitario_centimos: None,
            descuento_centimos: 0,
        }],
    }
}

/// Cuántas filas de ventas hay en la empresa: productos, pedidos, ítems y auditoría.
async fn filas(b: &Bases, e: &Entorno) -> [i64; 4] {
    let mut r = [0; 4];
    for (i, t) in ["productos", "pedidos", "pedido_items", "auditoria"]
        .iter()
        .enumerate()
    {
        r[i] = contar(b, e.empresa, &format!("SELECT count(*) FROM ventas.{t}")).await;
    }
    r
}

#[tokio::test]
async fn el_producto_y_el_pedido_se_crean_en_la_transaccion_de_quien_llama_y_se_confirman_con_ella() {
    // Aceptación: 020-V8
    let Some(b) = bases().await else { return };
    let e = entorno(&b).await;
    let mut tx = bd::transaccion_de(&b.app, e.empresa).await.unwrap();
    let producto = crear_producto_de_evento_en(&mut tx, &autor(&e), e.empresa, &evento(&e))
        .await
        .unwrap();
    let pedido = crear_pedido_en(
        &mut tx,
        &autor(&e),
        e.empresa,
        &pedido_de(&e, producto, Some(OportunidadId::desde(e.oportunidad))),
    )
    .await
    .unwrap();
    assert_eq!(
        pedido.total_centimos, 56_000,
        "2 × 280, con el producto que acaba de crearse en la misma transacción"
    );
    assert_eq!(
        filas(&b, &e).await,
        [0, 0, 0, 0],
        "nada se ve desde afuera hasta confirmar"
    );
    tx.commit().await.unwrap();
    assert_eq!(
        filas(&b, &e).await,
        [1, 1, 1, 2],
        "producto, pedido, ítem y dos filas de auditoría"
    );
    let estado = contar_texto(
        &b,
        &e,
        &format!(
            "SELECT estado FROM ventas.productos WHERE id = '{}'",
            producto.valor()
        ),
    )
    .await;
    assert_eq!(estado, "a_la_venta");
    for id in [producto.valor(), pedido.pedido.valor(), pedido.items[0].valor()] {
        assert_eq!(
            id.get_version_num(),
            7,
            "los ids los genera la base con uuidv7(): {id}"
        );
    }
    let sql = "SELECT string_agg(DISTINCT actor_tipo || ':' || usuario_id::text, ',') FROM ventas.auditoria";
    let autores = contar_texto(&b, &e, sql).await;
    assert_eq!(
        autores,
        format!("equipo:{}", e.personas[0].valor()),
        "queda la persona que lo pidió"
    );
    // Sin nadie detrás, el autor es el sistema.
    let mut tx = bd::transaccion_de(&b.app, e.empresa).await.unwrap();
    crear_producto_de_evento_en(&mut tx, &kernel::Autor::sistema(), e.empresa, &evento(&e))
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let sql = "SELECT count(*) FROM ventas.auditoria WHERE actor_tipo = 'sistema'";
    assert_eq!(contar(&b, e.empresa, sql).await, 1);
}

#[tokio::test]
async fn si_lo_que_sigue_falla_no_queda_ni_producto_ni_pedido_ni_auditoria() {
    // Aceptación: 020-V8
    let Some(b) = bases().await else { return };
    let e = entorno(&b).await;
    // 1. Lo que sigue (por ejemplo, el evento de eventos) falla y quien llama descarta la transacción.
    let mut tx = bd::transaccion_de(&b.app, e.empresa).await.unwrap();
    let producto = crear_producto_de_evento_en(&mut tx, &autor(&e), e.empresa, &evento(&e))
        .await
        .unwrap();
    crear_pedido_en(&mut tx, &autor(&e), e.empresa, &pedido_de(&e, producto, None))
        .await
        .unwrap();
    tx.rollback().await.unwrap();
    assert_eq!(
        filas(&b, &e).await,
        [0, 0, 0, 0],
        "ni producto, ni pedido, ni ítems, ni auditoría"
    );
    // 2. El pedido mismo falla (una oportunidad de otro contacto) después de crear el producto: tampoco queda el producto.
    let otro = otro_contacto(&b, &e).await;
    let mut tx = bd::transaccion_de(&b.app, e.empresa).await.unwrap();
    let producto = crear_producto_de_evento_en(&mut tx, &autor(&e), e.empresa, &evento(&e))
        .await
        .unwrap();
    let mala = PedidoNuevo {
        contacto: otro,
        ..pedido_de(&e, producto, Some(OportunidadId::desde(e.oportunidad)))
    };
    let r = crear_pedido_en(&mut tx, &autor(&e), e.empresa, &mala).await;
    assert_eq!(r.unwrap_err(), ErrorVentasApi::NoExiste("la oportunidad"));
    drop(tx);
    assert_eq!(filas(&b, &e).await, [0, 0, 0, 0]);
}

#[tokio::test]
async fn las_reglas_del_dominio_se_aplican_y_lo_ajeno_no_existe() {
    // Aceptación: 020-V8
    let Some(b) = bases().await else { return };
    let (e, otra) = (entorno(&b).await, entorno(&b).await);
    let mut tx = bd::transaccion_de(&b.app, e.empresa).await.unwrap();
    let sin_nombre = NuevoProductoDeEvento {
        nombre: "  ".into(),
        ..evento(&e)
    };
    assert!(matches!(
        crear_producto_de_evento_en(&mut tx, &autor(&e), e.empresa, &sin_nombre).await,
        Err(ErrorVentasApi::DatoInvalido { .. })
    ));
    let euros = NuevoProductoDeEvento {
        moneda: "EUR".into(),
        ..evento(&e)
    };
    assert!(matches!(
        crear_producto_de_evento_en(&mut tx, &autor(&e), e.empresa, &euros).await,
        Err(ErrorVentasApi::DatoInvalido { .. })
    ));
    drop(tx);
    // Una marca de otra empresa: la clave foránea lo rechaza.
    let mut tx = bd::transaccion_de(&b.app, e.empresa).await.unwrap();
    let ajena = NuevoProductoDeEvento {
        marca: otra.marca,
        ..evento(&e)
    };
    assert_eq!(
        crear_producto_de_evento_en(&mut tx, &autor(&e), e.empresa, &ajena)
            .await
            .unwrap_err(),
        ErrorVentasApi::NoExiste("la marca")
    );
    drop(tx);
    // Un producto de otra empresa no se puede pedir.
    let mut tx_otra = bd::transaccion_de(&b.app, otra.empresa).await.unwrap();
    let ajeno = crear_producto_de_evento_en(&mut tx_otra, &autor(&otra), otra.empresa, &evento(&otra))
        .await
        .unwrap();
    tx_otra.commit().await.unwrap();
    let mut tx = bd::transaccion_de(&b.app, e.empresa).await.unwrap();
    let r = crear_pedido_en(&mut tx, &autor(&e), e.empresa, &pedido_de(&e, ajeno, None)).await;
    assert_eq!(r.unwrap_err(), ErrorVentasApi::NoExiste("el producto"));
}

#[tokio::test]
async fn cambiar_el_producto_compara_con_lo_leido_y_lo_audita() {
    // Aceptación: 020-V8
    let Some(b) = bases().await else { return };
    let e = entorno(&b).await;
    let mut tx = bd::transaccion_de(&b.app, e.empresa).await.unwrap();
    let producto = crear_producto_de_evento_en(&mut tx, &autor(&e), e.empresa, &evento(&e))
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let edicion = ventas_api::EdicionDeProducto {
        nombre_antes: "Retiro de diciembre".into(),
        nombre_despues: "Retiro de enero".into(),
        precio_antes_centimos: 28_000,
        precio_despues_centimos: 30_000,
    };
    let mut tx = bd::transaccion_de(&b.app, e.empresa).await.unwrap();
    cambiar_producto_en(&mut tx, &autor(&e), e.empresa, producto, &edicion)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let fila = contar_texto(
        &b,
        &e,
        &format!(
            "SELECT nombre || ':' || precio::text FROM ventas.productos WHERE id = '{}'",
            producto.valor()
        ),
    )
    .await;
    assert_eq!(fila, "Retiro de enero:300.00");
    assert_eq!(
        contar(
            &b,
            e.empresa,
            "SELECT count(*) FROM ventas.auditoria WHERE accion = 'cambiar' AND entidad = 'producto'"
        )
        .await,
        1
    );
    // Con el mismo «antes» otra vez: ya no está así, es un conflicto y no cambia nada ni audita.
    let mut tx = bd::transaccion_de(&b.app, e.empresa).await.unwrap();
    let r = cambiar_producto_en(&mut tx, &autor(&e), e.empresa, producto, &edicion).await;
    assert_eq!(r.unwrap_err(), ErrorVentasApi::Conflicto("el producto"));
    tx.commit().await.unwrap();
    assert_eq!(
        contar(
            &b,
            e.empresa,
            "SELECT count(*) FROM ventas.auditoria WHERE accion = 'cambiar' AND entidad = 'producto'"
        )
        .await,
        1
    );
    // Un nombre vacío lo rechaza el dominio; uno que no existe no existe.
    let vacio = ventas_api::EdicionDeProducto {
        nombre_antes: "Retiro de enero".into(),
        nombre_despues: " ".into(),
        precio_antes_centimos: 30_000,
        precio_despues_centimos: 30_000,
    };
    let mut tx = bd::transaccion_de(&b.app, e.empresa).await.unwrap();
    assert!(matches!(
        cambiar_producto_en(&mut tx, &autor(&e), e.empresa, producto, &vacio).await,
        Err(ErrorVentasApi::DatoInvalido { .. })
    ));
    drop(tx);
    let mut tx = bd::transaccion_de(&b.app, e.empresa).await.unwrap();
    let ninguno = ventas_api::ProductoId::desde(uuid::Uuid::from_u128(404));
    assert_eq!(
        cambiar_producto_en(&mut tx, &autor(&e), e.empresa, ninguno, &edicion)
            .await
            .unwrap_err(),
        ErrorVentasApi::NoExiste("el producto")
    );
}
