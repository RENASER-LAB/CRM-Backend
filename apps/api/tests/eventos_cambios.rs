//! Arreglos de la revisión de la fase 5 (spec 020) con la app completa y PostgreSQL de verdad: cancelar una inscripción con pagos
//! anula su pedido y lo cobrado sale para devolver (aclarado 22, 020-V13); una fecha o inscripción de otro evento es 404; los
//! enlaces que no son `http`/`https` y los textos largos se rechazan; un precio por encima del máximo de ventas es 422, no 500.
//!
//! Necesitan la base de prueba (`TEST_DATABASE_URL` y `TEST_DATABASE_URL_MIGRACIONES`); sin ella se saltan, salvo con
//! `EXIGIR_BD=1` (lo pone `scripts/verificar.sh`).
#![allow(clippy::unwrap_used)]

mod comun;
mod comun_fase5;

use axum::Router;
use axum::http::{Method, StatusCode};
use comun::pedir_como;
use comun_fase5::{Equipo, PNG, app_con_capturas, crudo, equipo};
use kernel::EmpresaId;
use plataforma::bd::transaccion_de;
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

/// Un contacto nuevo de la empresa, sembrado con SQL (los contactos son de otro módulo).
async fn contacto(pool: &PgPool, e: &Equipo, nombre: &str) -> Uuid {
    let empresa = EmpresaId::desde(e.empresa.parse().unwrap());
    let mut tx = transaccion_de(pool, empresa).await.unwrap();
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO contactos.contactos (empresa_id, nombre) VALUES ($1, $2) RETURNING id",
    )
    .bind(empresa.valor())
    .bind(nombre)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    id
}

/// El cuerpo de un evento de S/ 280 con 50 % de separación y 2 cupos, dentro de 30 días, con lo que se cambie.
fn cuerpo_de_evento(e: &Equipo, nombre: &str, cambios: &[(&str, Value)]) -> Value {
    let inicia = time::OffsetDateTime::now_utc() + time::Duration::days(30);
    let mut cuerpo = json!({
        "marca_id": e.marca, "nombre": nombre, "precio_centimos": 28000, "moneda": "PEN", "porcentaje_separacion": 50,
        "fecha": {"inicia_en": inicia.format(&time::format_description::well_known::Rfc3339).unwrap(),
                  "modalidad": "presencial", "lugar": "Lima", "cupos": 2}
    });
    for (k, v) in cambios {
        cuerpo[*k] = v.clone();
    }
    cuerpo
}

/// Gerencia crea el evento; devuelve su respuesta.
async fn crear(app: &Router, e: &Equipo, nombre: &str) -> Value {
    let ruta = format!("/v1/empresas/{}/eventos", e.empresa);
    let (s, ev, _) = pedir_como(
        app,
        Some(&e.gerencia),
        Method::POST,
        &ruta,
        Some(cuerpo_de_evento(e, nombre, &[])),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED, "{ev}");
    ev
}

/// El pedido de un ítem, leído con SQL (la API lo crea dentro de la inscripción y no lo devuelve).
async fn pedido_de(pool: &PgPool, e: &Equipo, item: &str) -> (Uuid, String) {
    let empresa = EmpresaId::desde(e.empresa.parse().unwrap());
    let mut tx = transaccion_de(pool, empresa).await.unwrap();
    let fila: (Uuid, String) = sqlx::query_as(
        "SELECT p.id, p.estado FROM ventas.pedidos p JOIN ventas.pedido_items i ON i.empresa_id = p.empresa_id AND i.pedido_id = p.id
         WHERE i.empresa_id = $1 AND i.id = $2",
    )
    .bind(empresa.valor())
    .bind(item.parse::<Uuid>().unwrap())
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    fila
}

/// Sube una captura de Yape por ese monto al pedido; devuelve el id del pago (por revisar).
async fn captura(app: &Router, e: &Equipo, pedido: Uuid, monto: i64, operacion: &str) -> String {
    let ruta = format!(
        "/v1/empresas/{}/pedidos/{pedido}/pagos?via=yape&monto_centimos={monto}&operacion={operacion}",
        e.empresa
    );
    let (s, _, bytes) = crudo(
        app,
        Some(&e.atencion),
        Method::POST,
        &ruta,
        Some("image/png"),
        PNG.to_vec(),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED, "{}", String::from_utf8_lossy(&bytes));
    let pago: Value = serde_json::from_slice(&bytes).unwrap();
    pago["id"].as_str().unwrap().to_owned()
}

