//! El trabajador del agente de publicaciones armado como en producción (spec 012, T9): la cola de IA, el actor de quien pidió, la
//! empresa, la regla de red y el ejecutor de IA son los adaptadores reales sobre PostgreSQL de prueba. No sale nada a la red:
//! cada caso termina antes de llamar a un modelo, al puente o a `render`. Producir de punta a punta con un puente y un `render`
//! falsos es del E2E (T10).
//!
//! Los casos toman pedidos de la cola completa, así que corren de a uno (un candado) y vacían la cola antes de mirar el suyo.
//! Necesitan `TEST_DATABASE_URL` y `TEST_DATABASE_URL_MIGRACIONES`. Sin ellas se saltan, salvo con `EXIGIR_BD=1`.
#![allow(clippy::unwrap_used)]

mod comun;
mod comun_pub;

use axum::http::{Method, StatusCode};
use comun::{app_con, pedir_como};
use comun_pub::{Escenario, escenario, pedido_imagen, pedir_con_id, trabajos_con_clave};
use crm_api::{ConfigAgente, config_agente, procesar_un_pedido_ahora};
use plataforma::config::Config;
use publicaciones_application::ports::outbound::GuardarReglaRed;
use publicaciones_application::use_cases::ResultadoProcesar;
use publicaciones_domain::{Formato, Plataforma, ReglaRed};
use publicaciones_outbound::ReglasRedPg;
use sqlx::PgPool;
use uuid::Uuid;

/// Un caso a la vez: todos toman pedidos de la misma cola.
static CANDADO: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// La configuración del agente encendido, con un puente y un `render` donde no hay nadie (un caso que los llamara fallaría
/// por conexión rechazada, no pasaría en silencio).
fn agente_encendido() -> ConfigAgente {
    let mut vars: std::collections::HashMap<&str, &str> = [
        ("DATABASE_URL", "postgres://x"),
        ("KEYCLOAK_EMISOR", "http://kc/realms/crm"),
        ("KEYCLOAK_INTROSPECCION", "http://kc/i"),
        ("KEYCLOAK_CLIENTE", "crm-backend"),
        ("KEYCLOAK_SECRETO", "s"),
        ("CRM_SMTP_MODO", "local"),
        ("CRM_SMTP_HOST", "127.0.0.1"),
        ("CRM_SMTP_REMITENTE", "CRM <crm@renaser.pe>"),
        ("CRM_AGENTE_ENCENDIDO", "true"),
        ("CRM_PUENTE_CHATGPT_TOKEN", "token-de-prueba"),
        ("CRM_PUENTE_CHATGPT_URL", "http://127.0.0.1:1"),
        ("CRM_RENDER_URL", "http://127.0.0.1:1"),
    ]
    .into_iter()
    .collect();
    vars.insert("CRM_ARCHIVOS_DIR", "/nonexistent/archivos");
    let config = Config::leer(|k| vars.get(k).map(|v| (*v).to_owned())).unwrap();
    config_agente(&config.agente).unwrap()
}

/// Procesa pedidos hasta que la cola quede vacía y devuelve lo que pasó con cada uno.
async fn vaciar_la_cola(pool: &PgPool, config: &ConfigAgente) -> Vec<ResultadoProcesar> {
    let mut resultados = Vec::new();
    for _ in 0..500 {
        match procesar_un_pedido_ahora(pool, config).await.unwrap() {
            ResultadoProcesar::SinTrabajo => return resultados,
            otro => resultados.push(otro),
        }
    }
    unreachable!("la cola no se vació en 500 pedidos");
}

/// Pide una imagen como Marketing y devuelve la clave de su trabajo.
async fn pedir_imagen(app: &axum::Router, e: &Escenario) -> String {
    let id = format!("agente-{}", &Uuid::new_v4().simple().to_string()[..10]);
    let (s, r) = pedir_con_id(
        app,
        Some(&e.marketing),
        Method::POST,
        &e.ruta("/pedidos"),
        Some(pedido_imagen(e)),
        Some(&id),
    )
    .await;
    assert_eq!(s, StatusCode::ACCEPTED, "{r}");
    format!("publicacion:{id}")
}

