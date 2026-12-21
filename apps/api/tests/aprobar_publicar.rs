//! Aceptación de aprobar y publicar (spec 023) por HTTP real: la aplicación completa contra PostgreSQL 18 de prueba y un Keycloak
//! de mentira (`comun`), con el publicador sobre el simulador (nunca la red real). Cada prueba lleva el id del requisito que cubre;
//! las de seguridad, su marca.
//!
//! Necesitan `TEST_DATABASE_URL` y `TEST_DATABASE_URL_MIGRACIONES`. Sin ellas se saltan, salvo con `EXIGIR_BD=1`.
#![allow(clippy::unwrap_used)]

mod comun;
mod comun_pub;

use axum::Router;
use axum::http::{Method, StatusCode};
use comun::{agregar, app, correo, pedir_como, rol};
use comun_pub::{Escenario, escenario, pedir_con_id};
use plataforma::bd::transaccion_de;
use plataforma::config::{ModoPublicar, Publicar};
use serde_json::{Value, json};
use sqlx::PgPool;
use std::time::Duration;
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;
use uuid::Uuid;

/// El publicador toma lo vencido de todas las empresas de la base: las pruebas que lo corren van de a una.
static TURNO_DEL_PUBLICADOR: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// La empresa del escenario con una persona de Coordinación de marketing y una cuenta de Instagram de la marca.
#[derive(Clone)]
struct Salida {
    e: Escenario,
    coordinacion: String,
    canal: String,
    /// La cuenta del canal en la red: a ella se le provocan fallos en el simulador.
    cuenta: String,
}

/// Prepara la marca y el canal conectado que usan los pedidos de salida.
async fn salida(app: &Router) -> Salida {
    let e = escenario(app).await;
    let c = correo("coordinacion");
    agregar(app, &e.empresa, &c, "Coordinación de marketing").await;
    let cuenta = format!("ig-{}", Uuid::new_v4().simple());
    let cuerpo = json!({"plataforma": "instagram", "nombre": "Escuela en Instagram", "id_externo": cuenta, "marca_id": e.marca});
    let (s, canal, _) = pedir_como(
        app,
        Some(&e.admin),
        Method::POST,
        &format!("/v1/empresas/{}/canales", e.empresa),
        Some(cuerpo),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED, "{canal}");
    Salida {
        coordinacion: format!("persona:{c}"),
        canal: canal["id"].as_str().unwrap().to_owned(),
        cuenta,
        e,
    }
}

/// Una publicación por aprobar (carrusel de 3 láminas con imagen) de la marca del escenario.
async fn por_aprobar(pool: &PgPool, e: &Escenario) -> Uuid {
    comun_pub::por_aprobar(
        pool,
        e.empresa_id(),
        e.marca_id(),
        e.marketing_id.parse().unwrap(),
        3,
    )
    .await
}

/// Un pedido con ese token; devuelve estado y cuerpo.
async fn como(
    app: &Router,
    token: &str,
    metodo: Method,
    ruta: &str,
    cuerpo: Option<Value>,
) -> (StatusCode, Value) {
    let (s, v, _) = pedir_como(app, Some(token), metodo, ruta, cuerpo).await;
    (s, v)
}

/// Una hora en RFC 3339 dentro de `minutos` desde ahora.
fn en(minutos: i64) -> String {
    (OffsetDateTime::now_utc() + time::Duration::minutes(minutos))
        .format(&Rfc3339)
        .unwrap()
}

/// Fija el destino de Instagram en el feed a esa hora, como Marketing.
async fn fijar(app: &Router, s: &Salida, p: Uuid, hora: Option<&str>) -> (StatusCode, Value) {
    let mut cuerpo = json!({"destinos": [{"canal_id": s.canal, "ubicacion": "feed"}]});
    if let Some(hora) = hora {
        cuerpo["programada_para"] = json!(hora);
    }
    como(
        app,
        &s.e.marketing,
        Method::PUT,
        &s.e.ruta(&format!("/{p}/destinos")),
        Some(cuerpo),
    )
    .await
}

