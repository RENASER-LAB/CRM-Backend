//! Las rutas HTTP de ventas (spec 020, T6, mitad de ventas) con la app completa y PostgreSQL de verdad: sin sesión (401), sin el
//! permiso (403), lo ajeno (404), el flujo de un pago con su captura (cuerpo crudo de la imagen), la reglas de la imagen y los
//! reembolsos con su aprobación. Las pruebas de seguridad llevan `// Seguridad:`; los ids 020-H1 y 020-H2 los pone la spec cuando
//! estén las dos mitades (ventas y eventos).
//!
//! Necesitan la base de prueba (`TEST_DATABASE_URL` y `TEST_DATABASE_URL_MIGRACIONES`); sin ella se saltan, salvo con
//! `EXIGIR_BD=1` (lo pone `scripts/verificar.sh`).
#![allow(clippy::unwrap_used)]

mod comun;

use axum::Router;
use axum::body::Body;
use axum::http::{Method, Request, StatusCode};
use comun::{agregar, correo, crear_empresa, pedir, pedir_como};
use kernel::EmpresaId;
use plataforma::bd::transaccion_de;
use serde_json::{Value, json};
use sqlx::PgPool;
use std::time::Duration;
use tower::ServiceExt;
use uuid::Uuid;

/// Una imagen PNG mínima válida para el tipo (solo su firma y unos bytes).
const PNG: [u8; 12] = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 9, 8, 7, 6];

/// La app con carpeta de archivos (para las capturas) en una carpeta temporal propia de la prueba.
async fn app_con_capturas() -> Option<(Router, PgPool)> {
    let pool = comun::pool_migrado().await?;
    let dir = std::env::temp_dir().join(format!("ventas-capturas-{}", Uuid::new_v4()));
    let app = crm_api::aplicacion_con_archivos(
        pool.clone(),
        Duration::from_secs(10),
        comun::keycloak().await,
        Some(dir),
    )
    .unwrap();
    Some((app, pool))
}

/// La app sin carpeta de archivos: las rutas de captura deben decir que no están disponibles.
async fn app_sin_capturas() -> Option<(Router, PgPool)> {
    comun::app().await
}

/// Un pedido crudo con cuerpo binario: devuelve estado, cabeceras y bytes.
async fn crudo(
    app: &Router,
    token: Option<&str>,
    metodo: Method,
    ruta: &str,
    tipo: Option<&str>,
    cuerpo: Vec<u8>,
) -> (StatusCode, axum::http::HeaderMap, Vec<u8>) {
    let mut req = Request::builder().method(metodo).uri(ruta);
    if let Some(t) = token {
        req = req.header("authorization", format!("Bearer {t}"));
    }
    if let Some(t) = tipo {
        req = req.header("content-type", t);
    }
    let r = app
        .clone()
        .oneshot(req.body(Body::from(cuerpo)).unwrap())
        .await
        .unwrap();
    let (estado, cabeceras) = (r.status(), r.headers().clone());
    let bytes = axum::body::to_bytes(r.into_body(), 1 << 24)
        .await
        .unwrap()
        .to_vec();
    (estado, cabeceras, bytes)
}

/// Una empresa con su marca y una persona de cada rol que usa ventas. Los tokens son `persona:<correo>`.
struct Equipo {
    empresa: String,
    marca: String,
    admin: String,
    gerencia: String,
    atencion: String,
    marketing: String,
}

