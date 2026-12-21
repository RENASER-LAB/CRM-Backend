//! La página de pago (spec 029) con la app completa y PostgreSQL de verdad: el equipo crea el enlace, la persona lo abre sin sesión,
//! sube su captura y el equipo la aprueba. Más lo que un anónimo no puede hacer. Necesita la base de prueba, como `ventas.rs`.
#![allow(clippy::unwrap_used)]

mod comun;
mod comun_fase5;

use axum::Router;
use axum::http::{Method, StatusCode, header};
use comun::pedir_como;
use comun_fase5::{Equipo, PNG, app_con_capturas, app_sin_capturas, crudo, equipo, producto_y_pedido};
use kernel::EmpresaId;
use plataforma::bd::transaccion_de;
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

fn empresa_de(e: &Equipo) -> EmpresaId {
    EmpresaId::desde(e.empresa.parse().unwrap())
}

/// Guarda con qué cobra la empresa, o una de sus marcas. Devuelve el error de la base si la rechaza.
async fn guardar_cobro(
    pool: &PgPool,
    e: &Equipo,
    marca: Option<&str>,
    (datos, medios): (Value, &[&str]),
) -> Result<(), sqlx::Error> {
    let empresa = empresa_de(e);
    let mut tx = transaccion_de(pool, empresa).await.unwrap();
    sqlx::query(
        "INSERT INTO integraciones.integraciones
           (empresa_id, proveedor, id_externo, marca_id, datos, medios, conectada_por, estado, conectada_en)
         SELECT $1, 'cobro_directo', COALESCE($2::text, 'empresa'), $2::uuid, $3::jsonb, $4, m.id, 'activa', now()
         FROM usuarios.membresias m WHERE m.empresa_id = $1 ORDER BY m.id LIMIT 1",
    )
    .bind(empresa.valor())
    .bind(marca)
    .bind(datos.to_string())
    .bind(medios)
    .execute(&mut *tx)
    .await?;
    tx.commit().await
}

/// Los datos de cobro con Yape a ese celular.
fn yape(celular: &str) -> (Value, &'static [&'static str]) {
    (
        json!({"yape": {"celular": celular, "titular": "Renaser"}}),
        &["yape"],
    )
}

/// Crea el enlace por el total y devuelve la ruta de la API de su página.
async fn enlace(app: &Router, e: &Equipo, pedido: Uuid) -> String {
    let ruta = format!("/v1/empresas/{}/pedidos/{pedido}/enlaces", e.empresa);
    let (s, r, _) = pedir_como(
        app,
        Some(&e.atencion),
        Method::POST,
        &ruta,
        Some(json!({"tipo": "total", "enviado": true})),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED, "{r}");
    let url = r["url"].as_str().unwrap();
    let codigo = url.strip_prefix("http://localhost:3000/pagar/").unwrap();
    assert_eq!(codigo.len(), 64);
    assert!(
        !url.contains(&pedido.to_string()),
        "la dirección no dice el pedido"
    );
    format!("/v1/pagar/{codigo}")
}

async fn ver(app: &Router, pagina: &str) -> (StatusCode, Value) {
    let (s, v, _) = pedir_como(app, None, Method::GET, pagina, None).await;
    (s, v)
}

async fn subir(app: &Router, pagina: &str, query: &str, bytes: Vec<u8>) -> StatusCode {
    let ruta = format!("{pagina}/captura?{query}");
    crudo(app, None, Method::POST, &ruta, Some("image/png"), bytes)
        .await
        .0
}