/// La salida de la publicación, como Marketing.
async fn ver_salida(app: &Router, s: &Salida, p: Uuid) -> Value {
    let (st, v) = como(
        app,
        &s.e.marketing,
        Method::GET,
        &s.e.ruta(&format!("/{p}/salida")),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{v}");
    v
}

/// Cuántas filas de `tabla` tiene la empresa, leídas como `crm_app` con la empresa fijada.
async fn filas(pool: &PgPool, e: &Escenario, tabla: &str) -> i64 {
    let mut tx = transaccion_de(pool, e.empresa_id()).await.unwrap();
    sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "SELECT count(*) FROM publicaciones.{tabla} WHERE empresa_id = $1"
    )))
    .bind(e.empresa_id().valor())
    .fetch_one(&mut *tx)
    .await
    .unwrap()
}

/// El publicador del servicio sobre el simulador, con los fallos provocados dados.
fn publicador(pool: &PgPool, fallas: &str) -> crm_api::PublicadorDelSistema {
    let config = crm_api::config_salidas(&Publicar {
        modo: ModoPublicar::Simulado,
        intervalo: Duration::from_millis(10),
        por_vuelta: 5,
        arriendo: Duration::from_secs(60),
        max_intentos: 3,
        espera_verificar: Duration::ZERO,
        tiempo_red: Duration::from_secs(5),
        fallas_simuladas: fallas.into(),
    })
    .unwrap();
    crm_api::publicador(pool, &config)
}

/// Publica hasta que el destino deje de estar programado (lo que toma antes es de otras pruebas o de corridas viejas).
async fn publicar_hasta(
    app: &Router,
    s: &Salida,
    p: Uuid,
    publicador: &crm_api::PublicadorDelSistema,
) -> Value {
    for _ in 0..500 {
        let v = ver_salida(app, s, p).await;
        if v["destinos"][0]["estado"] != "programada" {
            return v;
        }
        if publicador.publicar_siguiente().await.unwrap()
            == publicaciones_application::use_cases::ResultadoPublicar::SinTrabajo
        {
            return ver_salida(app, s, p).await;
        }
    }
    ver_salida(app, s, p).await
}

// Aceptación: 023-R2, 023-R10, 023-R18
#[tokio::test]
async fn marketing_fija_destinos_y_coordinacion_aprueba_con_su_hora_en_la_zona_de_la_empresa() {
    let Some((app, pool)) = app().await else { return };
    let s = salida(&app).await;
    let p = por_aprobar(&pool, &s.e).await;
    let (st, v) = fijar(&app, &s, p, Some("2030-01-15T10:00:00-05:00")).await;
    assert_eq!(st, StatusCode::OK, "{v}");
    assert_eq!(v["destinos"][0]["estado"], "programada");
    let (st, v) = como(
        &app,
        &s.coordinacion,
        Method::POST,
        &s.e.ruta(&format!("/{p}/aprobar")),
        Some(json!({})),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{v}");
    assert_eq!(v["estado"], "aprobada");
    let vista = ver_salida(&app, &s, p).await;
    assert_eq!(vista["revisiones"][0]["decision"], "aprobada");
    assert_eq!(
        vista["destinos"][0]["programada_para"], "2030-01-15T15:00:00Z",
        "se guarda en UTC"
    );
    assert_eq!(
        vista["destinos"][0]["programada_local"], "2030-01-15T10:00",
        "y se muestra en Lima"
    );
    assert_eq!(vista["zona_horaria"], "America/Lima");
}

// Aceptación: 023-R5, 023-R18
#[tokio::test]
async fn sin_destinos_o_con_hora_pasada_no_se_aprueba_y_se_dice_que_falta() {
    let Some((app, pool)) = app().await else { return };
    let s = salida(&app).await;
    let p = por_aprobar(&pool, &s.e).await;
    let (st, v) = como(
        &app,
        &s.coordinacion,
        Method::POST,
        &s.e.ruta(&format!("/{p}/aprobar")),
        Some(json!({})),
    )
    .await;
    assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY, "{v}");
    assert_eq!(v["error"]["codigo"], "no_puede_salir");
    assert!(
        v["error"]["mensaje"]
            .as_str()
            .unwrap()
            .contains("Elige al menos una cuenta.")
    );
    let (st, v) = fijar(&app, &s, p, Some(&en(-60))).await;
    assert_eq!(
        (st, v["error"]["mensaje"].as_str()),
        (
            StatusCode::UNPROCESSABLE_ENTITY,
            Some("Elige una fecha que no haya pasado.")
        )
    );
    let (st, _) = como(
        &app,
        &s.e.marketing,
        Method::PUT,
        &s.e.ruta(&format!("/{p}/destinos")),
        Some(json!({"destinos": [{"canal_id": s.canal, "ubicacion": "reel"}]})),
    )
    .await;
    assert_eq!(
        st,
        StatusCode::UNPROCESSABLE_ENTITY,
        "reel no vale en Instagram en esta fase"
    );
}