/// Atención decide sobre un pago; devuelve el estado HTTP.
async fn revisar(app: &Router, e: &Equipo, pago: &str, decision: &str) -> StatusCode {
    let ruta = format!("/v1/empresas/{}/pagos/{pago}/revision", e.empresa);
    let (s, _, _) = pedir_como(
        app,
        Some(&e.atencion),
        Method::POST,
        &ruta,
        Some(json!({"decision": decision})),
    )
    .await;
    s
}

#[tokio::test]
async fn cancelar_una_inscripcion_pagada_anula_el_pedido_y_lo_cobrado_sale_para_devolver() {
    // Aceptación: 020-V13
    let Some((app, pool)) = app_con_capturas().await else {
        return;
    };
    let e = equipo(&app).await;
    let base = format!("/v1/empresas/{}", e.empresa);
    let ev = crear(&app, &e, "Taller de liderazgo").await;
    let fecha = ev["fechas"][0]["id"].as_str().unwrap().to_owned();
    let ana = contacto(&pool, &e, "Ana Paredes").await;
    let cuerpo = json!({"fecha_id": fecha, "contacto_id": ana, "acompanantes": 0});
    let (_, ins, _) = pedir_como(
        &app,
        Some(&e.atencion),
        Method::POST,
        &format!("{base}/inscripciones"),
        Some(cuerpo),
    )
    .await;
    let (pedido, _) = pedido_de(&pool, &e, ins["pedido_item_id"].as_str().unwrap()).await;
    let aprobado = captura(&app, &e, pedido, 14_000, "OP-C1").await;
    assert_eq!(revisar(&app, &e, &aprobado, "aprobar").await, StatusCode::OK);
    let pendiente = captura(&app, &e, pedido, 14_000, "OP-C2").await;

    let cancelar = format!("{base}/inscripciones/{}/cancelacion", ins["id"].as_str().unwrap());
    let (s, r, _) = pedir_como(&app, Some(&e.atencion), Method::POST, &cancelar, None).await;
    assert!(s.is_success(), "{s} {r}");
    assert_eq!(
        pedido_de(&pool, &e, ins["pedido_item_id"].as_str().unwrap())
            .await
            .1,
        "anulado",
        "cancelar anula el pedido en la misma transacción"
    );
    assert_eq!(
        revisar(&app, &e, &pendiente, "aprobar").await,
        StatusCode::UNPROCESSABLE_ENTITY,
        "un pago de un pedido anulado no se aprueba"
    );
    assert_eq!(revisar(&app, &e, &pendiente, "rechazar").await, StatusCode::OK);

    let (_, ex, _) = pedir_como(
        &app,
        Some(&e.atencion),
        Method::GET,
        &format!("{base}/pagos/excepciones"),
        None,
    )
    .await;
    let anuladas: Vec<_> = ex["excepciones"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|x| x["tipo"] == "anulado")
        .collect();
    assert_eq!(anuladas.len(), 1, "{ex}");
    assert_eq!(anuladas[0]["pagado_centimos"], 14_000);
    let (_, conf, _) = pedir_como(
        &app,
        Some(&e.atencion),
        Method::GET,
        &format!("{base}/pagos/confirmados"),
        None,
    )
    .await;
    assert_eq!(
        conf["pagos"].as_array().unwrap().len(),
        1,
        "lo pagado sigue a la vista: {conf}"
    );
    let (_, cob, _) = pedir_como(
        &app,
        Some(&e.atencion),
        Method::GET,
        &format!("{base}/cobranza"),
        None,
    )
    .await;
    assert!(
        cob["cobranza"].as_array().unwrap().is_empty(),
        "una cancelada no se cobra: {cob}"
    );

    // Registrar la devolución de todo lo cobrado apaga la alerta.
    let ruta = format!("{base}/pagos/{aprobado}/reembolsos");
    let cuerpo = json!({"monto_centimos": 14_000, "motivo": "Se canceló la inscripción"});
    let (s, r, _) = pedir_como(&app, Some(&e.atencion), Method::POST, &ruta, Some(cuerpo)).await;
    assert_eq!(s, StatusCode::CREATED, "{r}");
    let (_, ex, _) = pedir_como(
        &app,
        Some(&e.atencion),
        Method::GET,
        &format!("{base}/pagos/excepciones"),
        None,
    )
    .await;
    assert!(ex["excepciones"].as_array().unwrap().is_empty(), "{ex}");
}

