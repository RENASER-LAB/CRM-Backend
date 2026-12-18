//! Seguridad por fila de las siete tablas de ventas (I-001): una empresa no ve ni escribe lo de otra, y sin empresa fijada no se
//! ve nada. Cada tabla se prueba por separado y su mensaje dice cuál falló. Para demostrar que la prueba puede fallar se
//! desactiva la política de una tabla a propósito (`ALTER TABLE … DISABLE ROW LEVEL SECURITY`) y se ve caer su aserción; la
//! evidencia va en la entrega.
//!
//! Necesitan `TEST_DATABASE_URL` y `TEST_DATABASE_URL_MIGRACIONES`; sin ellas se saltan, salvo con `EXIGIR_BD=1`.
#![allow(clippy::unwrap_used, clippy::panic)]

mod comun;

use comun::*;
use kernel::{OportunidadId, Permiso};
use plataforma::bd;
use sqlx::AssertSqlSafe;
use ventas_api::ItemNuevo;
use ventas_application::{
    ComandosVentas, DatosEnlace, DatosPago, DatosPedido, DatosProducto, DatosReembolso, MontoDelEnlace,
    Revision,
};

/// Las tablas con seguridad por fila y una sentencia que intenta escribir en ellas con la empresa `{a}` (ajena para quien
/// escribe). La seguridad por fila rechaza antes que cualquier restricción, así que bastan las columnas que cada tabla exige.
const TABLAS: [(&str, &str); 7] = [
    (
        "productos",
        "INSERT INTO ventas.productos (empresa_id, marca_id, nombre, tipo, precio, moneda, estado) VALUES ('{a}', '{marca}', 'x', 'curso', 1, 'PEN', 'borrador')",
    ),
    (
        "pedidos",
        "INSERT INTO ventas.pedidos (empresa_id, contacto_id, estado, moneda) VALUES ('{a}', '{contacto}', 'abierto', 'PEN')",
    ),
    (
        "pedido_items",
        "INSERT INTO ventas.pedido_items (empresa_id, pedido_id, producto_id, cantidad, precio_unitario, descuento) VALUES ('{a}', gen_random_uuid(), gen_random_uuid(), 1, 1, 0)",
    ),
    (
        "enlaces_pago",
        "INSERT INTO ventas.enlaces_pago (empresa_id, pedido_id, monto, url) VALUES ('{a}', gen_random_uuid(), 1, 'https://x.example')",
    ),
    (
        "pagos",
        "INSERT INTO ventas.pagos (empresa_id, pedido_id, via, monto, estado, recibido_en) VALUES ('{a}', gen_random_uuid(), 'yape', 1, 'por_revisar', now())",
    ),
    (
        "reembolsos",
        "INSERT INTO ventas.reembolsos (empresa_id, pago_id, monto, motivo, solicitado_por) VALUES ('{a}', gen_random_uuid(), 1, 'x', gen_random_uuid())",
    ),
    (
        "auditoria",
        "INSERT INTO ventas.auditoria (empresa_id, actor_tipo, accion, entidad, resultado) VALUES ('{a}', 'sistema', 'x', 'x', 'hecho')",
    ),
];

/// Una empresa con una fila en cada tabla de ventas, hechas con el servicio real.
async fn con_datos(b: &Bases) -> Entorno {
    let (e, s) = (entorno(b).await, servicio(b, Some(50)));
    let todo = actor(&e, 2, &TODOS);
    let datos = DatosProducto {
        marca_id: e.marca,
        responsable_id: None,
        nombre: "Retiro".into(),
        tipo: "evento".into(),
        precio_centimos: 28_000,
        moneda: "PEN".into(),
    };
    let producto = s.crear_producto(&todo, e.empresa, datos).await.unwrap();
    s.cambiar_estado_producto(&todo, e.empresa, producto.id, "a_la_venta")
        .await
        .unwrap();
    let pedido = DatosPedido {
        contacto_id: e.contacto,
        oportunidad_id: Some(OportunidadId::desde(e.oportunidad)),
        moneda: "PEN".into(),
        items: vec![ItemNuevo {
            producto: producto.id,
            cantidad: 1,
            precio_unitario_centimos: None,
            descuento_centimos: 0,
        }],
    };
    let pedido = s.crear_pedido(&todo, e.empresa, pedido).await.unwrap();
    let enlace = DatosEnlace {
        monto: MontoDelEnlace::Total,
        url: "https://pago.example/x".into(),
        enviado: true,
        vence_en: None,
    };
    s.registrar_enlace(&todo, e.empresa, pedido.id, enlace)
        .await
        .unwrap();
    let pago = DatosPago {
        via: "yape".into(),
        monto_centimos: 28_000,
        id_externo: None,
        comprobante_id: Some(e.archivo),
        enlace_pago_id: None,
    };
    let pago = s.registrar_pago(&todo, e.empresa, pedido.id, pago).await.unwrap();
    s.revisar_pago(&todo, e.empresa, pago.id, Revision::Aprobar)
        .await
        .unwrap();
    let pide = actor(&e, 0, &[Permiso::ReembolsosRegistrar]);
    let datos = DatosReembolso {
        monto_centimos: 100,
        motivo: "x".into(),
    };
    s.registrar_reembolso(&pide, e.empresa, pago.id, datos)
        .await
        .unwrap();
    e
}