#[tokio::test]
async fn de_crear_el_enlace_a_ver_el_pedido_confirmado() {
    // Aceptación: 029-R1, 029-R3 y 029-R6
    let Some((app, pool)) = app_con_capturas().await else {
        return;
    };
    let e = equipo(&app).await;
    let (_, pedido) = producto_y_pedido(&app, &pool, &e).await;
    guardar_cobro(&pool, &e, None, yape("911111111")).await.unwrap();
    let pagina = enlace(&app, &e, pedido).await;
    let (s, v) = ver(&app, &pagina).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    let esperada = json!({
        "estado": "por_pagar", "marca": "Escuela", "concepto": "Retiro", "moneda": "PEN",
        "por_pagar_centimos": 28000, "vence_en": null, "medios": ["yape"],
        "yape": {"celular": "911111111", "titular": "Renaser", "tiene_qr": false}, "cuentas": [],
    });
    assert_eq!(v, esperada, "nada más que esto: sin ids ni datos de la persona");
    // Lo propio de la marca manda sobre lo de la empresa.
    guardar_cobro(&pool, &e, Some(&e.marca), yape("922222222"))
        .await
        .unwrap();
    assert_eq!(ver(&app, &pagina).await.1["yape"]["celular"], "922222222");

    assert_eq!(
        subir(&app, &pagina, "medio=yape", PNG.to_vec()).await,
        StatusCode::NO_CONTENT
    );
    let (_, v) = ver(&app, &pagina).await;
    assert_eq!(
        (v["estado"].as_str(), v["yape"].is_null()),
        (Some("en_revision"), true),
        "{v}"
    );
    // Una segunda captura no entra mientras la primera espera.
    let mut otra = PNG.to_vec();
    otra.push(1);
    assert_eq!(
        subir(&app, &pagina, "medio=yape", otra).await,
        StatusCode::UNPROCESSABLE_ENTITY
    );

    let empresa = empresa_de(&e);
    let mut tx = transaccion_de(&pool, empresa).await.unwrap();
    let (pago, monto, con_enlace): (Uuid, String, bool) = sqlx::query_as(
        "SELECT id, monto::text, enlace_pago_id IS NOT NULL AND comprobante_id IS NOT NULL FROM ventas.pagos WHERE pedido_id = $1",
    )
    .bind(pedido)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    assert_eq!((monto.as_str(), con_enlace), ("280.00", true));
    let quien: String = sqlx::query_scalar(
        "SELECT actor_tipo FROM ventas.auditoria WHERE entidad = 'pago' AND entidad_id = $1",
    )
    .bind(pago)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    assert_eq!(quien, "sistema", "no la subió nadie del equipo");
    drop(tx);
    let (s, r, _) = pedir_como(
        &app,
        Some(&e.atencion),
        Method::POST,
        &format!("/v1/empresas/{}/pagos/{pago}/revision", e.empresa),
        Some(json!({"decision": "aprobar"})),
    )
    .await;
    assert_eq!(
        (s, &r["pedido_confirmado"]),
        (StatusCode::OK, &json!(true)),
        "{r}"
    );
    let (_, v) = ver(&app, &pagina).await;
    assert_eq!(
        (v["estado"].as_str(), v["por_pagar_centimos"].as_i64()),
        (Some("pagado"), Some(0))
    );
}