// Aceptación: 023-R1, 023-R4
#[tokio::test]
async fn dos_decisiones_a_la_vez_gana_una_y_despues_es_409() {
    let Some((app, pool)) = app().await else { return };
    let s = salida(&app).await;
    let p = por_aprobar(&pool, &s.e).await;
    fijar(&app, &s, p, Some(&en(30))).await;
    let ruta_aprobar = s.e.ruta(&format!("/{p}/aprobar"));
    let ruta_devolver = s.e.ruta(&format!("/{p}/devolver"));
    let aprobar = como(
        &app,
        &s.coordinacion,
        Method::POST,
        &ruta_aprobar,
        Some(json!({})),
    );
    let devolver = como(
        &app,
        &s.coordinacion,
        Method::POST,
        &ruta_devolver,
        Some(json!({"nota": "Cambia la foto"})),
    );
    let ((a, _), (d, _)) = tokio::join!(aprobar, devolver);
    assert_eq!(
        [a, d].iter().filter(|x| **x == StatusCode::OK).count(),
        1,
        "{a} {d}"
    );
    assert!([a, d].contains(&StatusCode::CONFLICT));
    assert_eq!(
        filas(&pool, &s.e, "publicacion_revisiones").await,
        1,
        "una sola revisión del envío"
    );
    let (st, v) = como(
        &app,
        &s.coordinacion,
        Method::POST,
        &s.e.ruta(&format!("/{p}/aprobar")),
        Some(json!({})),
    )
    .await;
    assert_eq!(
        (st, v["error"]["codigo"].as_str()),
        (StatusCode::CONFLICT, Some("estado_no_lo_permite"))
    );
}