#[tokio::test]
async fn ninguna_tabla_de_ventas_deja_ver_ni_escribir_lo_de_otra_empresa() {
    // Seguridad: aislamiento por empresa de las siete tablas de ventas, RLS
    // Aceptación: 020-V11
    let Some(b) = bases().await else { return };
    let (a, otra) = (con_datos(&b).await, entorno(&b).await);
    for (tabla, escribir) in TABLAS {
        // 1. La dueña de los datos los ve: la prueba no pasa por una tabla vacía.
        let propias = contar(&b, a.empresa, &format!("SELECT count(*) FROM ventas.{tabla}")).await;
        assert!(
            propias > 0,
            "{tabla}: la empresa dueña no ve sus propias filas ({propias})"
        );
        // 2. Otra empresa no ve ninguna de esas filas.
        let sql = format!(
            "SELECT count(*) FROM ventas.{tabla} WHERE empresa_id = '{}'",
            a.empresa.valor()
        );
        let ajenas = contar(&b, otra.empresa, &sql).await;
        assert_eq!(ajenas, 0, "{tabla}: otra empresa ve {ajenas} filas ajenas");
        // 3. No puede cambiarlas: la sentencia no toca ninguna fila.
        let mut tx = bd::transaccion_de(&b.app, otra.empresa).await.unwrap();
        let cambio: String = match tabla {
            "productos" => "UPDATE ventas.productos SET nombre = 'robado'".to_owned(),
            "pedidos" => "UPDATE ventas.pedidos SET estado = 'anulado'".to_owned(),
            "enlaces_pago" => "UPDATE ventas.enlaces_pago SET enviado_en = now()".to_owned(),
            "pagos" => "UPDATE ventas.pagos SET estado = 'rechazado'".to_owned(),
            "reembolsos" => "UPDATE ventas.reembolsos SET devuelto_en = now()".to_owned(),
            _ => format!("SELECT id FROM ventas.{tabla}"),
        };
        let sql = format!("{cambio} WHERE empresa_id = '{}'", a.empresa.valor());
        let tocadas = sqlx::query(AssertSqlSafe(sql))
            .execute(&mut *tx)
            .await
            .map(|r| r.rows_affected())
            .unwrap_or(0);
        assert_eq!(tocadas, 0, "{tabla}: otra empresa cambió {tocadas} filas ajenas");
        drop(tx);
        // 4. No puede escribir con el id de la ajena.
        let mut tx = bd::transaccion_de(&b.app, otra.empresa).await.unwrap();
        let sentencia = escribir
            .replace("{a}", &a.empresa.valor().to_string())
            .replace("{marca}", &a.marca.valor().to_string())
            .replace("{contacto}", &a.contacto.valor().to_string());
        let r = sqlx::query(AssertSqlSafe(sentencia)).execute(&mut *tx).await;
        let rechazada =
            matches!(&r, Err(sqlx::Error::Database(d)) if d.message().contains("row-level security"));
        assert!(
            rechazada,
            "{tabla}: la base dejó escribir con otra empresa o falló por otra razón: {r:?}"
        );
        drop(tx);
        // 5. Sin empresa fijada no se ve nada.
        let sin_empresa: i64 =
            sqlx::query_scalar(AssertSqlSafe(format!("SELECT count(*) FROM ventas.{tabla}")))
                .fetch_one(&b.app)
                .await
                .unwrap();
        assert_eq!(
            sin_empresa, 0,
            "{tabla}: sin empresa fijada se ven {sin_empresa} filas"
        );
    }
}
