//! El cliente de la API de administración de Keycloak contra un Keycloak de mentira (spec 013, 013-R8): pide el token con
//! `client_credentials`, crea la cuenta obligada a poner contraseña y segundo factor, resuelve el 409, no toca las cuentas ya
//! verificadas, y solo llama a rutas de `users` del realm. No usa red externa ni base.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use axum::body::Bytes;
use axum::extract::{Request, State};
use axum::http::{StatusCode, header};
use axum::response::IntoResponse;
use axum::routing::any;
use axum::{Json, Router};
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};
use time::Duration;
use usuarios_application::ports::outbound::{CuentasDeAcceso, ErrorCuentas};
use usuarios_outbound::{ConfigCuentas, CuentasKeycloak};

/// Lo que recibió el Keycloak de mentira: método, ruta con consulta, `Authorization` y cuerpo.
type Llamada = (String, String, Option<String>, String);

/// Cómo responde el Keycloak de mentira.
#[derive(Clone)]
struct Guion {
    llamadas: Arc<Mutex<Vec<Llamada>>>,
    /// 201 con `Location`, o 409.
    crear: u16,
    /// El `emailVerified` de la cuenta que ya existe.
    verificada: bool,
    /// El código de las rutas de administración (204 = todo bien); 401 la primera vez prueba el reintento.
    admin_estado: Arc<Mutex<Vec<u16>>>,
    token_estado: u16,
    /// El código de «mandar el correo de acciones».
    acciones: u16,
}

const ID: &str = "0d1b6f7e-4a56-4b0a-9a53-7b7f4a9c1e11";

async fn responder(State(g): State<Guion>, req: Request) -> impl IntoResponse {
    let (partes, cuerpo) = req.into_parts();
    let cuerpo: Bytes = axum::body::to_bytes(cuerpo, 1 << 16).await.unwrap();
    let ruta = partes.uri.path_and_query().unwrap().to_string();
    let auth = partes
        .headers
        .get(header::AUTHORIZATION)
        .map(|v| v.to_str().unwrap().to_owned());
    g.llamadas.lock().unwrap().push((
        partes.method.to_string(),
        ruta.clone(),
        auth,
        String::from_utf8(cuerpo.to_vec()).unwrap(),
    ));
    if ruta.ends_with("/protocol/openid-connect/token") {
        if g.token_estado != 200 {
            return (
                StatusCode::from_u16(g.token_estado).unwrap(),
                Json(json!({"error": "unauthorized_client"})),
            )
                .into_response();
        }
        let n = g
            .llamadas
            .lock()
            .unwrap()
            .iter()
            .filter(|l| l.1.ends_with("/token"))
            .count();
        return Json(json!({"access_token": format!("tok-{n}"), "token_type": "Bearer", "expires_in": 300}))
            .into_response();
    }
    let primero = {
        let mut v = g.admin_estado.lock().unwrap();
        if v.is_empty() { None } else { Some(v.remove(0)) }
    };
    if let Some(e) = primero {
        return StatusCode::from_u16(e).unwrap().into_response();
    }
    match (partes.method.as_str(), ruta.split('?').next().unwrap()) {
        ("POST", "/admin/realms/crm/users") if g.crear == 201 => (
            StatusCode::CREATED,
            [(header::LOCATION, format!("http://kc/admin/realms/crm/users/{ID}"))],
        )
            .into_response(),
        ("POST", "/admin/realms/crm/users") => StatusCode::CONFLICT.into_response(),
        ("GET", "/admin/realms/crm/users") => {
            Json(json!([{"id": ID, "email": "Rosa@Renaser.pe", "emailVerified": g.verificada}]))
                .into_response()
        }
        ("PUT", r) if r.ends_with("/execute-actions-email") => {
            StatusCode::from_u16(g.acciones).unwrap().into_response()
        }
        _ => StatusCode::NOT_FOUND.into_response(),
    }
}

/// Levanta el Keycloak de mentira y devuelve el cliente apuntado a él, con su guion.
async fn montar(g: Guion) -> (CuentasKeycloak, Guion) {
    let escucha = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let dir = escucha.local_addr().unwrap();
    let app = Router::new().fallback(any(responder)).with_state(g.clone());
    tokio::spawn(async move { axum::serve(escucha, app).await.unwrap() });
    let cuentas = CuentasKeycloak::nuevo(ConfigCuentas {
        emisor: format!("http://{dir}/realms/crm"),
        cliente: "crm-invitaciones".into(),
        secreto: "secreto-de-prueba".into(),
    })
    .unwrap();
    (cuentas, g)
}

