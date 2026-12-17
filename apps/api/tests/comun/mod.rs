//! Keycloak de mentira para las pruebas de integración: un Axum en un puerto local que responde la introspección
//! como Keycloak. Los tokens dicen quién es cada uno:
//! - `admin`: admin-plataforma.
//! - `persona:<correo>`: esa persona, con el correo verificado.
//! - `sinverificar:<correo>`: esa persona, con el correo sin verificar.
//! - `otracuenta:<correo>`: otra cuenta de Keycloak con el mismo correo (verificado).
//! - `bot:<cliente>`: la cuenta de servicio de un número (rol de realm `bot`, sin correo, con ese `client_id`).
//! - `bot-sin-cliente`: una cuenta con el rol `bot` pero sin `client_id`.
//! - `roto`: Keycloak responde 500.
//! - cualquier otro: token vencido o revocado.
#![allow(dead_code)]

pub mod chats;

use axum::body::Body;
use axum::http::{Method, Request, StatusCode};
use axum::routing::post;
use axum::{Form, Json, Router};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::time::Duration;
use tower::ServiceExt;
use uuid::Uuid;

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
    if let Some(cliente) = token.strip_prefix("bot:") {
        let v = json!({
            "active": true, "iss": EMISOR, "sub": format!("kc-service-account-{cliente}"), "client_id": cliente,
            "token_type": "Bearer", "aud": "crm-backend", "realm_access": {"roles": ["bot"]}
        });
        return (StatusCode::OK, Json(v));
    }
    // Una cuenta con el rol `bot` pero sin cliente en el token.
    if token == "bot-sin-cliente" {
        let v = json!({
            "active": true, "iss": EMISOR, "sub": "kc-sin-cliente", "token_type": "Bearer", "aud": "crm-backend",
            "realm_access": {"roles": ["bot"]}
        });
        return (StatusCode::OK, Json(v));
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

/// Configuración de un Keycloak caído: el puerto queda tomado por esta prueba y cada conexión se cierra apenas llega,
/// sin responder. No se suelta el puerto (antes se hacía `drop`): otra prueba en paralelo podía recibirlo para su
/// [`keycloak`] y la «caída» respondía 200 (issue #30).
pub async fn keycloak_caido() -> plataforma::config::Keycloak {
    let escucha = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let dir = escucha.local_addr().unwrap();
    tokio::spawn(async move {
        while let Ok((conexion, _)) = escucha.accept().await {
            drop(conexion);
        }
    });
    plataforma::config::Keycloak {
        emisor: EMISOR.into(),
        url_introspeccion: format!("http://{dir}/introspect"),
        cliente: "crm-backend".into(),
        secreto: "secreto".into(),
    }
}

/// El pool de `crm_app` conectado a la base de prueba y ya migrada; `None` si no hay base y no se exige (`EXIGIR_BD=1`).
pub async fn pool_migrado() -> Option<sqlx::PgPool> {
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
    let dueno = plataforma::bd::conectar_para_migrar(&url_dueno).await.unwrap();
    crm_api::migrar(&dueno).await.unwrap();
    dueno.close().await;
    Some(plataforma::bd::conectar(&url, 5).await.unwrap())
}

/// La aplicación conectada a la base de prueba, ya migrada, con un Keycloak de mentira que responde.
pub async fn app() -> Option<(Router, sqlx::PgPool)> {
    let keycloak = keycloak().await;
    app_con(keycloak).await
}

/// La aplicación con la configuración de Keycloak dada, conectada a la base de prueba y ya migrada; `None` si no hay base
/// y no se exige (`EXIGIR_BD=1`).
pub async fn app_con(keycloak: plataforma::config::Keycloak) -> Option<(Router, sqlx::PgPool)> {
    let pool = pool_migrado().await?;
    let app = crm_api::aplicacion(pool.clone(), Duration::from_secs(10), keycloak).unwrap();
    Some((app, pool))
}

/// Un pedido como admin-plataforma (que puede todo, FR-011) y su respuesta: estado, cuerpo JSON (o `null`) y el
/// `x-request-id`. Para pedir como otra persona, [`pedir_como`].
pub async fn pedir(
    app: &Router,
    metodo: Method,
    ruta: &str,
    cuerpo: Option<Value>,
) -> (StatusCode, Value, Option<String>) {
    pedir_como(app, Some(ADMIN), metodo, ruta, cuerpo).await
}

/// Un pedido con el token dado (o sin token) a la aplicación completa.
pub async fn pedir_como(
    app: &Router,
    token: Option<&str>,
    metodo: Method,
    ruta: &str,
    cuerpo: Option<Value>,
) -> (StatusCode, Value, Option<String>) {
    let mut req = Request::builder().method(metodo).uri(ruta);
    if let Some(t) = token {
        req = req.header("authorization", format!("Bearer {t}"));
    }
    let body = match cuerpo {
        Some(v) => {
            req = req.header("content-type", "application/json");
            Body::from(v.to_string())
        }
        None => Body::empty(),
    };
    let r = app.clone().oneshot(req.body(body).unwrap()).await.unwrap();
    let estado = r.status();
    let id = r
        .headers()
        .get("x-request-id")
        .map(|v| v.to_str().unwrap().to_owned());
    let bytes = axum::body::to_bytes(r.into_body(), 1 << 20).await.unwrap();
    let json = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    (estado, json, id)
}

/// Un slug que no choca con otras pruebas que corren en paralelo sobre la misma base.
pub fn slug() -> String {
    format!("prueba-{}", &Uuid::new_v4().simple().to_string()[..12])
}

/// Un correo que no choca con otras pruebas que corren en paralelo.
pub fn correo(nombre: &str) -> String {
    format!(
        "{nombre}.{}@renaser.pe",
        &Uuid::new_v4().simple().to_string()[..8]
    )
}

/// Crea una empresa como admin-plataforma y devuelve su JSON.
pub async fn crear_empresa(app: &Router) -> Value {
    let (s, e, _) = pedir(
        app,
        Method::POST,
        "/v1/empresas",
        Some(json!({"nombre": "Renaser", "slug": slug()})),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED);
    e
}

/// El id del rol con ese nombre en la empresa (los lista con `GET …/roles`).
pub async fn rol(app: &Router, empresa: &str, nombre: &str) -> String {
    let (_, roles, _) = pedir(app, Method::GET, &format!("/v1/empresas/{empresa}/roles"), None).await;
    roles
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["nombre"] == nombre)
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .into()
}