#[tokio::test]
async fn una_fecha_o_inscripcion_de_otro_evento_no_existe_en_esta_ruta() {
    // Seguridad: el evento de la ruta tiene que ser el de la fecha o la inscripción
    let Some((app, pool)) = app_con_capturas().await else {
        return;
    };
    let e = equipo(&app).await;
    let base = format!("/v1/empresas/{}", e.empresa);
    let uno = crear(&app, &e, "Taller uno").await;
    let dos = crear(&app, &e, "Taller dos").await;
    let p_uno = uno["producto_id"].as_str().unwrap().to_owned();
    let f_dos = dos["fechas"][0]["id"].as_str().unwrap().to_owned();
    let ana = contacto(&pool, &e, "Ana Paredes").await;
    let (_, ins, _) = pedir_como(
        &app,
        Some(&e.atencion),
        Method::POST,
        &format!("{base}/inscripciones"),
        Some(json!({"fecha_id": f_dos, "contacto_id": ana, "acompanantes": 0})),
    )
    .await;
    let fecha = json!({"inicia_en": "2030-01-10T15:00:00Z", "modalidad": "presencial", "cupos": 5});
    let casos = [
        (
            &e.gerencia,
            Method::PATCH,
            format!("{base}/eventos/{p_uno}/fechas/{f_dos}"),
            fecha,
        ),
        (
            &e.atencion,
            Method::POST,
            format!("{base}/eventos/{p_uno}/lista-espera"),
            json!({"fecha_id": f_dos, "contacto_id": ana}),
        ),
        (
            &e.atencion,
            Method::POST,
            format!("{base}/eventos/{p_uno}/lista-espera/ofrecer"),
            json!({"fecha_id": f_dos}),
        ),
    ];
    for (token, metodo, ruta, cuerpo) in casos {
        let (s, r, _) = pedir_como(&app, Some(token), metodo.clone(), &ruta, Some(cuerpo)).await;
        assert_eq!(s, StatusCode::NOT_FOUND, "{metodo} {ruta}: {r}");
    }
    let (s, r, _) = pedir_como(
        &app,
        Some(&e.atencion),
        Method::POST,
        &format!("{base}/eventos/{p_uno}/grupo"),
        Some(json!({"inscripciones": [ins["id"]]})),
    )
    .await;
    assert!(
        s == StatusCode::NOT_FOUND || r["agregadas"] == 0,
        "una inscripción de otro evento no entra a este grupo: {s} {r}"
    );
}

#[tokio::test]
async fn enlaces_que_no_son_web_textos_largos_y_precios_fuera_de_rango_se_rechazan() {
    // Seguridad: entradas no confiables de eventos (enlaces, textos y montos)
    let Some((app, _)) = app_con_capturas().await else {
        return;
    };
    let e = equipo(&app).await;
    let ruta = format!("/v1/empresas/{}/eventos", e.empresa);
    let largo = "a".repeat(201);
    let malos: Vec<Value> = vec![
        cuerpo_de_evento(&e, "X", &[("enlace_grupo", json!("javascript:alert(1)"))]),
        cuerpo_de_evento(&e, "X", &[("dirige", json!(largo))]),
        cuerpo_de_evento(&e, "X", &[("precio_centimos", json!(1_000_000_000_000_i64))]),
        cuerpo_de_evento(&e, "X", &[("precio_centimos", json!(i64::MAX))]),
        {
            let mut c = cuerpo_de_evento(&e, "X", &[]);
            c["fecha"]["enlace"] = json!("data:text/html,hola");
            c
        },
        {
            let mut c = cuerpo_de_evento(&e, "X", &[]);
            c["fecha"]["lugar"] = json!(largo);
            c
        },
    ];
    for cuerpo in malos {
        let (s, r, _) = pedir_como(&app, Some(&e.gerencia), Method::POST, &ruta, Some(cuerpo.clone())).await;
        assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{cuerpo} → {r}");
    }
    let bueno = cuerpo_de_evento(
        &e,
        "Bien",
        &[("enlace_grupo", json!("https://chat.whatsapp.com/abc"))],
    );
    let (s, r, _) = pedir_como(&app, Some(&e.gerencia), Method::POST, &ruta, Some(bueno)).await;
    assert_eq!(s, StatusCode::CREATED, "{r}");
}