fn guion() -> Guion {
    Guion {
        llamadas: Arc::default(),
        crear: 201,
        verificada: false,
        admin_estado: Arc::default(),
        token_estado: 200,
        acciones: 204,
    }
}

fn siete_dias() -> Duration {
    Duration::days(7)
}

fn rutas(g: &Guion) -> Vec<String> {
    g.llamadas
        .lock()
        .unwrap()
        .iter()
        .map(|l| format!("{} {}", l.0, l.1))
        .collect()
}

// Aceptación: 013-R8
#[tokio::test]
async fn crea_la_cuenta_obligada_a_poner_contrasena_y_segundo_factor() {
    let (c, g) = montar(guion()).await;
    c.preparar_cuenta("rosa@renaser.pe", "Rosa Quispe", siete_dias())
        .await
        .unwrap();
    let ll = g.llamadas.lock().unwrap().clone();
    // 1. El token, con client_credentials y el secreto por HTTP Basic.
    assert_eq!(ll[0].0, "POST");
    assert_eq!(ll[0].1, "/realms/crm/protocol/openid-connect/token");
    assert!(ll[0].2.as_deref().unwrap().starts_with("Basic "));
    assert!(ll[0].3.contains("grant_type=client_credentials"), "{}", ll[0].3);
    // 2. La cuenta: habilitada, con el correo SIN verificar y sin credenciales.
    assert_eq!(ll[1].1, "/admin/realms/crm/users");
    assert_eq!(ll[1].2.as_deref(), Some("Bearer tok-1"));
    let cuerpo: Value = serde_json::from_str(&ll[1].3).unwrap();
    assert_eq!(cuerpo["username"], "rosa@renaser.pe");
    assert_eq!(cuerpo["email"], "rosa@renaser.pe");
    assert_eq!(cuerpo["enabled"], true);
    assert_eq!(cuerpo["emailVerified"], false);
    assert_eq!(cuerpo["firstName"], "Rosa");
    assert_eq!(cuerpo["lastName"], "Quispe");
    assert!(
        cuerpo.get("credentials").is_none(),
        "no se manda ninguna contraseña"
    );
    // 3. El correo de Keycloak con las dos acciones y el enlace de 7 días.
    assert_eq!(ll[2].0, "PUT");
    assert_eq!(
        ll[2].1,
        format!("/admin/realms/crm/users/{ID}/execute-actions-email?lifespan=604800")
    );
    assert_eq!(
        serde_json::from_str::<Value>(&ll[2].3).unwrap(),
        json!(["VERIFY_EMAIL", "UPDATE_PASSWORD", "CONFIGURE_TOTP"])
    );
}

#[tokio::test]
async fn el_token_se_guarda_y_la_segunda_cuenta_no_lo_pide_otra_vez() {
    let (c, g) = montar(guion()).await;
    c.preparar_cuenta("rosa@renaser.pe", "Rosa Quispe", siete_dias())
        .await
        .unwrap();
    c.preparar_cuenta("juan@renaser.pe", "Juan Perez", siete_dias())
        .await
        .unwrap();
    assert_eq!(rutas(&g).iter().filter(|r| r.contains("/token")).count(), 1);
}

#[tokio::test]
async fn si_la_cuenta_ya_existe_sin_verificar_se_reenvia_el_correo_a_la_misma() {
    let (c, g) = montar(Guion {
        crear: 409,
        ..guion()
    })
    .await;
    c.preparar_cuenta("rosa@renaser.pe", "Rosa Quispe", siete_dias())
        .await
        .unwrap();
    let r = rutas(&g);
    assert!(r[2].starts_with("GET /admin/realms/crm/users?"), "{r:?}");
    assert!(
        r[2].contains("email=rosa%40renaser.pe") && r[2].contains("exact=true"),
        "{r:?}"
    );
    assert!(
        r[3].starts_with(&format!("PUT /admin/realms/crm/users/{ID}/execute-actions-email")),
        "{r:?}"
    );
}

// Seguridad: a una cuenta que ya entró (correo verificado) no se le piden acciones: quien invita no puede obligar a una cuenta
// ajena a rehacer su contraseña.
#[tokio::test]
async fn una_cuenta_ya_verificada_no_recibe_acciones() {
    let (c, g) = montar(Guion {
        crear: 409,
        verificada: true,
        ..guion()
    })
    .await;
    c.preparar_cuenta("rosa@renaser.pe", "Rosa Quispe", siete_dias())
        .await
        .unwrap();
    assert!(
        !rutas(&g).iter().any(|r| r.contains("execute-actions-email")),
        "{:?}",
        rutas(&g)
    );
}