async fn equipo(app: &Router) -> Equipo {
    let empresa = crear_empresa(app).await["id"].as_str().unwrap().to_owned();
    let mut tokens = vec![];
    for rol in ["Administrador", "Gerencia", "Atención al cliente", "Marketing"] {
        let c = correo("ventas");
        agregar(app, &empresa, &c, rol).await;
        tokens.push(format!("persona:{c}"));
    }
    let cuerpo = json!({"nombre": "Escuela", "nombre_corto": "ESC", "color": "#C8102E"});
    let (s, m, _) = pedir(
        app,
        Method::POST,
        &format!("/v1/empresas/{empresa}/marcas"),
        Some(cuerpo),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED, "{m}");
    let mut t = tokens.into_iter();
    Equipo {
        empresa,
        marca: m["id"].as_str().unwrap().to_owned(),
        admin: t.next().unwrap(),
        gerencia: t.next().unwrap(),
        atencion: t.next().unwrap(),
        marketing: t.next().unwrap(),
    }
}

/// Un producto de S/ 280 a la venta (lo crea y lo pasa a la venta Gerencia) y un pedido suyo de un ítem, sembrados con SQL (crear
/// el pedido es de eventos). Devuelve (producto, pedido).
async fn producto_y_pedido(app: &Router, pool: &PgPool, e: &Equipo) -> (String, Uuid) {
    let ruta = format!("/v1/empresas/{}/productos", e.empresa);
    let cuerpo = json!({"marca_id": e.marca, "nombre": "Retiro", "tipo": "evento", "precio_centimos": 28000, "moneda": "PEN"});
    let (s, p, _) = pedir_como(app, Some(&e.gerencia), Method::POST, &ruta, Some(cuerpo)).await;
    assert_eq!(s, StatusCode::CREATED, "{p}");
    let id = p["id"].as_str().unwrap().to_owned();
    let (s, p, _) = pedir_como(
        app,
        Some(&e.gerencia),
        Method::PATCH,
        &format!("{ruta}/{id}"),
        Some(json!({"estado": "a_la_venta"})),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{p}");
    let empresa = EmpresaId::desde(e.empresa.parse().unwrap());
    let mut tx = transaccion_de(pool, empresa).await.unwrap();
    let contacto: Uuid =
        sqlx::query_scalar("INSERT INTO contactos.contactos (empresa_id) VALUES ($1) RETURNING id")
            .bind(empresa.valor())
            .fetch_one(&mut *tx)
            .await
            .unwrap();
    let pedido: Uuid = sqlx::query_scalar(
        "INSERT INTO ventas.pedidos (empresa_id, contacto_id, estado, moneda) VALUES ($1, $2, 'abierto', 'PEN') RETURNING id",
    )
    .bind(empresa.valor())
    .bind(contacto)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO ventas.pedido_items (empresa_id, pedido_id, producto_id, cantidad, precio_unitario, descuento)
         VALUES ($1, $2, $3, 1, 280, 0)",
    )
    .bind(empresa.valor())
    .bind(pedido)
    .bind(id.parse::<Uuid>().unwrap())
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    (id, pedido)
}

fn ruta_pagos(e: &Equipo, pedido: Uuid, operacion: &str, monto: i64) -> String {
    format!(
        "/v1/empresas/{}/pedidos/{pedido}/pagos?via=yape&monto_centimos={monto}&operacion={operacion}",
        e.empresa
    )
}