#[tokio::test]
async fn la_auditoria_de_la_empresa_junta_la_de_ventas_y_la_de_eventos() {
    // Aceptación: 013-R10
    let Some((app, pool)) = app_con_capturas().await else {
        return;
    };
    let e = equipo(&app).await;
    let base = format!("/v1/empresas/{}", e.empresa);
    let ev = crear(&app, &e, "Taller auditado").await;
    let fecha = ev["fechas"][0]["id"].as_str().unwrap().to_owned();
    let ana = contacto(&pool, &e, "Ana Paredes").await;
    let cuerpo = json!({"fecha_id": fecha, "contacto_id": ana, "acompanantes": 0});
    let (s, _, _) = pedir_como(
        &app,
        Some(&e.atencion),
        Method::POST,
        &format!("{base}/inscripciones"),
        Some(cuerpo),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED);
    let (s, a, _) = comun::pedir(&app, Method::GET, &format!("{base}/auditoria?limite=100"), None).await;
    assert_eq!(s, StatusCode::OK, "{a}");
    let entidades: std::collections::BTreeSet<_> = a["datos"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["entidad"].as_str().unwrap())
        .collect();
    for propia in ["producto", "pedido", "evento", "inscripcion"] {
        assert!(entidades.contains(propia), "falta «{propia}» en {entidades:?}");
    }
}