// Seguridad (013-R8): la cuenta de servicio solo llama a rutas de usuarios del realm.
#[tokio::test]
async fn solo_llama_a_rutas_de_usuarios_del_realm() {
    for crear in [201, 409] {
        let (c, g) = montar(Guion { crear, ..guion() }).await;
        c.preparar_cuenta("rosa@renaser.pe", "Rosa Quispe", siete_dias())
            .await
            .unwrap();
        for (metodo, ruta, _, _) in g.llamadas.lock().unwrap().iter() {
            let ok = ruta.starts_with("/realms/crm/protocol/openid-connect/token")
                || ruta.starts_with("/admin/realms/crm/users");
            assert!(ok, "{metodo} {ruta}");
            assert_ne!(metodo, "DELETE");
        }
    }
}

#[tokio::test]
async fn sin_cuenta_de_servicio_no_hay_cuenta_que_preparar() {
    let r = CuentasKeycloak::sin_configurar()
        .preparar_cuenta("rosa@renaser.pe", "Rosa Quispe", siete_dias())
        .await;
    assert_eq!(r, Err(ErrorCuentas::NoConfigurada));
}

// Seguridad: un secreto malo, un permiso negado o un servidor roto dan «no disponible», sin dejar pasar nada.
#[tokio::test]
async fn si_keycloak_niega_o_falla_no_se_puede_preparar_la_cuenta() {
    // El token no se concede.
    let (c, _) = montar(Guion {
        token_estado: 401,
        ..guion()
    })
    .await;
    assert_eq!(
        c.preparar_cuenta("rosa@renaser.pe", "Rosa Quispe", siete_dias())
            .await,
        Err(ErrorCuentas::NoDisponible)
    );
    // La cuenta de servicio no tiene permiso (403) o Keycloak se rompió (500), en cada llamada.
    for estado in [403, 500, 400] {
        let (c, _) = montar(Guion {
            admin_estado: Arc::new(Mutex::new(vec![estado])),
            ..guion()
        })
        .await;
        assert_eq!(
            c.preparar_cuenta("rosa@renaser.pe", "Rosa Quispe", siete_dias())
                .await,
            Err(ErrorCuentas::NoDisponible),
            "crear con {estado}"
        );
        let (c, _) = montar(Guion {
            admin_estado: Arc::new(Mutex::new(vec![201 - 1, estado])),
            ..guion()
        })
        .await;
        let r = c
            .preparar_cuenta("rosa@renaser.pe", "Rosa Quispe", siete_dias())
            .await;
        assert_eq!(r, Err(ErrorCuentas::NoDisponible), "acciones con {estado}");
    }
}

#[tokio::test]
async fn un_servidor_que_no_existe_da_no_disponible() {
    let c = CuentasKeycloak::nuevo(ConfigCuentas {
        emisor: "http://127.0.0.1:1/realms/crm".into(),
        cliente: "crm-invitaciones".into(),
        secreto: "secreto".into(),
    })
    .unwrap();
    assert_eq!(
        c.preparar_cuenta("rosa@renaser.pe", "Rosa Quispe", siete_dias())
            .await,
        Err(ErrorCuentas::NoDisponible)
    );
}

#[tokio::test]
async fn si_el_token_guardado_ya_no_sirve_se_pide_otro_y_se_repite_una_vez() {
    // La primera llamada de administración responde 401: se descarta el token y se reintenta con uno nuevo.
    let (c, g) = montar(Guion {
        admin_estado: Arc::new(Mutex::new(vec![401])),
        ..guion()
    })
    .await;
    c.preparar_cuenta("rosa@renaser.pe", "Rosa Quispe", siete_dias())
        .await
        .unwrap();
    let r = rutas(&g);
    assert_eq!(r.iter().filter(|x| x.contains("/token")).count(), 2, "{r:?}");
    let auth: Vec<_> = g
        .llamadas
        .lock()
        .unwrap()
        .iter()
        .filter(|l| l.1.contains("/users"))
        .map(|l| l.2.clone().unwrap())
        .collect();
    assert_eq!(auth[0], "Bearer tok-1");
    assert_eq!(auth[1], "Bearer tok-2");
}

// Seguridad: el secreto nunca sale en un error.
#[tokio::test]
async fn el_error_no_lleva_el_secreto() {
    let (c, _) = montar(Guion {
        token_estado: 401,
        ..guion()
    })
    .await;
    let e = c
        .preparar_cuenta("rosa@renaser.pe", "Rosa Quispe", siete_dias())
        .await
        .unwrap_err();
    assert!(!format!("{e:?} {e}").contains("secreto-de-prueba"));
}
