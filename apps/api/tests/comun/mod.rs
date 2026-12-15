//! Keycloak de mentira para las pruebas de integración: un Axum en un puerto local que responde la introspección
//! como Keycloak. Los tokens dicen quién es cada uno:
//! - `admin`: admin-plataforma.
//! - `persona:<correo>`: esa persona, con el correo verificado.
//! - `sinverificar:<correo>`: esa persona, con el correo sin verificar.
//! - `otracuenta:<correo>`: otra cuenta de Keycloak con el mismo correo (verificado).
//! - `roto`: Keycloak responde 500.
//! - cualquier otro: token vencido o revocado.
#![allow(dead_code)]

use axum::http::StatusCode;
use axum::routing::post;
use axum::{Form, Json, Router};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::time::Duration;

pub const EMISOR: &str = "http://keycloak.prueba/realms/crm";
pub const ADMIN: &str = "admin";

/// Responde lo que diría Keycloak para cada token (ver el comentario del módulo).
async fn introspeccion(Form(form): Form<HashMap<String, String>>) -> (StatusCode, Json<Value>) {
    let token = form.get("token").cloned().unwrap_or_default();
    let persona = |correo: &str, verificado: bool, roles: &[&str]| {
        json!({
            "active": true, "iss": EMISOR, "sub": format!("kc-{correo}"), "token_type": "Bearer", "aud": "crm-backend",
            "email": correo, "email_verified": verificado, "realm_access": {"roles": roles}
        })
    };
    if token == ADMIN {
        return (
            StatusCode::OK,
            Json(persona("admin@plataforma.pe", true, &["admin-plataforma"])),
        );
    }
    if token == "roto" {
        return (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({})));
    }
    if let Some(correo) = token.strip_prefix("persona:") {
        return (StatusCode::OK, Json(persona(correo, true, &[])));
    }
    if let Some(correo) = token.strip_prefix("otracuenta:") {
        let mut v = persona(correo, true, &[]);
        v["sub"] = json!(format!("kc-otra-{correo}"));
        return (StatusCode::OK, Json(v));
    }
    if let Some(correo) = token.strip_prefix("sinverificar:") {
        return (StatusCode::OK, Json(persona(correo, false, &[])));
    }
    (StatusCode::OK, Json(json!({"active": false})))
}

/// Levanta el Keycloak de mentira y devuelve la configuración que lo apunta.
pub async fn keycloak() -> plataforma::config::Keycloak {
    let escucha = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let dir = escucha.local_addr().unwrap();
    let app = Router::new().route("/introspect", post(introspeccion));
    tokio::spawn(async move { axum::serve(escucha, app).await.unwrap() });
    plataforma::config::Keycloak {
        emisor: EMISOR.into(),
        url_introspeccion: format!("http://{dir}/introspect"),
        cliente: "crm-backend".into(),
        secreto: "secreto".into(),
    }
}

/// La aplicación conectada a la base de prueba, ya migrada, con un Keycloak de mentira que responde.
pub async fn app() -> Option<(Router, sqlx::PgPool)> {
    let keycloak = keycloak().await;
    app_con(keycloak).await
}

/// La aplicación con la configuración de Keycloak dada; `None` si no hay base y no se exige.
pub async fn app_con(keycloak: plataforma::config::Keycloak) -> Option<(Router, sqlx::PgPool)> {
    let (Ok(url), Ok(url_dueno)) = (
        std::env::var("TEST_DATABASE_URL"),
        std::env::var("TEST_DATABASE_URL_MIGRACIONES"),
    ) else {
        assert!(
            std::env::var("EXIGIR_BD").is_err(),
            "faltan las URL de la base de prueba y EXIGIR_BD=1 las exige"
        );
        eprintln!("sin TEST_DATABASE_URL y TEST_DATABASE_URL_MIGRACIONES: se salta la prueba de integración");
        return None;
    };
    // Migra el dueño de las tablas; la app y las pruebas usan crm_app, que no lo es.
    let dueno = plataforma::bd::conectar(&url_dueno, 2).await.unwrap();
    crm_api::migrar(&dueno).await.unwrap();
    dueno.close().await;
    let pool = plataforma::bd::conectar(&url, 5).await.unwrap();
    let app = crm_api::aplicacion(pool.clone(), Duration::from_secs(10), keycloak).unwrap();
    Some((app, pool))
}

/// Configuración que apunta a un puerto donde no hay nadie: Keycloak caído.
pub async fn keycloak_caido() -> plataforma::config::Keycloak {
    let escucha = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let dir = escucha.local_addr().unwrap();
    drop(escucha);
    plataforma::config::Keycloak {
        emisor: EMISOR.into(),
        url_introspeccion: format!("http://{dir}/introspect"),
        cliente: "crm-backend".into(),
        secreto: "secreto".into(),
    }
}