#[tokio::test]
async fn las_capturas_por_revisar_salen_con_su_moneda_y_la_inscripcion_con_su_pedido() {
    // Aceptación: 020-H2
    let Some((app, pool)) = app_con_capturas().await else {
        return;
    };
    let e = equipo(&app).await;
    let base = format!("/v1/empresas/{}", e.empresa);
    let ev = crear(&app, &e, "Taller por revisar").await;
    let producto = ev["producto_id"].as_str().unwrap().to_owned();
    let fecha = ev["fechas"][0]["id"].as_str().unwrap().to_owned();
    let ana = contacto(&pool, &e, "Ana Paredes").await;
    let cuerpo = json!({"fecha_id": fecha, "contacto_id": ana, "acompanantes": 0});
    let (_, ins, _) = pedir_como(
        &app,
        Some(&e.atencion),
        Method::POST,
        &format!("{base}/inscripciones"),
        Some(cuerpo),
    )
    .await;
    let (pedido, _) = pedido_de(&pool, &e, ins["pedido_item_id"].as_str().unwrap()).await;
    let pago = captura(&app, &e, pedido, 14_000, "OP-R1").await;

    let (s, lista, _) = pedir_como(
        &app,
        Some(&e.atencion),
        Method::GET,
        &format!("{base}/pagos/por-revisar"),
        None,
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{lista}");
    let pagos = lista["pagos"].as_array().unwrap();
    assert_eq!(pagos.len(), 1, "{lista}");
    assert_eq!(
        (
            pagos[0]["pago_id"].as_str(),
            pagos[0]["moneda"].as_str(),
            pagos[0]["monto_centimos"].as_i64()
        ),
        (Some(pago.as_str()), Some("PEN"), Some(14_000))
    );
    assert_eq!(pagos[0]["inscripcion"]["pedido_id"], pedido.to_string());
    assert_eq!(pagos[0]["inscripcion"]["cobro"]["moneda"], "PEN");
    assert_eq!(pagos[0]["evento"]["producto_id"], producto);
    let (_, conf, _) = pedir_como(
        &app,
        Some(&e.atencion),
        Method::GET,
        &format!("{base}/pagos/confirmados"),
        None,
    )
    .await;
    assert!(
        conf["pagos"].as_array().unwrap().is_empty(),
        "aún no se valida: {conf}"
    );

    assert_eq!(revisar(&app, &e, &pago, "aprobar").await, StatusCode::OK);
    let (_, lista, _) = pedir_como(
        &app,
        Some(&e.atencion),
        Method::GET,
        &format!("{base}/pagos/por-revisar"),
        None,
    )
    .await;
    assert!(
        lista["pagos"].as_array().unwrap().is_empty(),
        "validado, ya no está por revisar: {lista}"
    );
    let (_, conf, _) = pedir_como(
        &app,
        Some(&e.atencion),
        Method::GET,
        &format!("{base}/pagos/confirmados"),
        None,
    )
    .await;
    assert_eq!(conf["pagos"][0]["moneda"], "PEN", "{conf}");
    let (_, inscritos, _) = pedir_como(
        &app,
        Some(&e.atencion),
        Method::GET,
        &format!("{base}/eventos/{producto}/inscripciones"),
        None,
    )
    .await;
    assert_eq!(
        inscritos["inscripciones"][0]["pedido_id"],
        pedido.to_string(),
        "{inscritos}"
    );
}

#[tokio::test]
async fn la_devolucion_de_quien_cancelo_espera_en_la_lista_hasta_que_otra_persona_la_aprueba() {
    // Aceptación: 020-V16
    // Seguridad: quien solo registra devoluciones no ve la lista de las que esperan
    let Some((app, pool)) = app_con_capturas().await else {
        return;
    };
    let e = equipo(&app).await;
    let base = format!("/v1/empresas/{}", e.empresa);
    let ver = |token: String| {
        let (app, ruta) = (app.clone(), format!("{base}/reembolsos/por-aprobar"));
        async move { pedir_como(&app, Some(&token), Method::GET, &ruta, None).await }
    };
    let (s, r, _) = ver(e.gerencia.clone()).await;
    assert_eq!((s, r), (StatusCode::OK, json!({"reembolsos": []})));
    let ev = crear(&app, &e, "Taller con cancelación").await;
    let ana = contacto(&pool, &e, "Ana Paredes").await;
    let cuerpo = json!({"fecha_id": ev["fechas"][0]["id"], "contacto_id": ana, "acompanantes": 0});
    let (_, ins, _) = pedir_como(
        &app,
        Some(&e.atencion),
        Method::POST,
        &format!("{base}/inscripciones"),
        Some(cuerpo),
    )
    .await;
    let (pedido, _) = pedido_de(&pool, &e, ins["pedido_item_id"].as_str().unwrap()).await;
    let pago = captura(&app, &e, pedido, 28_000, "OP-V16").await;
    assert_eq!(revisar(&app, &e, &pago, "aprobar").await, StatusCode::OK);
    let cancelar = format!("{base}/inscripciones/{}/cancelacion", ins["id"].as_str().unwrap());
    let (s, r, _) = pedir_como(&app, Some(&e.atencion), Method::POST, &cancelar, None).await;
    assert_eq!(s, StatusCode::NO_CONTENT, "{r}");
    let (s, r, _) = pedir_como(
        &app,
        Some(&e.atencion),
        Method::POST,
        &format!("{base}/pagos/{pago}/reembolsos"),
        Some(json!({"monto_centimos": 28_000, "motivo": "Canceló su inscripción"})),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED, "{r}");
    let reembolso = r["id"].clone();

    let (s, _, _) = ver(e.atencion.clone()).await;
    assert_eq!(s, StatusCode::FORBIDDEN, "Atención no decide devoluciones");
    let (s, lista, _) = ver(e.gerencia.clone()).await;
    assert_eq!(s, StatusCode::OK, "{lista}");
    assert_eq!(lista["reembolsos"].as_array().unwrap().len(), 1, "{lista}");
    let (_, yo, _) = pedir_como(&app, Some(&e.atencion), Method::GET, "/v1/yo", None).await;
    let r = &lista["reembolsos"][0];
    assert!(r["solicitado_en"].is_string(), "{r}");
    let mut sin_hora = r.clone();
    sin_hora.as_object_mut().unwrap().remove("solicitado_en");
    assert_eq!(
        sin_hora,
        json!({
            "id": reembolso, "pago_id": pago, "monto_centimos": 28_000, "moneda": "PEN", "motivo": "Canceló su inscripción",
            "solicitado_por": yo["usuario_id"],
            "contacto": {"id": ana, "nombre": "Ana Paredes", "dni": null, "telefono": null},
            "evento": {"producto_id": ev["producto_id"], "nombre": "Taller con cancelación"}
        })
    );

    let aprobar = format!("{base}/reembolsos/{}/aprobacion", reembolso.as_str().unwrap());
    let (s, r, _) = pedir_como(&app, Some(&e.gerencia), Method::POST, &aprobar, None).await;
    assert_eq!(s, StatusCode::OK, "{r}");
    let (_, lista, _) = ver(e.gerencia.clone()).await;
    assert_eq!(lista, json!({"reembolsos": []}), "aprobada, ya no espera");
}

#[tokio::test]
async fn una_devolucion_pendiente_se_rechaza_con_motivo_y_libera_su_monto() {
    // Aceptación: 020-V14
    // Seguridad: rechaza solo quien puede aprobar y nunca quien la registró
    let Some((app, pool)) = app_con_capturas().await else {
        return;
    };
    let e = equipo(&app).await;
    let base = format!("/v1/empresas/{}", e.empresa);
    let ev = crear(&app, &e, "Taller con devolución").await;
    let fecha = ev["fechas"][0]["id"].as_str().unwrap().to_owned();
    let ana = contacto(&pool, &e, "Ana Paredes").await;
    let cuerpo = json!({"fecha_id": fecha, "contacto_id": ana, "acompanantes": 0});
    let (_, ins, _) = pedir_como(
        &app,
        Some(&e.atencion),
        Method::POST,
        &format!("{base}/inscripciones"),
        Some(cuerpo),
    )
    .await;
    let (pedido, _) = pedido_de(&pool, &e, ins["pedido_item_id"].as_str().unwrap()).await;
    let pago = captura(&app, &e, pedido, 14_000, "OP-D1").await;
    assert_eq!(revisar(&app, &e, &pago, "aprobar").await, StatusCode::OK);
    let pedir_devolucion = |token: String| {
        let (app, ruta) = (app.clone(), format!("{base}/pagos/{pago}/reembolsos"));
        async move {
            let cuerpo = json!({"monto_centimos": 14_000, "motivo": "Pagó dos veces"});
            pedir_como(&app, Some(&token), Method::POST, &ruta, Some(cuerpo)).await
        }
    };
    let (s, r, _) = pedir_devolucion(e.admin.clone()).await;
    assert_eq!(s, StatusCode::CREATED, "{r}");
    let reembolso = r["id"].as_str().unwrap().to_owned();
    let (s, _, _) = pedir_devolucion(e.atencion.clone()).await;
    assert_eq!(s, StatusCode::CONFLICT, "pendiente, reserva todo el pago");

    let rechazo = format!("{base}/reembolsos/{reembolso}/rechazo");
    let motivo = Some(json!({"motivo": "No pagó dos veces"}));
    let (s, _, _) = pedir_como(&app, Some(&e.atencion), Method::POST, &rechazo, motivo.clone()).await;
    assert_eq!(s, StatusCode::FORBIDDEN, "Atención no rechaza devoluciones");
    let (s, r, _) = pedir_como(&app, Some(&e.admin), Method::POST, &rechazo, motivo.clone()).await;
    assert_eq!(
        (s, r["error"]["codigo"].clone()),
        (StatusCode::FORBIDDEN, json!("aprobador_es_solicitante")),
        "quien la registró no la rechaza, tampoco el Administrador"
    );
    let (s, r, _) = pedir_como(
        &app,
        Some(&e.gerencia),
        Method::POST,
        &rechazo,
        Some(json!({"motivo": "  "})),
    )
    .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "sin motivo: {r}");
    let (s, r, _) = pedir_como(&app, Some(&e.gerencia), Method::POST, &rechazo, motivo.clone()).await;
    assert_eq!(
        (s, r["rechazado"].clone(), r["aprobado"].clone()),
        (StatusCode::OK, json!(true), json!(false)),
        "{r}"
    );
    let (s, r, _) = pedir_como(&app, Some(&e.gerencia), Method::POST, &rechazo, motivo).await;
    assert_eq!(
        (s, r["error"]["codigo"].clone()),
        (StatusCode::CONFLICT, json!("reembolso_ya_rechazado"))
    );
    let aprobar = format!("{base}/reembolsos/{reembolso}/aprobacion");
    let (s, _, _) = pedir_como(&app, Some(&e.gerencia), Method::POST, &aprobar, None).await;
    assert_eq!(s, StatusCode::CONFLICT, "una rechazada no se aprueba");
    // Su monto quedó libre.
    let (s, r, _) = pedir_devolucion(e.atencion.clone()).await;
    assert_eq!(s, StatusCode::CREATED, "{r}");
    let (_, a, _) = comun::pedir(&app, Method::GET, &format!("{base}/auditoria?limite=100"), None).await;
    let rechazos: Vec<_> = a["datos"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|f| f["entidad"] == "reembolso" && f["accion"] == "rechazar")
        .collect();
    assert_eq!(rechazos.len(), 1, "{a}");
    assert_eq!(
        rechazos[0]["cambios"]["despues"]["motivo_rechazo"],
        "No pagó dos veces"
    );
}