// Aceptación: 023-R3
#[tokio::test]
async fn devolver_exige_una_nota_y_cancela_los_destinos() {
    let Some((app, pool)) = app().await else { return };
    let s = salida(&app).await;
    let p = por_aprobar(&pool, &s.e).await;
    fijar(&app, &s, p, Some(&en(30))).await;
    let ruta = s.e.ruta(&format!("/{p}/devolver"));
    let (st, v) = como(
        &app,
        &s.coordinacion,
        Method::POST,
        &ruta,
        Some(json!({"nota": "   "})),
    )
    .await;
    assert_eq!(
        (st, v["error"]["campo"].as_str()),
        (StatusCode::UNPROCESSABLE_ENTITY, Some("nota"))
    );
    let (st, v) = como(
        &app,
        &s.coordinacion,
        Method::POST,
        &ruta,
        Some(json!({"nota": "Cambia la foto de la lámina 2"})),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{v}");
    assert_eq!(
        (v["estado"].as_str(), v["destinos"][0]["estado"].as_str()),
        (Some("con_cambios"), Some("cancelada"))
    );
    assert_eq!(
        ver_salida(&app, &s, p).await["revisiones"][0]["nota"],
        "Cambia la foto de la lámina 2"
    );
}

// Aceptación: 023-R15, 023-R9
#[tokio::test]
async fn repetir_el_mismo_pedido_no_repite_la_aprobacion_y_cada_comando_deja_su_auditoria() {
    let Some((app, pool)) = app().await else { return };
    let s = salida(&app).await;
    let p = por_aprobar(&pool, &s.e).await;
    fijar(&app, &s, p, Some(&en(30))).await;
    let id = format!("aprobar-{}", Uuid::new_v4().simple());
    let ruta = s.e.ruta(&format!("/{p}/aprobar"));
    for _ in 0..2 {
        let (st, v) = pedir_con_id(
            &app,
            Some(&s.coordinacion),
            Method::POST,
            &ruta,
            Some(json!({})),
            Some(&id),
        )
        .await;
        assert_eq!(
            (st, v["estado"].as_str()),
            (StatusCode::OK, Some("aprobada")),
            "{v}"
        );
    }
    assert_eq!(filas(&pool, &s.e, "publicacion_revisiones").await, 1);
    let mut tx = transaccion_de(&pool, s.e.empresa_id()).await.unwrap();
    let acciones: Vec<(String, String)> = sqlx::query_as(
        "SELECT accion, cambios::text FROM publicaciones.auditoria WHERE empresa_id = $1 ORDER BY creado_en, id",
    )
    .bind(s.e.empresa_id().valor())
    .fetch_all(&mut *tx)
    .await
    .unwrap();
    let nombres: Vec<&str> = acciones.iter().map(|(a, _)| a.as_str()).collect();
    assert_eq!(nombres, vec!["fijar_destinos", "aprobar"]);
    assert!(
        acciones.iter().all(|(_, c)| !c.contains("Tu precio")),
        "sin textos completos: {acciones:?}"
    );
}

// Seguridad: P1-A. Aunque tenga permiso de programar, otra persona no puede evitar la revisión de la pieza de Marketing.
#[tokio::test]
async fn solo_quien_pidio_la_pieza_puede_darle_salida_directa() {
    let Some((app, pool)) = app().await else { return };
    let s = salida(&app).await;
    let p = por_aprobar(&pool, &s.e).await;
    assert_eq!(fijar(&app, &s, p, Some(&en(30))).await.0, StatusCode::OK);
    let ruta = s.e.ruta(&format!("/{p}/salida-directa"));
    let (st, _) = como(&app, &s.coordinacion, Method::POST, &ruta, Some(json!({}))).await;
    assert_eq!(st, StatusCode::FORBIDDEN);
    assert_eq!(ver_salida(&app, &s, p).await["estado"], "por_aprobar");
}

// Aceptación: 023-R6
#[tokio::test]
async fn las_reglas_deciden_si_sale_directo_sin_coordinacion() {
    let Some((app, pool)) = app().await else { return };
    let s = salida(&app).await;
    let (st, v) = como(
        &app,
        &s.e.marketing,
        Method::GET,
        &s.e.ruta("/aprobacion/reglas"),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(v["formatos"][2], json!({"formato": "flyer", "requiere": true}));
    let p = por_aprobar(&pool, &s.e).await;
    fijar(&app, &s, p, Some(&en(30))).await;
    let (st, _) = como(
        &app,
        &s.coordinacion,
        Method::PUT,
        &s.e.ruta("/aprobacion/revisar-todo"),
        Some(json!({"activo": true})),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let directa = s.e.ruta(&format!("/{p}/salida-directa"));
    let (st, v) = como(&app, &s.e.marketing, Method::POST, &directa, Some(json!({}))).await;
    assert_eq!(
        (st, v["error"]["codigo"].as_str()),
        (StatusCode::CONFLICT, Some("requiere_aprobacion"))
    );
    assert_eq!(
        ver_salida(&app, &s, p).await["motivo_de_aprobacion"],
        "revisar_todo"
    );
    como(
        &app,
        &s.coordinacion,
        Method::PUT,
        &s.e.ruta("/aprobacion/revisar-todo"),
        Some(json!({"activo": false})),
    )
    .await;
    let (st, v) = como(&app, &s.e.marketing, Method::POST, &directa, Some(json!({}))).await;
    assert_eq!(
        (st, v["estado"].as_str()),
        (StatusCode::OK, Some("aprobada")),
        "un carrusel sale directo"
    );
    assert_eq!(
        ver_salida(&app, &s, p).await["revisiones"],
        json!([]),
        "sin revisión de Coordinación"
    );
    let (st, _) = como(
        &app,
        &s.e.marketing,
        Method::PUT,
        &s.e.ruta("/aprobacion/formatos/flyer"),
        Some(json!({"requiere": false})),
    )
    .await;
    assert_eq!(st, StatusCode::FORBIDDEN, "Marketing no cambia las reglas");
    let (st, _) = como(
        &app,
        &s.coordinacion,
        Method::PUT,
        &s.e.ruta("/aprobacion/formatos/story"),
        Some(json!({"requiere": false})),
    )
    .await;
    assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY);
}

// Aceptación: 023-R11, 023-R13, 023-R19, 023-R20
#[tokio::test]
async fn lo_aprobado_sale_a_su_hora_en_el_simulador_y_se_mide() {
    let Some((app, pool)) = app().await else { return };
    let _turno = TURNO_DEL_PUBLICADOR.lock().await;
    let s = salida(&app).await;
    let p = por_aprobar(&pool, &s.e).await;
    fijar(&app, &s, p, None).await;
    let publicador = publicador(&pool, "");
    assert_eq!(
        publicar_hasta(&app, &s, p, &publicador).await["destinos"][0]["estado"],
        "programada",
        "sin aprobar no sale"
    );
    como(
        &app,
        &s.coordinacion,
        Method::POST,
        &s.e.ruta(&format!("/{p}/aprobar")),
        Some(json!({})),
    )
    .await;
    let v = publicar_hasta(&app, &s, p, &publicador).await;
    let d = &v["destinos"][0];
    assert_eq!(d["estado"], "publicada", "{v}");
    assert!(d["id_externo"].as_str().unwrap().starts_with("sim-instagram-"));
    assert!(
        d["enlace"]
            .as_str()
            .unwrap()
            .starts_with("https://simulado.local/")
    );
    publicador.medir_pendientes().await.unwrap();
    let destino = d["id"].as_str().unwrap();
    let (st, m) = como(
        &app,
        &s.e.marketing,
        Method::GET,
        &s.e.ruta(&format!("/destinos/{destino}/metricas")),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(m["datos"].as_array().unwrap().len(), 1, "{m}");
    let hoy = OffsetDateTime::now_utc();
    let rango = format!(
        "/calendario?desde={}&hasta={}",
        (hoy - time::Duration::days(1)).format(&Rfc3339).unwrap(),
        (hoy + time::Duration::days(1)).format(&Rfc3339).unwrap()
    )
    .replace('+', "%2B");
    let (st, c) = como(&app, &s.e.marketing, Method::GET, &s.e.ruta(&rango), None).await;
    assert_eq!(st, StatusCode::OK, "{c}");
    assert!(
        c["datos"]
            .as_array()
            .unwrap()
            .iter()
            .any(|f| f["destino_id"] == destino)
    );
}

// Aceptación: 023-R16, 023-R14
#[tokio::test]
async fn una_cuenta_que_falla_queda_fallida_con_su_razon_y_se_reintenta_a_mano() {
    let Some((app, pool)) = app().await else { return };
    let _turno = TURNO_DEL_PUBLICADOR.lock().await;
    let s = salida(&app).await;
    let cuenta = s.cuenta.clone();
    let p = por_aprobar(&pool, &s.e).await;
    fijar(&app, &s, p, None).await;
    como(
        &app,
        &s.coordinacion,
        Method::POST,
        &s.e.ruta(&format!("/{p}/aprobar")),
        Some(json!({})),
    )
    .await;
    let publicador = publicador(&pool, &json!({cuenta: {"tipo": "rechazar"}}).to_string());
    let v = publicar_hasta(&app, &s, p, &publicador).await;
    assert_eq!(v["destinos"][0]["estado"], "fallida", "{v}");
    assert_eq!(
        v["destinos"][0]["error"],
        "La red rechazó la publicación (falla simulada)."
    );
    let (st, n) = como(&app, &s.e.marketing, Method::GET, &s.e.ruta("/no-salieron"), None).await;
    assert_eq!(st, StatusCode::OK);
    assert!(
        n["datos"]
            .as_array()
            .unwrap()
            .iter()
            .any(|f| f["publicacion_id"] == p.to_string())
    );
    let destino = v["destinos"][0]["id"].as_str().unwrap();
    let (st, r) = como(
        &app,
        &s.e.marketing,
        Method::POST,
        &s.e.ruta(&format!("/{p}/destinos/{destino}/reintentar")),
        Some(json!({})),
    )
    .await;
    assert_eq!(
        (st, r["destinos"][0]["estado"].as_str()),
        (StatusCode::OK, Some("programada")),
        "{r}"
    );
    let v = publicar_hasta(&app, &s, p, &publicador).await;
    assert_eq!(
        v["destinos"][0]["estado"], "publicada",
        "la falla era una sola vez: {v}"
    );
    let (st, _) = como(
        &app,
        &s.e.marketing,
        Method::POST,
        &s.e.ruta(&format!("/{p}/destinos/{destino}/cancelar")),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::CONFLICT, "lo publicado ya no se cancela");
}

// Aceptación: 023-R16, 023-R12
#[tokio::test]
async fn lo_incierto_se_verifica_y_queda_publicado_sin_duplicar() {
    let Some((app, pool)) = app().await else { return };
    let _turno = TURNO_DEL_PUBLICADOR.lock().await;
    let s = salida(&app).await;
    let cuenta = s.cuenta.clone();
    let p = por_aprobar(&pool, &s.e).await;
    fijar(&app, &s, p, None).await;
    como(
        &app,
        &s.coordinacion,
        Method::POST,
        &s.e.ruta(&format!("/{p}/aprobar")),
        Some(json!({})),
    )
    .await;
    let publicador = publicador(
        &pool,
        &json!({cuenta: {"tipo": "incierta", "salio": true}}).to_string(),
    );
    assert_eq!(
        publicar_hasta(&app, &s, p, &publicador).await["destinos"][0]["estado"],
        "sin_confirmar"
    );
    publicador.verificar_pendientes().await.unwrap();
    let v = ver_salida(&app, &s, p).await;
    assert_eq!(v["destinos"][0]["estado"], "publicada", "{v}");
    assert_eq!(
        filas(&pool, &s.e, "destino_intentos").await,
        1,
        "una sola entrega a la red"
    );
}

// Aceptación: 030-R2 — el servidor común conserva el aislamiento de empresa y sesión de los destinos.
// Seguridad: 023-R8 — sin sesión 401; sin el permiso 403 (Marketing no aprueba, Atención no programa); de otra empresa 404.
#[tokio::test]
async fn cada_ruta_pide_su_permiso_y_lo_ajeno_es_404() {
    let Some((app, pool)) = app().await else { return };
    let s = salida(&app).await;
    let otra = salida(&app).await;
    let p = por_aprobar(&pool, &s.e).await;
    let (st, _, _) = pedir_como(
        &app,
        None,
        Method::POST,
        &s.e.ruta(&format!("/{p}/aprobar")),
        Some(json!({})),
    )
    .await;
    assert_eq!(st, StatusCode::UNAUTHORIZED);
    let (st, _) = como(
        &app,
        &s.e.marketing,
        Method::POST,
        &s.e.ruta(&format!("/{p}/aprobar")),
        Some(json!({})),
    )
    .await;
    assert_eq!(st, StatusCode::FORBIDDEN);
    let (st, _) = fijar(
        &app,
        &Salida {
            e: Escenario {
                marketing: s.e.atencion.clone(),
                ..s.e.clone()
            },
            ..s.clone()
        },
        p,
        Some(&en(30)),
    )
    .await;
    assert_eq!(st, StatusCode::FORBIDDEN, "Atención al cliente no programa");
    let (st, _) = como(
        &app,
        &s.e.atencion,
        Method::GET,
        &s.e.ruta(&format!("/{p}/salida")),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::FORBIDDEN, "ni ve publicaciones");
    let (st, _) = como(
        &app,
        &otra.coordinacion,
        Method::POST,
        &s.e.ruta(&format!("/{p}/aprobar")),
        Some(json!({})),
    )
    .await;
    assert_eq!(st, StatusCode::NOT_FOUND, "Coordinación de otra empresa");
    let (st, _) = como(
        &app,
        &otra.coordinacion,
        Method::POST,
        &otra.e.ruta(&format!("/{p}/aprobar")),
        Some(json!({})),
    )
    .await;
    assert_eq!(
        st,
        StatusCode::NOT_FOUND,
        "la publicación de otra empresa por la ruta propia"
    );
    let (st, _) = fijar(
        &app,
        &Salida {
            canal: otra.canal.clone(),
            ..s.clone()
        },
        p,
        Some(&en(30)),
    )
    .await;
    assert_eq!(
        st,
        StatusCode::UNPROCESSABLE_ENTITY,
        "el canal de otra empresa no sirve"
    );
}

// Seguridad: 023-R8 — quitarle a Coordinación el permiso de aprobar la deja sin aprobar en el siguiente pedido.
#[tokio::test]
async fn sin_el_permiso_de_aprobar_coordinacion_no_aprueba() {
    let Some((app, pool)) = app().await else { return };
    let s = salida(&app).await;
    let p = por_aprobar(&pool, &s.e).await;
    fijar(&app, &s, p, Some(&en(30))).await;
    let rol_id = rol(&app, &s.e.empresa, "Coordinación de marketing").await;
    let ruta = format!("/v1/empresas/{}/roles/{rol_id}/permisos", s.e.empresa);
    let (_, actual) = como(&app, &s.e.admin, Method::GET, &ruta, None).await;
    let sin_aprobar: Vec<Value> = actual["permisos"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|c| *c != "publicaciones:aprobar")
        .cloned()
        .collect();
    let (st, v) = como(
        &app,
        &s.e.admin,
        Method::PUT,
        &ruta,
        Some(json!({"version": actual["version"], "permisos": sin_aprobar})),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{v}");
    let (st, _) = como(
        &app,
        &s.coordinacion,
        Method::POST,
        &s.e.ruta(&format!("/{p}/aprobar")),
        Some(json!({})),
    )
    .await;
    assert_eq!(st, StatusCode::FORBIDDEN);
}

// Seguridad: 023-R21 — la nota y los parámetros hostiles son datos: se guardan y vuelven tal cual, sin interpretarse; un campo
// desconocido o un cuerpo enorme se rechazan.
#[tokio::test]
async fn las_entradas_hostiles_son_datos_y_los_cuerpos_raros_se_rechazan() {
    let Some((app, pool)) = app().await else { return };
    let s = salida(&app).await;
    let p = por_aprobar(&pool, &s.e).await;
    let hostil = "<script>alert(1)</script>'; DROP TABLE publicaciones.publicaciones; --";
    let (st, _) = como(
        &app,
        &s.coordinacion,
        Method::POST,
        &s.e.ruta(&format!("/{p}/devolver")),
        Some(json!({"nota": hostil})),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(ver_salida(&app, &s, p).await["revisiones"][0]["nota"], hostil);
    let (st, _) = como(
        &app,
        &s.coordinacion,
        Method::POST,
        &s.e.ruta(&format!("/{p}/aprobar")),
        Some(json!({"revisor_id": Uuid::nil()})),
    )
    .await;
    assert!(st.is_client_error() && st != StatusCode::NOT_FOUND, "{st}");
    let enorme = json!({"nota": "x".repeat(100_000)});
    let (st, _) = como(
        &app,
        &s.coordinacion,
        Method::POST,
        &s.e.ruta(&format!("/{p}/devolver")),
        Some(enorme),
    )
    .await;
    assert_eq!(st, StatusCode::PAYLOAD_TOO_LARGE);
    let (st, _) = como(
        &app,
        &s.e.marketing,
        Method::GET,
        &s.e.ruta("/calendario?desde=ayer&hasta=hoy"),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY);
    let (st, _) = como(
        &app,
        &s.e.marketing,
        Method::GET,
        &s.e.ruta(&format!("/{p}%27%20OR%201%3D1%20--/salida")),
        None,
    )
    .await;
    assert_eq!(
        st,
        StatusCode::BAD_REQUEST,
        "el extractor valida el UUID antes de consultar"
    );
}

// Aceptación: 023-R20. El límite de respuesta no oculta un choque con otra pieza de la misma hora local (#77).
#[tokio::test]
async fn regresion_el_calendario_conserva_el_choque_con_limite_uno() {
    let Some((app, pool)) = app().await else { return };
    let s = salida(&app).await;
    let p = por_aprobar(&pool, &s.e).await;
    let otra = por_aprobar(&pool, &s.e).await;
    let ruta =
        s.e.ruta("/calendario?desde=2030-01-15T15:00:00Z&hasta=2030-01-15T17:00:00Z&limite=1");
    let (st, _) = fijar(&app, &s, p, Some("2030-01-15T10:10:00-05:00")).await;
    assert_eq!(st, StatusCode::OK);
    for (hora, choque) in [
        ("2030-01-15T10:50:00-05:00", true),
        ("2030-01-15T11:00:00-05:00", false),
    ] {
        let (st, _) = fijar(&app, &s, otra, Some(hora)).await;
        assert_eq!(st, StatusCode::OK);
        let (st, v) = como(&app, &s.e.marketing, Method::GET, &ruta, None).await;
        assert_eq!(st, StatusCode::OK, "{v}");
        let filas = v["datos"].as_array().unwrap();
        assert_eq!(filas.len(), 1);
        assert_eq!(filas[0]["publicacion_id"], p.to_string());
        assert_eq!(filas[0]["choque"], choque, "segunda pieza a las {hora}");
    }
}

// Aceptación: 023-R15. Un pedido que coincide con el valor inicial tampoco se aplica otra vez al cambiar las reglas.
#[tokio::test]
async fn regresion_repetir_la_regla_inicial_respeta_la_edicion_posterior() {
    let Some((app, pool)) = app().await else { return };
    let s = salida(&app).await;
    for (ruta, campo) in [
        ("/aprobacion/revisar-todo", "activo"),
        ("/aprobacion/formatos/imagen", "requiere"),
    ] {
        let ruta = s.e.ruta(ruta);
        let primero = Uuid::new_v4().to_string();
        let segundo = Uuid::new_v4().to_string();
        let previas = filas(&pool, &s.e, "auditoria").await;
        let (st, _, generado) = pedir_como(
            &app,
            Some(&s.coordinacion),
            Method::PUT,
            &ruta,
            Some(json!({(campo): false})),
        )
        .await;
        assert_eq!(st, StatusCode::OK);
        assert!(generado.is_some(), "las trazas siempre llevan un id");
        assert_eq!(filas(&pool, &s.e, "auditoria").await, previas);
        let inicial = || {
            pedir_con_id(
                &app,
                Some(&s.coordinacion),
                Method::PUT,
                &ruta,
                Some(json!({(campo): false})),
                Some(&primero),
            )
        };
        let (a, b) = tokio::join!(inicial(), inicial());
        assert_eq!(a.0, StatusCode::OK);
        assert_eq!(b.0, StatusCode::OK);
        for (id, valor) in [(&segundo, true), (&primero, false)] {
            let (st, v) = pedir_con_id(
                &app,
                Some(&s.coordinacion),
                Method::PUT,
                &ruta,
                Some(json!({(campo): valor})),
                Some(id),
            )
            .await;
            assert_eq!(st, StatusCode::OK, "{v}");
        }
    }
    let (st, v) = como(
        &app,
        &s.coordinacion,
        Method::GET,
        &s.e.ruta("/aprobacion/reglas"),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(v["revisar_todo"], true);
    assert!(
        v["formatos"]
            .as_array()
            .unwrap()
            .contains(&json!({"formato":"imagen", "requiere":true}))
    );
    assert_eq!(filas(&pool, &s.e, "auditoria").await, 4);
}

// Seguridad: 023-R21. Una nota con NUL se rechaza sin cambiar la pieza ni guardar una revisión.
#[tokio::test]
async fn regresion_nota_con_nul_devuelve_422_sin_guardar() {
    let Some((app, pool)) = app().await else { return };
    let s = salida(&app).await;
    let p = por_aprobar(&pool, &s.e).await;
    let (st, v) = como(
        &app,
        &s.coordinacion,
        Method::POST,
        &s.e.ruta(&format!("/{p}/devolver")),
        Some(json!({"nota": "Cambia\0la foto"})),
    )
    .await;
    assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY, "{v}");
    assert_eq!(v["error"]["campo"], "nota");
    let actual = ver_salida(&app, &s, p).await;
    assert_eq!(actual["estado"], "por_aprobar");
    assert_eq!(actual["revisiones"], json!([]));
}