#[tokio::test]
async fn cada_ruta_pide_sesion_permiso_y_empresa() {
    // Seguridad: 401, 403 y 404 en las rutas de ventas
    let Some((app, pool)) = app_con_capturas().await else {
        return;
    };
    let (e, otra) = (equipo(&app).await, equipo(&app).await);
    let (_, pedido) = producto_y_pedido(&app, &pool, &e).await;
    let nada = Uuid::new_v4();
    let base = format!("/v1/empresas/{}", e.empresa);
    let rutas: Vec<(Method, String, Option<Value>)> = vec![
        (Method::GET, format!("{base}/productos"), None),
        (
            Method::POST,
            format!("{base}/productos"),
            Some(
                json!({"marca_id": e.marca, "nombre": "X", "tipo": "curso", "precio_centimos": 1, "moneda": "PEN"}),
            ),
        ),
        (
            Method::PATCH,
            format!("{base}/productos/{nada}"),
            Some(json!({"estado": "cerrado"})),
        ),
        (
            Method::POST,
            format!("{base}/pedidos/{pedido}/enlaces"),
            Some(json!({"tipo": "total", "url": "https://pago.example/x"})),
        ),
        (Method::POST, format!("{base}/pedidos/{pedido}/anulacion"), None),
        (
            Method::POST,
            format!("{base}/pagos/{nada}/revision"),
            Some(json!({"decision": "aprobar"})),
        ),
        (Method::GET, format!("{base}/pagos/{nada}/captura"), None),
        (
            Method::POST,
            format!("{base}/pagos/{nada}/reembolsos"),
            Some(json!({"monto_centimos": 1, "motivo": "x"})),
        ),
        (Method::POST, format!("{base}/reembolsos/{nada}/aprobacion"), None),
    ];
    for (metodo, ruta, cuerpo) in &rutas {
        let (s, ..) = pedir_como(&app, None, metodo.clone(), ruta, cuerpo.clone()).await;
        assert_eq!(s, StatusCode::UNAUTHORIZED, "sin sesión: {metodo} {ruta}");
        let (s, ..) = pedir_como(&app, Some(&e.marketing), metodo.clone(), ruta, cuerpo.clone()).await;
        assert_eq!(
            s,
            StatusCode::FORBIDDEN,
            "Marketing no tiene el permiso: {metodo} {ruta}"
        );
        let (s, ..) = pedir_como(&app, Some(&otra.admin), metodo.clone(), ruta, cuerpo.clone()).await;
        assert_eq!(s, StatusCode::NOT_FOUND, "otra empresa: {metodo} {ruta}");
    }
    let (s, ..) = crudo(
        &app,
        None,
        Method::POST,
        &ruta_pagos(&e, pedido, "X", 100),
        Some("image/png"),
        PNG.to_vec(),
    )
    .await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);
    let (s, ..) = crudo(
        &app,
        Some(&e.marketing),
        Method::POST,
        &ruta_pagos(&e, pedido, "X", 100),
        Some("image/png"),
        PNG.to_vec(),
    )
    .await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    let (s, ..) = crudo(
        &app,
        Some(&otra.admin),
        Method::POST,
        &ruta_pagos(&e, pedido, "X", 100),
        Some("image/png"),
        PNG.to_vec(),
    )
    .await;
    assert_eq!(s, StatusCode::NOT_FOUND, "el pedido de otra empresa no existe");
}