/// Inscribe a alguien en un evento de pago nuevo; devuelve su inscripción.
async fn inscrita(app: &Router, pool: &PgPool, e: &Equipo, nombre: &str) -> Value {
    let ev = crear(app, e, nombre).await;
    let persona = contacto(pool, e, "Elena Paz").await;
    let cuerpo = json!({"fecha_id": ev["fechas"][0]["id"], "contacto_id": persona, "acompanantes": 0});
    let ruta = format!("/v1/empresas/{}/inscripciones", e.empresa);
    let (s, ins, _) = pedir_como(app, Some(&e.atencion), Method::POST, &ruta, Some(cuerpo)).await;
    assert_eq!(s, StatusCode::CREATED, "{ins}");
    ins
}

/// Cómo quedó la inscripción: su estado, si llegó, el estado de su pedido y cuántas veces se auditaron ella y su pedido.
async fn como_quedo(pool: &PgPool, e: &Equipo, ins: &Value) -> (String, bool, String, i64) {
    let empresa = EmpresaId::desde(e.empresa.parse().unwrap());
    let id: Uuid = ins["id"].as_str().unwrap().parse().unwrap();
    let (pedido_id, pedido) = pedido_de(pool, e, ins["pedido_item_id"].as_str().unwrap()).await;
    let mut tx = transaccion_de(pool, empresa).await.unwrap();
    let (estado, llego): (String, bool) = sqlx::query_as(
        "SELECT estado, llegada_en IS NOT NULL FROM eventos.inscripciones WHERE empresa_id = $1 AND id = $2",
    )
    .bind(empresa.valor())
    .bind(id)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    let cambios: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM eventos.auditoria WHERE empresa_id = $1 AND entidad_id = $2",
    )
    .bind(empresa.valor())
    .bind(id)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    let del_pedido: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM ventas.auditoria WHERE empresa_id = $1 AND entidad_id = $2")
            .bind(empresa.valor())
            .bind(pedido_id)
            .fetch_one(&mut *tx)
            .await
            .unwrap();
    assert!(del_pedido > 0, "crear el pedido queda auditado");
    tx.commit().await.unwrap();
    (estado, llego, pedido, cambios + del_pedido)
}