/// Agrega a la persona a la empresa con ese rol, como admin-plataforma; devuelve su id.
pub async fn agregar(app: &Router, empresa: &str, correo: &str, nombre_rol: &str) -> String {
    let cuerpo =
        json!({"correo": correo, "nombre": "Persona", "rol_id": rol(app, empresa, nombre_rol).await});
    let (s, m, _) = pedir(
        app,
        Method::POST,
        &format!("/v1/empresas/{empresa}/usuarios"),
        Some(cuerpo),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED);
    m["usuario_id"].as_str().unwrap().into()
}

/// Hace como si el último envío de esa invitación hubiera sido hace diez minutos, para que el reenvío no choque con la espera
/// mínima de un minuto entre envíos (013-R14). Usa el pool de `crm_app` con la empresa fijada, que puede cambiar esa columna.
pub async fn envejecer_el_envio(pool: &sqlx::PgPool, empresa: &str, invitacion: &str) {
    let e = kernel::EmpresaId::desde(Uuid::parse_str(empresa).unwrap());
    let mut tx = plataforma::bd::transaccion_de(pool, e).await.unwrap();
    sqlx::query(
        "UPDATE usuarios.invitaciones SET ultimo_envio_en = ultimo_envio_en - interval '10 minutes'
         WHERE empresa_id = $1 AND id = $2",
    )
    .bind(e.valor())
    .bind(Uuid::parse_str(invitacion).unwrap())
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
}