#[tokio::test]
async fn el_flujo_de_un_pago_con_captura_hasta_el_reembolso_aprobado_por_otra_persona() {
    // Seguridad: la captura se entrega con sus cabeceras y el aprobador es otra persona
    let Some((app, pool)) = app_con_capturas().await else {
        return;
    };
    let e = equipo(&app).await;
    let (producto, pedido) = producto_y_pedido(&app, &pool, &e).await;
    let base = format!("/v1/empresas/{}", e.empresa);
    // La lista trae el producto.
    let (s, lista, _) = pedir_como(
        &app,
        Some(&e.gerencia),
        Method::GET,
        &format!("{base}/productos"),
        None,
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(lista["productos"][0]["id"], producto);
    assert_eq!(lista["productos"][0]["estado"], "a_la_venta");
    // Un enlace por el total.
    let cuerpo = json!({"tipo": "total", "url": "https://pago.example/abc", "enviado": true});
    let (s, enlace, _) = pedir_como(
        &app,
        Some(&e.atencion),
        Method::POST,
        &format!("{base}/pedidos/{pedido}/enlaces"),
        Some(cuerpo),
    )
    .await;
    assert_eq!(
        (s, enlace["monto_centimos"].clone()),
        (StatusCode::CREATED, json!(28000)),
        "{enlace}"
    );
    // La captura: cuerpo crudo con su tipo.
    let (s, _, bytes) = crudo(
        &app,
        Some(&e.atencion),
        Method::POST,
        &ruta_pagos(&e, pedido, "OP-1", 28_000),
        Some("image/png"),
        PNG.to_vec(),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED, "{}", String::from_utf8_lossy(&bytes));
    let pago: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(pago["estado"], "por_revisar");
    let id_pago = pago["id"].as_str().unwrap();
    // La misma operación otra vez: 409 y no queda otro pago.
    let (s, _, _) = crudo(
        &app,
        Some(&e.atencion),
        Method::POST,
        &ruta_pagos(&e, pedido, "OP-1", 28_000),
        Some("image/png"),
        PNG.to_vec(),
    )
    .await;
    assert_eq!(s, StatusCode::CONFLICT);
    // Ver la captura: el tipo lo fijamos nosotros y no se guarda en cachés.
    let (s, cab, bytes) = crudo(
        &app,
        Some(&e.atencion),
        Method::GET,
        &format!("{base}/pagos/{id_pago}/captura"),
        None,
        vec![],
    )
    .await;
    assert_eq!((s, bytes), (StatusCode::OK, PNG.to_vec()));
    assert_eq!(cab["content-type"], "image/png");
    assert_eq!(cab["x-content-type-options"], "nosniff");
    assert_eq!(cab["cache-control"], "private, no-store");
    // Sin el permiso de pagos, Gerencia no ve la captura.
    let (s, ..) = pedir_como(
        &app,
        Some(&e.gerencia),
        Method::GET,
        &format!("{base}/pagos/{id_pago}/captura"),
        None,
    )
    .await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    // La revisión: aprobar (el pedido se confirma al pagarse completo) y repetirla es 409.
    let aprobar = json!({"decision": "aprobar"});
    let (s, p, _) = pedir_como(
        &app,
        Some(&e.atencion),
        Method::POST,
        &format!("{base}/pagos/{id_pago}/revision"),
        Some(aprobar.clone()),
    )
    .await;
    assert_eq!(
        (s, p["estado"].clone(), p["pedido_confirmado"].clone()),
        (StatusCode::OK, json!("aprobado"), json!(true)),
        "{p}"
    );
    let (s, ..) = pedir_como(
        &app,
        Some(&e.atencion),
        Method::POST,
        &format!("{base}/pagos/{id_pago}/revision"),
        Some(aprobar),
    )
    .await;
    assert_eq!(s, StatusCode::CONFLICT);
    let (s, ..) = pedir_como(
        &app,
        Some(&e.atencion),
        Method::POST,
        &format!("{base}/pagos/{id_pago}/revision"),
        Some(json!({"decision": "quizás"})),
    )
    .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    // El reembolso lo pide Atención y NO lo puede aprobar (sin permiso); Gerencia sí; el Administrador que lo pidió, tampoco.
    let ruta = format!("{base}/pagos/{id_pago}/reembolsos");
    let (s, r, _) = pedir_como(
        &app,
        Some(&e.atencion),
        Method::POST,
        &ruta,
        Some(json!({"monto_centimos": 28001, "motivo": "x"})),
    )
    .await;
    assert_eq!(s, StatusCode::CONFLICT, "pasa del pago: {r}");
    let (s, r, _) = pedir_como(
        &app,
        Some(&e.atencion),
        Method::POST,
        &ruta,
        Some(json!({"monto_centimos": 1000, "motivo": "Pagó dos veces"})),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED, "{r}");
    let aprobacion = format!("{base}/reembolsos/{}/aprobacion", r["id"].as_str().unwrap());
    let (s, ..) = pedir_como(&app, Some(&e.atencion), Method::POST, &aprobacion, None).await;
    assert_eq!(s, StatusCode::FORBIDDEN, "Atención no tiene reembolsos:aprobar");
    let (s, r2, _) = pedir_como(
        &app,
        Some(&e.admin),
        Method::POST,
        &ruta,
        Some(json!({"monto_centimos": 500, "motivo": "Otro"})),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED, "{r2}");
    let propia = format!("{base}/reembolsos/{}/aprobacion", r2["id"].as_str().unwrap());
    let (s, m, _) = pedir_como(&app, Some(&e.admin), Method::POST, &propia, None).await;
    assert_eq!(
        (s, m["error"]["codigo"].clone()),
        (StatusCode::FORBIDDEN, json!("aprobador_es_solicitante")),
        "ni siendo Administrador"
    );
    let (s, a, _) = pedir_como(&app, Some(&e.gerencia), Method::POST, &aprobacion, None).await;
    assert_eq!((s, a["aprobado"].clone()), (StatusCode::OK, json!(true)), "{a}");
    let (s, ..) = pedir_como(&app, Some(&e.gerencia), Method::POST, &aprobacion, None).await;
    assert_eq!(s, StatusCode::CONFLICT, "se aprueba una sola vez");
}

#[tokio::test]
async fn una_captura_que_no_es_lo_que_dice_o_es_muy_grande_se_rechaza_antes_de_guardarse() {
    // Seguridad: tipo real, tipo declarado y tamaño de la captura
    let Some((app, pool)) = app_con_capturas().await else {
        return;
    };
    let e = equipo(&app).await;
    let (_, pedido) = producto_y_pedido(&app, &pool, &e).await;
    let ruta = ruta_pagos(&e, pedido, "OP-2", 100);
    for (tipo, bytes) in [
        (Some("image/jpeg"), PNG.to_vec()),
        (Some("image/png"), b"<script>alert(1)</script>".to_vec()),
        (Some("text/html"), PNG.to_vec()),
        (None, PNG.to_vec()),
        (Some("image/png"), vec![]),
    ] {
        let (s, ..) = crudo(&app, Some(&e.atencion), Method::POST, &ruta, tipo, bytes).await;
        assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{tipo:?}");
    }
    let mut grande = PNG.to_vec();
    grande.resize(5 * 1024 * 1024 + 1, 0);
    let (s, ..) = crudo(
        &app,
        Some(&e.atencion),
        Method::POST,
        &ruta,
        Some("image/png"),
        grande,
    )
    .await;
    assert_eq!(s, StatusCode::PAYLOAD_TOO_LARGE);
    let pagos = sqlx::query_scalar::<_, i64>("SELECT count(*) FROM ventas.pagos")
        .fetch_one(
            &mut *transaccion_de(&pool, EmpresaId::desde(e.empresa.parse().unwrap()))
                .await
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(pagos, 0, "ningún pago quedó guardado");
}

#[tokio::test]
async fn sin_carpeta_de_archivos_las_capturas_responden_503_claro_y_lo_demas_funciona() {
    // Seguridad: sin directorio configurado
    let Some((app, pool)) = app_sin_capturas().await else {
        return;
    };
    let e = equipo(&app).await;
    let (producto, pedido) = producto_y_pedido(&app, &pool, &e).await;
    let (s, _, bytes) = crudo(
        &app,
        Some(&e.atencion),
        Method::POST,
        &ruta_pagos(&e, pedido, "OP-3", 100),
        Some("image/png"),
        PNG.to_vec(),
    )
    .await;
    assert_eq!(s, StatusCode::SERVICE_UNAVAILABLE);
    let m: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(m["error"]["codigo"], "capturas_no_disponibles", "{m}");
    // Un pago que ya tenía captura (de cuando sí había carpeta): verla sin carpeta es 503; uno que no existe, 404.
    let empresa_id = EmpresaId::desde(e.empresa.parse().unwrap());
    let mut tx = transaccion_de(&pool, empresa_id).await.unwrap();
    let archivo: Uuid = sqlx::query_scalar(
        "INSERT INTO archivos.archivos (empresa_id, ruta, tipo_mime, bytes, huella) VALUES ($1, 'x/y', 'image/png', 10, $2) RETURNING id",
    )
    .bind(empresa_id.valor())
    .bind(format!("{:0>64}", Uuid::new_v4().simple().to_string()))
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    let pago: Uuid = sqlx::query_scalar(
        "INSERT INTO ventas.pagos (empresa_id, pedido_id, via, monto, estado, comprobante_id, recibido_en)
         VALUES ($1, $2, 'yape', 1, 'por_revisar', $3, now()) RETURNING id",
    )
    .bind(empresa_id.valor())
    .bind(pedido)
    .bind(archivo)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let ruta = |id: Uuid| format!("/v1/empresas/{}/pagos/{id}/captura", e.empresa);
    let (s, m, _) = pedir_como(&app, Some(&e.atencion), Method::GET, &ruta(pago), None).await;
    assert_eq!(
        (s, m["error"]["codigo"].clone()),
        (StatusCode::SERVICE_UNAVAILABLE, json!("capturas_no_disponibles"))
    );
    let (s, ..) = pedir_como(&app, Some(&e.atencion), Method::GET, &ruta(Uuid::new_v4()), None).await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    let (s, ..) = pedir_como(
        &app,
        Some(&e.gerencia),
        Method::GET,
        &format!("/v1/empresas/{}/productos", e.empresa),
        None,
    )
    .await;
    assert_eq!(s, StatusCode::OK, "lo demás de ventas funciona ({producto})");
}

#[tokio::test]
async fn productos_con_datos_malos_se_rechazan_y_el_estado_avanza_en_un_solo_sentido() {
    // Seguridad: entradas no confiables de productos
    let Some((app, _)) = app_con_capturas().await else {
        return;
    };
    let e = equipo(&app).await;
    let ruta = format!("/v1/empresas/{}/productos", e.empresa);
    let bueno = json!({"marca_id": e.marca, "nombre": "Taller", "tipo": "curso", "precio_centimos": 9000, "moneda": "PEN"});
    for cambio in [
        json!({"nombre": ""}),
        json!({"tipo": "otro"}),
        json!({"moneda": "EUR"}),
        json!({"precio_centimos": -1}),
        json!({"marca_id": Uuid::new_v4()}),
        json!({"extra": 1}),
    ] {
        let mut cuerpo = bueno.clone();
        for (k, v) in cambio.as_object().unwrap() {
            cuerpo[k] = v.clone();
        }
        let (s, ..) = pedir_como(&app, Some(&e.gerencia), Method::POST, &ruta, Some(cuerpo)).await;
        assert!(
            s == StatusCode::UNPROCESSABLE_ENTITY || s == StatusCode::BAD_REQUEST,
            "{cambio}: {s}"
        );
    }
    let (s, p, _) = pedir_como(&app, Some(&e.gerencia), Method::POST, &ruta, Some(bueno)).await;
    assert_eq!(
        (s, p["estado"].clone()),
        (StatusCode::CREATED, json!("borrador")),
        "{p}"
    );
    let una = format!("{ruta}/{}", p["id"].as_str().unwrap());
    let (s, ..) = pedir_como(
        &app,
        Some(&e.gerencia),
        Method::PATCH,
        &una,
        Some(json!({"estado": "cerrado"})),
    )
    .await;
    assert_eq!(s, StatusCode::CONFLICT, "de borrador no se salta a cerrado");
    let (s, ..) = pedir_como(&app, Some(&e.gerencia), Method::PATCH, &una, Some(json!({}))).await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    let (s, p, _) = pedir_como(
        &app,
        Some(&e.gerencia),
        Method::PATCH,
        &una,
        Some(json!({"nombre": "Taller 2", "estado": "a_la_venta"})),
    )
    .await;
    assert_eq!(
        (s, p["nombre"].clone(), p["estado"].clone()),
        (StatusCode::OK, json!("Taller 2"), json!("a_la_venta")),
        "{p}"
    );
}