#[tokio::test]
async fn a_quien_ya_llego_no_se_le_cancela_hasta_deshacer_su_llegada() {
    // Aceptación: 020-E14
    let Some((app, pool)) = app_con_capturas().await else {
        return;
    };
    let e = equipo(&app).await;
    let ins = inscrita(&app, &pool, &e, "Taller con llegada").await;
    let ruta = format!(
        "/v1/empresas/{}/inscripciones/{}",
        e.empresa,
        ins["id"].as_str().unwrap()
    );
    let (llegada, cancelacion) = (format!("{ruta}/llegada"), format!("{ruta}/cancelacion"));
    let (s, r, _) = pedir_como(&app, Some(&e.atencion), Method::POST, &llegada, None).await;
    assert_eq!(s, StatusCode::OK, "{r}");
    let antes = como_quedo(&pool, &e, &ins).await;
    assert!(antes.1 && antes.3 > 0, "llegó y quedó auditado: {antes:?}");

    let (s, r, _) = pedir_como(&app, Some(&e.atencion), Method::POST, &cancelacion, None).await;
    assert_eq!(
        (s, &r["error"]["codigo"]),
        (StatusCode::CONFLICT, &json!("ya_ingreso")),
        "{r}"
    );
    assert_eq!(
        como_quedo(&pool, &e, &ins).await,
        antes,
        "ni la inscripción, ni su pedido, ni la auditoría"
    );

    let (s, r, _) = pedir_como(&app, Some(&e.atencion), Method::DELETE, &llegada, None).await;
    assert_eq!(s, StatusCode::NO_CONTENT, "{r}");
    let (s, r, _) = pedir_como(&app, Some(&e.atencion), Method::POST, &cancelacion, None).await;
    assert_eq!(s, StatusCode::NO_CONTENT, "{r}");
    let (estado, llego, pedido, _) = como_quedo(&pool, &e, &ins).await;
    assert_eq!(
        (estado.as_str(), llego, pedido.as_str()),
        ("cancelada", false, "anulado")
    );
}

/// Hace `cambio` en la fila con la transacción abierta, manda el pedido, espera a que quede detenido por esa fila y recién confirma:
/// así el pedido siempre leyó lo de antes y pierde la carrera. Devuelve lo que respondió.
async fn cruzar(
    app: &Router,
    pool: &PgPool,
    e: &Equipo,
    ins: &Value,
    cambio: &str,
    ruta: &str,
) -> (StatusCode, Value) {
    let empresa = EmpresaId::desde(e.empresa.parse().unwrap());
    let mut tx = transaccion_de(pool, empresa).await.unwrap();
    let sql = format!("UPDATE eventos.inscripciones SET {cambio} WHERE empresa_id = $1 AND id = $2");
    sqlx::query(sqlx::AssertSqlSafe(sql))
        .bind(empresa.valor())
        .bind(ins["id"].as_str().unwrap().parse::<Uuid>().unwrap())
        .execute(&mut *tx)
        .await
        .unwrap();
    let mia: i32 = sqlx::query_scalar("SELECT pg_backend_pid()")
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    let confirmar = async {
        let mut detenidos: i64 = 0;
        for _ in 0..200 {
            detenidos = sqlx::query_scalar(
                "SELECT COUNT(*) FROM pg_stat_activity WHERE $1 = ANY(pg_blocking_pids(pid))",
            )
            .bind(mia)
            .fetch_one(pool)
            .await
            .unwrap();
            if detenidos > 0 {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(25)).await;
        }
        assert!(
            detenidos > 0,
            "el pedido nunca esperó la fila: la carrera no se probó"
        );
        tx.commit().await.unwrap();
    };
    let ((s, r, _), ()) = tokio::join!(
        pedir_como(app, Some(&e.atencion), Method::POST, ruta, None),
        confirmar
    );
    (s, r)
}

