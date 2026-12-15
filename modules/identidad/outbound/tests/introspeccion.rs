//! El adaptador real de introspección contra un Keycloak de mentira (Axum en un puerto local): lee los campos de
//! Keycloak, rechaza otro emisor, guarda en caché, manda el secreto y no deja pasar si Keycloak falla.
// En los ayudantes de prueba, un unwrap que falla es la prueba que falla.
#![allow(clippy::unwrap_used)]

use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::routing::post;
use axum::{Form, Json, Router};
use identidad_application::ports::IntrospeccionTokens;
use identidad_outbound::{ConfigKeycloak, IntrospeccionKeycloak};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

const EMISOR: &str = "http://keycloak.prueba/realms/crm";

/// Responde según el token y cuenta las llamadas. Exige el cliente y su secreto por HTTP Basic.
async fn introspeccion(
    State(llamadas): State<Arc<AtomicUsize>>,
    cabeceras: HeaderMap,
    Form(form): Form<HashMap<String, String>>,
) -> (StatusCode, Json<Value>) {
    llamadas.fetch_add(1, Ordering::SeqCst);
    // «crm-backend:secreto» en base64.
    if cabeceras.get("authorization").and_then(|v| v.to_str().ok())
        != Some("Basic Y3JtLWJhY2tlbmQ6c2VjcmV0bw==")
    {
        return (StatusCode::UNAUTHORIZED, Json(json!({"error": "invalid_client"})));
    }
    let activo = |emisor: &str| {
        json!({
            "active": true, "iss": emisor, "sub": "kc-rosa", "token_type": "Bearer", "aud": "crm-backend",
            "email": "Rosa@Renaser.pe", "email_verified": true,
            "realm_access": {"roles": ["admin-plataforma", "offline_access"]}
        })
    };
    match form.get("token").map(String::as_str) {
        Some("bueno") => (StatusCode::OK, Json(activo(EMISOR))),
        Some("ajeno") => (StatusCode::OK, Json(activo("http://otro/realms/x"))),
        Some("otra-audiencia") => {
            let mut v = activo(EMISOR);
            v["aud"] = json!(["otro-cliente"]);
            (StatusCode::OK, Json(v))
        }
        Some("vence-ya") => {
            let mut v = activo(EMISOR);
            v["exp"] = json!(
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap()
                    .as_secs()
                    + 1
            );
            (StatusCode::OK, Json(v))
        }
        Some("redirige") => (StatusCode::FOUND, Json(json!({}))),
        Some("roto") => (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({}))),
        _ => (StatusCode::OK, Json(json!({"active": false}))),
    }
}

/// Levanta el Keycloak de mentira y devuelve su URL de introspección y el contador de llamadas.
async fn keycloak_falso() -> (String, Arc<AtomicUsize>) {
    let llamadas = Arc::new(AtomicUsize::new(0));
    let app = Router::new()
        .route("/introspect", post(introspeccion))
        .with_state(llamadas.clone());
    let escucha = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let dir = escucha.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(escucha, app).await.unwrap() });
    (format!("http://{dir}/introspect"), llamadas)
}

fn adaptador(url: String, secreto: &str) -> IntrospeccionKeycloak {
    IntrospeccionKeycloak::nuevo(ConfigKeycloak {
        emisor: EMISOR.into(),
        url_introspeccion: url,
        cliente: "crm-backend".into(),
        secreto: secreto.into(),
    })
    .unwrap()
}

#[tokio::test]
async fn lee_el_token_activo_con_correo_verificado_y_roles_y_lo_guarda_en_cache() {
    let (url, llamadas) = keycloak_falso().await;
    let k = adaptador(url, "secreto");
    let d = k.introspectar("bueno").await.unwrap();
    assert!(d.activo);
    assert_eq!(d.emisor.as_deref(), Some(EMISOR));
    assert_eq!(d.sujeto.as_deref(), Some("kc-rosa"));
    assert_eq!(d.correo.as_deref(), Some("Rosa@Renaser.pe"));
    assert!(d.correo_verificado);
    assert!(d.roles.contains(&"admin-plataforma".to_string()));
    k.introspectar("bueno").await.unwrap();
    assert_eq!(
        llamadas.load(Ordering::SeqCst),
        1,
        "la segunda vez sale de la caché"
    );
}

#[tokio::test]
async fn revocado_otro_emisor_u_otra_audiencia_es_inactivo_y_no_se_guarda() {
    let (url, llamadas) = keycloak_falso().await;
    let k = adaptador(url, "secreto");
    for token in ["revocado", "ajeno", "otra-audiencia"] {
        assert!(!k.introspectar(token).await.unwrap().activo, "{token}");
    }
    k.introspectar("revocado").await.unwrap();
    assert_eq!(
        llamadas.load(Ordering::SeqCst),
        4,
        "lo inactivo no queda en la caché"
    );
}

#[tokio::test]
async fn la_cache_vence_cuando_vence_el_token_aunque_no_hayan_pasado_15_s() {
    let (url, llamadas) = keycloak_falso().await;
    let k = adaptador(url, "secreto");
    k.introspectar("vence-ya").await.unwrap();
    tokio::time::sleep(std::time::Duration::from_millis(2100)).await;
    k.introspectar("vence-ya").await.unwrap();
    assert_eq!(
        llamadas.load(Ordering::SeqCst),
        2,
        "vencido el token, se vuelve a preguntar"
    );
}

#[tokio::test]
async fn una_redireccion_de_keycloak_no_se_sigue_y_es_error() {
    let (url, _) = keycloak_falso().await;
    assert!(adaptador(url, "secreto").introspectar("redirige").await.is_err());
}

#[tokio::test]
async fn si_keycloak_falla_o_rechaza_el_secreto_es_error_nunca_pasa() {
    let (url, _) = keycloak_falso().await;
    assert!(
        adaptador(url.clone(), "secreto")
            .introspectar("roto")
            .await
            .is_err()
    );
    assert!(
        adaptador(url, "otro-secreto")
            .introspectar("bueno")
            .await
            .is_err()
    );
}

#[tokio::test]
async fn si_keycloak_no_esta_es_error() {
    let escucha = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/introspect", escucha.local_addr().unwrap());
    drop(escucha);
    assert!(adaptador(url, "secreto").introspectar("bueno").await.is_err());
}

#[test]
fn una_url_invalida_se_rechaza_al_configurar() {
    let r = IntrospeccionKeycloak::nuevo(ConfigKeycloak {
        emisor: EMISOR.into(),
        url_introspeccion: "no es una url".into(),
        cliente: "crm-backend".into(),
        secreto: "x".into(),
    });
    assert!(r.is_err());
}