#[tokio::test]
async fn quien_no_tiene_el_codigo_no_ve_nada() {
    // Aceptación: 029-R7
    // Seguridad: código que no se adivina, empresa suspendida y aislamiento por empresa
    let Some((app, pool)) = app_con_capturas().await else {
        return;
    };
    let e = equipo(&app).await;
    let (_, pedido) = producto_y_pedido(&app, &pool, &e).await;
    let pagina = enlace(&app, &e, pedido).await;
    let (s, inexistente) = ver(&app, &format!("/v1/pagar/{}", "0".repeat(64))).await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    for malo in [pedido.to_string(), "x".into(), "%27%20OR%201%3D1--".into()] {
        let r = ver(&app, &format!("/v1/pagar/{malo}")).await;
        assert_eq!(r, (StatusCode::NOT_FOUND, inexistente.clone()), "{malo}");
    }
    let ajena = format!("/v1/pagar/{}", "0".repeat(64));
    assert_eq!(
        subir(&app, &ajena, "medio=yape", PNG.to_vec()).await,
        StatusCode::NOT_FOUND
    );
    // crm_app no gana filas fijando por su cuenta la variable de la función.
    let codigo = pagina.rsplit('/').next().unwrap();
    let mut tx = pool.begin().await.unwrap();
    sqlx::query("SELECT set_config('app.codigo_enlace', $1, true)")
        .bind(codigo)
        .execute(&mut *tx)
        .await
        .unwrap();
    let filas: i64 = sqlx::query_scalar("SELECT count(*) FROM ventas.enlaces_pago")
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    assert_eq!(filas, 0, "sin empresa fijada no se ve ningún enlace");
    drop(tx);
    let (s, ..) = comun::pedir(
        &app,
        Method::POST,
        &format!("/v1/empresas/{}/suspender", e.empresa),
        None,
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(ver(&app, &pagina).await, (StatusCode::NOT_FOUND, inexistente));
}

#[tokio::test]
async fn la_captura_publica_solo_acepta_lo_que_la_pagina_ofrece() {
    // Seguridad: entradas no confiables en una ruta sin sesión
    let Some((app, pool)) = app_con_capturas().await else {
        return;
    };
    let e = equipo(&app).await;
    let (_, pedido) = producto_y_pedido(&app, &pool, &e).await;
    let pagina = enlace(&app, &e, pedido).await;
    assert_eq!(
        ver(&app, &pagina).await.1["medios"],
        json!([]),
        "sin datos de cobro no ofrece nada"
    );
    assert_eq!(
        subir(&app, &pagina, "medio=yape", PNG.to_vec()).await,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    guardar_cobro(&pool, &e, None, yape("911111111")).await.unwrap();
    let no = StatusCode::UNPROCESSABLE_ENTITY;
    assert_eq!(
        subir(&app, &pagina, "medio=transferencia", PNG.to_vec()).await,
        no
    );
    assert_eq!(subir(&app, &pagina, "medio=niubiz", PNG.to_vec()).await, no);
    assert_eq!(
        subir(&app, &pagina, "medio=yape&monto_centimos=0", PNG.to_vec()).await,
        no
    );
    assert_eq!(subir(&app, &pagina, "medio=yape", b"<script>".to_vec()).await, no);
    assert_eq!(
        subir(&app, &pagina, "medio=yape&operacion=1", PNG.to_vec()).await,
        StatusCode::BAD_REQUEST
    );
    let grande = vec![0u8; 5 * 1024 * 1024 + 1];
    assert_eq!(
        subir(&app, &pagina, "medio=yape", grande).await,
        StatusCode::PAYLOAD_TOO_LARGE
    );
    let (_, cabeceras, _) = crudo(&app, None, Method::GET, &pagina, None, vec![]).await;
    assert_eq!(cabeceras[header::CACHE_CONTROL], "no-store");
}

#[tokio::test]
async fn sin_carpeta_de_archivos_la_pagina_se_ve_y_la_captura_dice_que_no_esta_disponible() {
    let Some((app, pool)) = app_sin_capturas().await else {
        return;
    };
    let e = equipo(&app).await;
    let (_, pedido) = producto_y_pedido(&app, &pool, &e).await;
    guardar_cobro(&pool, &e, None, yape("911111111")).await.unwrap();
    let pagina = enlace(&app, &e, pedido).await;
    assert_eq!(ver(&app, &pagina).await.0, StatusCode::OK);
    assert_eq!(
        subir(&app, &pagina, "medio=yape", PNG.to_vec()).await,
        StatusCode::SERVICE_UNAVAILABLE
    );
}

#[tokio::test]
async fn la_base_exige_secreto_a_los_demas_y_lo_rechaza_en_el_cobro_directo() {
    // Seguridad: mínimo privilegio y forma de `integraciones`
    let Some((app, pool)) = app_sin_capturas().await else {
        return;
    };
    let (e, otra) = (equipo(&app).await, equipo(&app).await);
    let restriccion = |r: Result<(), sqlx::Error>| {
        let e = r.unwrap_err();
        e.as_database_error()
            .and_then(|d| d.constraint())
            .unwrap_or_default()
            .to_owned()
    };
    let sin_datos = (Value::Null, ["yape"].as_slice());
    assert_eq!(
        restriccion(guardar_cobro(&pool, &e, None, sin_datos).await),
        "integraciones_cobro_segun_proveedor"
    );
    let raro = (json!({}), ["niubiz"].as_slice());
    assert_eq!(
        restriccion(guardar_cobro(&pool, &e, None, raro).await),
        "integraciones_cobro_segun_proveedor"
    );
    assert_eq!(
        restriccion(guardar_cobro(&pool, &e, Some(&otra.marca), yape("911111111")).await),
        "integraciones_marca"
    );
    guardar_cobro(&pool, &e, None, yape("911111111")).await.unwrap();
    assert_eq!(
        restriccion(guardar_cobro(&pool, &e, None, yape("911111111")).await),
        "integraciones_externa_unica"
    );
    for sentencia in [
        "UPDATE integraciones.integraciones SET datos = datos, medios = medios",
        "UPDATE integraciones.integraciones SET secreto_ref = 'x'",
    ] {
        let mut tx = transaccion_de(&pool, empresa_de(&e)).await.unwrap();
        let r = sqlx::query(sentencia).execute(&mut *tx).await;
        assert_eq!(r.is_ok(), sentencia.contains("medios"), "{sentencia}: {r:?}");
    }
}

/// Guarda los ajustes de cobro por la API y devuelve estado y cuerpo.
async fn ajustar(app: &Router, token: Option<&str>, ruta: &str, cuerpo: Value) -> (StatusCode, Value) {
    let (s, v, _) = pedir_como(app, token, Method::PUT, ruta, Some(cuerpo)).await;
    (s, v)
}

/// Un cuerpo válido de ajustes con ese Yape y la versión que se vio.
fn ajustes(celular: &str, version: Value) -> Value {
    json!({
        "yape": {"celular": celular, "titular": "Renaser"},
        "cuentas": [{"banco": "BCP", "moneda": "PEN", "numero": "191-1234567-0-12", "titular": "Renaser"}],
        "medios": ["yape", "transferencia"], "version": version,
    })
}

#[tokio::test]
async fn los_ajustes_de_cobro_piden_sesion_permiso_y_la_marca_propia() {
    // Seguridad: 401, 403 y 404 de los ajustes de cobro
    let Some((app, _)) = app_sin_capturas().await else {
        return;
    };
    let (e, otra) = (equipo(&app).await, equipo(&app).await);
    let base = format!("/v1/empresas/{}", e.empresa);
    for ruta in [
        format!("{base}/cobros"),
        format!("{base}/marcas/{}/cobros", e.marca),
    ] {
        let bueno = ajustes("911111111", Value::Null);
        assert_eq!(
            ajustar(&app, None, &ruta, bueno.clone()).await.0,
            StatusCode::UNAUTHORIZED
        );
        assert_eq!(
            ajustar(&app, Some(&e.atencion), &ruta, bueno.clone()).await.0,
            StatusCode::FORBIDDEN
        );
        assert_eq!(
            ajustar(&app, Some(&otra.admin), &ruta, bueno).await.0,
            StatusCode::NOT_FOUND
        );
        let (s, v, _) = pedir_como(&app, Some(&e.admin), Method::GET, &ruta, None).await;
        assert_eq!(
            (s, v),
            (
                StatusCode::OK,
                json!({"yape": null, "cuentas": [], "medios": [], "version": null})
            )
        );
    }
    let ajena = format!("{base}/marcas/{}/cobros", otra.marca);
    let (s, v) = ajustar(&app, Some(&e.admin), &ajena, ajustes("911111111", Value::Null)).await;
    assert!(
        s.is_client_error(),
        "la marca de otra empresa no se puede usar: {s} {v}"
    );
}

#[tokio::test]
async fn cambiar_a_donde_se_paga_no_pisa_a_otro_y_queda_en_la_auditoria() {
    // Aceptación: 029-R6. Seguridad: queda quién cambió el número al que pagan las personas y cuál era
    let Some((app, pool)) = app_con_capturas().await else {
        return;
    };
    let e = equipo(&app).await;
    let admin = Some(e.admin.as_str());
    let base = format!("/v1/empresas/{}", e.empresa);
    let ruta = format!("{base}/marcas/{}/cobros", e.marca);
    let (s, v) = ajustar(&app, admin, &ruta, ajustes("911111111", Value::Null)).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(v["cuentas"][0]["numero"], "1911234567012");
    let version = v["version"].clone();
    let (s, v) = ajustar(&app, admin, &ruta, ajustes("922222222", version.clone())).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    for vieja in [version, Value::Null] {
        let (s, v) = ajustar(&app, admin, &ruta, ajustes("933333333", vieja)).await;
        assert_eq!(
            (s, &v["error"]["codigo"]),
            (StatusCode::CONFLICT, &json!("cambio_ajeno"))
        );
    }
    let sin_datos = json!({"yape": null, "cuentas": [], "medios": ["yape"], "version": null});
    let (s, _) = ajustar(&app, admin, &format!("{base}/cobros"), sin_datos).await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);

    let (_, pedido) = producto_y_pedido(&app, &pool, &e).await;
    let pagina = enlace(&app, &e, pedido).await;
    let (_, v) = ver(&app, &pagina).await;
    assert_eq!(
        (&v["yape"]["celular"], &v["medios"]),
        (&json!("922222222"), &json!(["yape", "transferencia"]))
    );
    let (s, v, _) = pedir_como(
        &app,
        admin,
        Method::GET,
        &format!("{base}/auditoria?limite=100"),
        None,
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    let cambios: Vec<String> = v["datos"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|a| a["entidad"] == "cobro_directo")
        .map(Value::to_string)
        .collect();
    assert_eq!(cambios.len(), 2, "{v}");
    let con_los_dos = |t: &&String| t.contains("911111111") && t.contains("922222222");
    assert_eq!(
        cambios.iter().filter(con_los_dos).count(),
        1,
        "dice el número de antes y el de ahora: {cambios:?}"
    );
}

/// Sube un QR como `quien` a esa ruta de ajustes, con la versión dada; devuelve estado y cuerpo.
async fn subir_qr(
    app: &Router,
    quien: Option<&str>,
    ruta: &str,
    version: &Value,
    bytes: Vec<u8>,
) -> (StatusCode, Value) {
    let consulta = version
        .as_str()
        .map(|v| format!("?version={v}"))
        .unwrap_or_default();
    let (s, _, cuerpo) = crudo(
        app,
        quien,
        Method::PUT,
        &format!("{ruta}/qr{consulta}"),
        Some("image/png"),
        bytes,
    )
    .await;
    (s, serde_json::from_slice(&cuerpo).unwrap_or(Value::Null))
}

#[tokio::test]
async fn el_qr_de_yape_se_sube_en_los_ajustes_y_solo_se_ve_mientras_se_puede_pagar() {
    // Aceptación: 029-R3. Seguridad: el QR solo lo cambia quien maneja la marca y no queda a la vista de un enlace ya pagado
    let Some((app, pool)) = app_con_capturas().await else {
        return;
    };
    let e = equipo(&app).await;
    let admin = Some(e.admin.as_str());
    let ruta = format!("/v1/empresas/{}/marcas/{}/cobros", e.empresa, e.marca);
    let (s, v) = subir_qr(&app, admin, &ruta, &Value::Null, PNG.to_vec()).await;
    assert_eq!(
        (s, &v["error"]["campo"]),
        (StatusCode::UNPROCESSABLE_ENTITY, &json!("yape")),
        "sin Yape no hay QR"
    );
    let (_, v) = ajustar(&app, admin, &ruta, ajustes("911111111", Value::Null)).await;
    let version = v["version"].clone();
    assert_eq!(
        subir_qr(&app, Some(&e.atencion), &ruta, &version, PNG.to_vec())
            .await
            .0,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        subir_qr(&app, None, &ruta, &version, PNG.to_vec()).await.0,
        StatusCode::UNAUTHORIZED
    );
    let (s, _) = subir_qr(&app, admin, &ruta, &version, b"<svg onload=alert(1)>".to_vec()).await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "solo imágenes de verdad");
    let (s, v) = subir_qr(&app, admin, &ruta, &version, PNG.to_vec()).await;
    assert_eq!((s, &v["yape"]["tiene_qr"]), (StatusCode::OK, &json!(true)), "{v}");
    let (s, _) = subir_qr(&app, admin, &ruta, &version, PNG.to_vec()).await;
    assert_eq!(s, StatusCode::CONFLICT, "con la versión vieja no se pisa");
    let (s, cabeceras, bytes) = crudo(&app, admin, Method::GET, &format!("{ruta}/qr"), None, vec![]).await;
    assert_eq!(
        (s, cabeceras[header::CONTENT_TYPE].to_str().unwrap(), bytes),
        (StatusCode::OK, "image/png", PNG.to_vec())
    );

    let (_, pedido) = producto_y_pedido(&app, &pool, &e).await;
    let pagina = enlace(&app, &e, pedido).await;
    assert_eq!(ver(&app, &pagina).await.1["yape"]["tiene_qr"], json!(true));
    let (s, cabeceras, bytes) = crudo(&app, None, Method::GET, &format!("{pagina}/qr"), None, vec![]).await;
    assert_eq!((s, bytes), (StatusCode::OK, PNG.to_vec()));
    assert_eq!(cabeceras["x-content-type-options"], "nosniff");
    // Pagado el pedido, el QR ya no se muestra.
    assert_eq!(
        subir(&app, &pagina, "medio=yape", PNG.to_vec()).await,
        StatusCode::NO_CONTENT
    );
    let (s, ..) = crudo(&app, None, Method::GET, &format!("{pagina}/qr"), None, vec![]).await;
    assert_eq!(
        s,
        StatusCode::NOT_FOUND,
        "en revisión ya no se muestra a dónde pagar"
    );
    // Cambiar el celular quita el QR del número anterior.
    let (_, v, _) = pedir_como(&app, admin, Method::GET, &ruta, None).await;
    let (_, v) = ajustar(&app, admin, &ruta, ajustes("922222222", v["version"].clone())).await;
    assert_eq!(
        v["yape"]["tiene_qr"],
        json!(false),
        "un QR de otro número mandaría el dinero a otro lado"
    );
}