#[tokio::test]
async fn si_la_llegada_y_la_cancelacion_se_cruzan_gana_una_sola() {
    // Aceptación: 020-E14
    let Some((app, pool)) = app_con_capturas().await else {
        return;
    };
    let e = equipo(&app).await;
    let base = format!("/v1/empresas/{}/inscripciones", e.empresa);

    let ins = inscrita(&app, &pool, &e, "Taller cruzado A").await;
    let antes = como_quedo(&pool, &e, &ins).await;
    let ruta = format!("{base}/{}/cancelacion", ins["id"].as_str().unwrap());
    let (s, r) = cruzar(&app, &pool, &e, &ins, "llegada_en = now()", &ruta).await;
    assert_eq!(
        (s, &r["error"]["codigo"]),
        (StatusCode::CONFLICT, &json!("ya_ingreso")),
        "{r}"
    );
    let ahora = como_quedo(&pool, &e, &ins).await;
    assert_eq!(
        ahora,
        (antes.0, true, antes.2, antes.3),
        "sigue inscrita, con su llegada y su pedido"
    );

    let ins = inscrita(&app, &pool, &e, "Taller cruzado B").await;
    let ruta = format!("{base}/{}/llegada", ins["id"].as_str().unwrap());
    let (s, r) = cruzar(&app, &pool, &e, &ins, "estado = 'cancelada'", &ruta).await;
    assert_eq!(
        (s, &r["error"]["codigo"]),
        (StatusCode::CONFLICT, &json!("conflicto")),
        "{r}"
    );
    let (estado, llego, ..) = como_quedo(&pool, &e, &ins).await;
    assert_eq!(
        (estado.as_str(), llego),
        ("cancelada", false),
        "cancelada, no ingresa"
    );
}

#[tokio::test]
async fn el_pedido_de_quien_ya_llego_no_se_anula_hasta_deshacer_su_llegada() {
    // Aceptación: 020-E15
    let Some((app, pool)) = app_con_capturas().await else {
        return;
    };
    let e = equipo(&app).await;
    let base = format!("/v1/empresas/{}", e.empresa);
    let ins = inscrita(&app, &pool, &e, "Taller por anular").await;
    let llegada = format!("{base}/inscripciones/{}/llegada", ins["id"].as_str().unwrap());
    let (pedido, _) = pedido_de(&pool, &e, ins["pedido_item_id"].as_str().unwrap()).await;
    let anulacion = format!("{base}/pedidos/{pedido}/anulacion");

    // La llegada se marca mientras se anula: gana una sola y no queda nada a medias.
    let antes = como_quedo(&pool, &e, &ins).await;
    let (s, r) = cruzar(&app, &pool, &e, &ins, "llegada_en = now()", &anulacion).await;
    assert_eq!(
        (s, &r["error"]["codigo"]),
        (StatusCode::CONFLICT, &json!("ya_ingreso")),
        "{r}"
    );
    let con_llegada = (antes.0, true, antes.2, antes.3);
    assert_eq!(como_quedo(&pool, &e, &ins).await, con_llegada);

    // Con la llegada ya marcada, lo mismo.
    let (s, r, _) = pedir_como(&app, Some(&e.atencion), Method::POST, &anulacion, None).await;
    assert_eq!(
        (s, &r["error"]["codigo"]),
        (StatusCode::CONFLICT, &json!("ya_ingreso")),
        "{r}"
    );
    assert_eq!(como_quedo(&pool, &e, &ins).await, con_llegada);

    let (s, r, _) = pedir_como(&app, Some(&e.atencion), Method::DELETE, &llegada, None).await;
    assert_eq!(s, StatusCode::NO_CONTENT, "{r}");
    let (s, r, _) = pedir_como(&app, Some(&e.atencion), Method::POST, &anulacion, None).await;
    assert_eq!(s, StatusCode::NO_CONTENT, "{r}");
    let (estado, llego, pedido, _) = como_quedo(&pool, &e, &ins).await;
    assert_eq!(
        (estado.as_str(), llego, pedido.as_str()),
        ("cancelada", false, "anulado")
    );
}