#[tokio::test]
async fn sin_regla_de_red_el_trabajo_falla_antes_de_llamar_a_ningun_servicio() {
    let _uno_a_la_vez = CANDADO.lock().await;
    let Some((app, pool)) = app_con(comun::keycloak().await).await else {
        return;
    };
    let e = escenario(&app).await;
    let clave = pedir_imagen(&app, &e).await;
    let resultados = vaciar_la_cola(&pool, &agente_encendido()).await;
    assert!(
        resultados
            .iter()
            .any(|r| matches!(r, ResultadoProcesar::Fallido { motivo } if motivo.contains("regla de red"))),
        "{resultados:?}"
    );
    let trabajo = &trabajos_con_clave(&pool, e.empresa_id(), &clave).await[0];
    assert_eq!(
        (trabajo.0.as_str(), trabajo.1.as_deref()),
        ("fallido", Some("otro"))
    );
}

#[tokio::test]
async fn con_regla_pero_sin_ruta_de_ia_el_trabajo_falla_como_modelo_no_disponible() {
    let _uno_a_la_vez = CANDADO.lock().await;
    let Some((app, pool)) = app_con(comun::keycloak().await).await else {
        return;
    };
    let e = escenario(&app).await;
    ReglasRedPg::nuevo(pool.clone())
        .guardar(
            e.empresa_id(),
            e.marca_id(),
            Formato::Imagen,
            &ReglaRed::nueva(Plataforma::Instagram, 5, 2200).unwrap(),
        )
        .await
        .unwrap();
    let clave = pedir_imagen(&app, &e).await;
    let resultados = vaciar_la_cola(&pool, &agente_encendido()).await;
    assert!(
        resultados
            .iter()
            .any(|r| matches!(r, ResultadoProcesar::Fallido { .. })),
        "{resultados:?}"
    );
    let trabajo = &trabajos_con_clave(&pool, e.empresa_id(), &clave).await[0];
    assert_eq!(
        (trabajo.0.as_str(), trabajo.1.as_deref()),
        ("fallido", Some("modelo_no_disponible")),
        "la empresa no tiene una ruta de IA: no hay a quién llamar"
    );
}

#[tokio::test]
async fn si_quien_pidio_ya_no_puede_el_trabajo_se_cierra_negado_sin_producir_nada() {
    let _uno_a_la_vez = CANDADO.lock().await;
    let Some((app, pool)) = app_con(comun::keycloak().await).await else {
        return;
    };
    let e = escenario(&app).await;
    let clave = pedir_imagen(&app, &e).await;
    // El Administrador suspende a Marketing después de que pidió.
    let (s, r, _) = pedir_como(
        &app,
        Some(&e.admin),
        Method::POST,
        &format!("/v1/empresas/{}/usuarios/{}/suspender", e.empresa, e.marketing_id),
        None,
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{r}");
    let resultados = vaciar_la_cola(&pool, &agente_encendido()).await;
    assert!(resultados.contains(&ResultadoProcesar::Negado), "{resultados:?}");
    let trabajo = &trabajos_con_clave(&pool, e.empresa_id(), &clave).await[0];
    assert_eq!(trabajo.0, "fallido");
    // No quedó ninguna publicación de esa empresa.
    let (s, lista) = pedir_con_id(&app, Some(&e.admin), Method::GET, &e.ruta(""), None, None).await;
    assert_eq!((s, lista["datos"].as_array().unwrap().len()), (StatusCode::OK, 0));
}

#[tokio::test]
async fn con_el_agente_apagado_el_pedido_se_acepta_y_espera_en_la_cola() {
    let _uno_a_la_vez = CANDADO.lock().await;
    let Some((app, pool)) = app_con(comun::keycloak().await).await else {
        return;
    };
    let e = escenario(&app).await;
    let clave = pedir_imagen(&app, &e).await;
    // El servicio arma sus rutas sin tocar el agente: el pedido queda en la cola hasta que alguien lo trabaje.
    let trabajo = &trabajos_con_clave(&pool, e.empresa_id(), &clave).await[0];
    assert_eq!(trabajo.0, "en_cola");
}
