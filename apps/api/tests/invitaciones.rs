//! Invitaciones (spec 013, pieza B) con la aplicación completa, PostgreSQL de prueba, un Keycloak de mentira (con su API de
//! administración) y la cola de correos de notificaciones: 013-R5 a R8. Las pruebas de seguridad se escriben para que fallen
//! si se rompe la regla (marcadas «Seguridad:»). Sin base de prueba se saltan, salvo con `EXIGIR_BD=1`.
#![allow(clippy::unwrap_used)]

mod comun;

use axum::extract::State;
use axum::http::{Method, StatusCode};
use axum::routing::{any, post};
use axum::{Form, Json, Router};
use comun::{
    ADMIN, agregar, correo, crear_empresa, envejecer_el_envio, pedir, pedir_como, pool_migrado, rol,
};
use kernel::{Actor, Autor, EmpresaId, RolId};
use plataforma::bd::transaccion_de;
use plataforma::config::{Invitaciones, Keycloak};
use serde_json::{Value, json};
use sqlx::PgPool;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use time::OffsetDateTime;
use usuarios_application::ports::outbound::{
    AltaInvitacion, ErrorGuardarInvitacion, GuardarInvitacion, Reenvio,
};
use usuarios_domain::{
    Facultad, MAX_ENVIOS_POR_INVITACION, MAX_INVITACIONES_POR_VENTANA, NuevaInvitacion, TopeDeCorreo,
};
use usuarios_outbound::EscrituraInvitacionesPg;
use uuid::Uuid;

/// Lo que recibió la API de administración del Keycloak de mentira: «MÉTODO ruta».
type Llamadas = Arc<Mutex<Vec<String>>>;

#[derive(Clone)]
struct Falso {
    emisor: String,
    llamadas: Llamadas,
}

/// Responde la introspección como Keycloak (tokens `persona:<correo>`, `sinverificar:<correo>` y `admin`), con el emisor de este
/// servidor: el cliente de administración sale del mismo `KEYCLOAK_EMISOR`.
async fn introspeccion(State(f): State<Falso>, Form(form): Form<HashMap<String, String>>) -> Json<Value> {
    let token = form.get("token").cloned().unwrap_or_default();
    let persona = |correo: &str, verificado: bool, roles: &[&str]| {
        json!({"active": true, "iss": f.emisor, "sub": format!("kc-{correo}"), "token_type": "Bearer", "aud": "crm-backend",
               "email": correo, "email_verified": verificado, "realm_access": {"roles": roles}})
    };
    Json(if token == ADMIN {
        persona("admin@plataforma.pe", true, &["admin-plataforma"])
    } else if let Some(c) = token.strip_prefix("persona:") {
        persona(c, true, &[])
    } else if let Some(c) = token.strip_prefix("sinverificar:") {
        persona(c, false, &[])
    } else {
        json!({"active": false})
    })
}

/// La API de administración de mentira: anota cada llamada y responde lo que diría Keycloak.
async fn administracion(State(f): State<Falso>, req: axum::extract::Request) -> axum::response::Response {
    use axum::response::IntoResponse;
    let ruta = req.uri().path().to_owned();
    f.llamadas
        .lock()
        .unwrap()
        .push(format!("{} {ruta}", req.method()));
    if ruta.ends_with("/protocol/openid-connect/token") {
        return Json(json!({"access_token": "tok", "token_type": "Bearer", "expires_in": 300}))
            .into_response();
    }
    match (req.method().as_str(), ruta.as_str()) {
        ("POST", "/admin/realms/crm/users") => (
            StatusCode::CREATED,
            [("location", format!("{}/users/{}", f.emisor, Uuid::new_v4()))],
        )
            .into_response(),
        ("PUT", r) if r.ends_with("/execute-actions-email") => StatusCode::NO_CONTENT.into_response(),
        _ => StatusCode::FORBIDDEN.into_response(),
    }
}

/// Levanta el Keycloak de mentira (introspección y administración) y devuelve su configuración y sus llamadas.
async fn keycloak_con_administracion() -> (Keycloak, Llamadas) {
    let escucha = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let dir = escucha.local_addr().unwrap();
    let f = Falso {
        emisor: format!("http://{dir}/realms/crm"),
        llamadas: Arc::default(),
    };
    let app = Router::new()
        .route("/introspect", post(introspeccion))
        .fallback(any(administracion))
        .with_state(f.clone());
    tokio::spawn(async move { axum::serve(escucha, app).await.unwrap() });
    let k = Keycloak {
        emisor: f.emisor.clone(),
        url_introspeccion: format!("http://{dir}/introspect"),
        cliente: "crm-backend".into(),
        secreto: "secreto".into(),
    };
    (k, f.llamadas)
}

/// Todo lo de una prueba: la aplicación con invitaciones, el pool y las llamadas a Keycloak.
struct Mundo {
    app: Router,
    pool: PgPool,
    kc: Llamadas,
}

/// La aplicación con la cuenta de servicio configurada (o sin ella) y el frontend en `http://localhost:3000`.
async fn mundo(con_cuenta_de_servicio: bool) -> Option<Mundo> {
    let pool = pool_migrado().await?;
    let (k, kc) = keycloak_con_administracion().await;
    let inv = Invitaciones {
        cliente: con_cuenta_de_servicio.then(|| "crm-invitaciones".into()),
        secreto: con_cuenta_de_servicio.then(|| "secreto-de-servicio".into()),
        url_app: "http://localhost:3000".into(),
    };
    let app = crm_api::aplicacion_con_invitaciones(pool.clone(), Duration::from_secs(10), k, inv).unwrap();
    Some(Mundo { app, pool, kc })
}

/// Una empresa con su Administrador (persona de la empresa, no admin-plataforma) y una persona de Gerencia, que no puede invitar.
struct Escenario {
    empresa: String,
    admin: String,
    gerencia: String,
}

impl Escenario {
    fn como_admin(&self) -> String {
        format!("persona:{}", self.admin)
    }
    fn como_gerencia(&self) -> String {
        format!("persona:{}", self.gerencia)
    }
    fn url(&self) -> String {
        format!("/v1/empresas/{}/invitaciones", self.empresa)
    }
}

async fn escenario(app: &Router) -> Escenario {
    let empresa = crear_empresa(app).await["id"].as_str().unwrap().to_owned();
    let (admin, gerencia) = (correo("admin"), correo("gerencia"));
    agregar(app, &empresa, &admin, "Administrador").await;
    agregar(app, &empresa, &gerencia, "Gerencia").await;
    Escenario {
        empresa,
        admin,
        gerencia,
    }
}

/// Invita como el Administrador de la empresa y devuelve (estado, cuerpo).
async fn invitar(
    m: &Mundo,
    e: &Escenario,
    correo: &str,
    rol_nombre: &str,
    acceso: &str,
) -> (StatusCode, Value) {
    let cuerpo = json!({"correo": correo, "nombre": "Rosa Quispe", "rol_id": rol(&m.app, &e.empresa, rol_nombre).await,
                        "acceso": acceso});
    let (s, v, _) = pedir_como(
        &m.app,
        Some(&e.como_admin()),
        Method::POST,
        &e.url(),
        Some(cuerpo),
    )
    .await;
    (s, v)
}

/// El texto de los correos que la empresa tiene en cola para ese destinatario, del más viejo al más nuevo.
async fn correos_a(pool: &PgPool, empresa: &str, destinatario: &str) -> Vec<String> {
    let id = EmpresaId::desde(Uuid::parse_str(empresa).unwrap());
    let mut tx = transaccion_de(pool, id).await.unwrap();
    sqlx::query_scalar(
        "SELECT cuerpo FROM notificaciones.envios WHERE destinatario_correo = $1 ORDER BY creado_en, id",
    )
    .bind(destinatario)
    .fetch_all(&mut *tx)
    .await
    .unwrap()
}

/// El token que lleva el enlace del correo (64 caracteres hexadecimales después de `token=`).
fn token_del(cuerpo: &str) -> String {
    let i = cuerpo.find("token=").unwrap() + "token=".len();
    let t: String = cuerpo[i..].chars().take_while(char::is_ascii_hexdigit).collect();
    assert_eq!(t.len(), 64, "{cuerpo}");
    t
}

/// El último token mandado a ese correo.
async fn ultimo_token(m: &Mundo, empresa: &str, destinatario: &str) -> String {
    token_del(correos_a(&m.pool, empresa, destinatario).await.last().unwrap())
}

/// Acepta con el token, con la sesión dada.
async fn aceptar(m: &Mundo, sesion: Option<&str>, token: &str) -> (StatusCode, Value) {
    let (s, v, _) = pedir_como(
        &m.app,
        sesion,
        Method::POST,
        "/v1/invitaciones/aceptar",
        Some(json!({"token": token})),
    )
    .await;
    (s, v)
}

/// Lee una columna de texto de la invitación, con la empresa fijada.
async fn de_la_invitacion(pool: &PgPool, empresa: &str, id: &str, columna: &str) -> String {
    let e = EmpresaId::desde(Uuid::parse_str(empresa).unwrap());
    let mut tx = transaccion_de(pool, e).await.unwrap();
    sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "SELECT {columna}::text FROM usuarios.invitaciones i WHERE i.empresa_id = $1 AND i.id = $2"
    )))
    .bind(e.valor())
    .bind(Uuid::parse_str(id).unwrap())
    .fetch_one(&mut *tx)
    .await
    .unwrap()
}

/// Cuántas filas de auditoría de usuarios tiene la empresa con esa acción y esa entidad.
async fn auditorias(pool: &PgPool, empresa: &str, accion: &str, entidad: &str) -> i64 {
    let e = EmpresaId::desde(Uuid::parse_str(empresa).unwrap());
    let mut tx = transaccion_de(pool, e).await.unwrap();
    sqlx::query_scalar(
        "SELECT count(*) FROM usuarios.auditoria WHERE empresa_id = $1 AND accion = $2 AND entidad = $3",
    )
    .bind(e.valor())
    .bind(accion)
    .bind(entidad)
    .fetch_one(&mut *tx)
    .await
    .unwrap()
}

/// Cuántas personas tiene la empresa en `GET …/usuarios` con ese correo.
async fn es_miembro(m: &Mundo, empresa: &str, correo: &str) -> bool {
    let (s, v, _) = pedir(
        &m.app,
        Method::GET,
        &format!("/v1/empresas/{empresa}/usuarios?limite=100"),
        None,
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    v["datos"]
        .as_array()
        .unwrap()
        .iter()
        .any(|p| p["correo"] == correo)
}

// Aceptación: 013-R5
#[tokio::test]
async fn el_administrador_invita_y_la_persona_recibe_el_correo_con_un_token_que_solo_se_guarda_como_hash() {
    let Some(m) = mundo(false).await else { return };
    let e = escenario(&m.app).await;
    let rosa = correo("rosa");
    let (s, inv) = invitar(&m, &e, &rosa, "Marketing", "google").await;
    assert_eq!(s, StatusCode::CREATED, "{inv}");
    assert_eq!(
        (inv["estado"].as_str(), inv["envios"].as_i64()),
        (Some("pendiente"), Some(1))
    );
    assert_eq!(inv["rol"]["nombre"], "Marketing");
    assert!(
        inv.to_string().find("token").is_none(),
        "la respuesta no lleva el token: {inv}"
    );
    // El correo está en la cola con el enlace del frontend y el rol.
    let correos = correos_a(&m.pool, &e.empresa, &rosa).await;
    assert_eq!(correos.len(), 1);
    assert!(
        correos[0].contains("http://localhost:3000/aceptar-invitacion#token="),
        "{}",
        correos[0]
    );
    assert!(correos[0].contains("con el rol Marketing"));
    let token = token_del(&correos[0]);
    // En la base solo está el hash SHA-256 del token, y el token no está en ninguna columna.
    let id = inv["id"].as_str().unwrap();
    let hash = de_la_invitacion(&m.pool, &e.empresa, id, "token_hash").await;
    let esperado: String = sqlx::query_scalar("SELECT encode(sha256(convert_to($1, 'UTF8')), 'hex')")
        .bind(&token)
        .fetch_one(&m.pool)
        .await
        .unwrap();
    assert_eq!(hash, esperado);
    assert_ne!(hash, token);
    let fila = de_la_invitacion(&m.pool, &e.empresa, id, "i").await;
    assert!(!fila.contains(&token), "el token no se guarda en claro");
    // Auditoría en la misma transacción, sin el correo ni el token.
    assert_eq!(auditorias(&m.pool, &e.empresa, "invitar", "invitacion").await, 1);
    let (_, lista, _) = pedir_como(&m.app, Some(&e.como_admin()), Method::GET, &e.url(), None).await;
    assert_eq!(lista.as_array().unwrap().len(), 1);
    assert_eq!(lista[0]["correo"], rosa.as_str());
    // Con Google no se le crea cuenta en Keycloak.
    assert!(m.kc.lock().unwrap().is_empty());
}

// Aceptación: 013-R5
#[tokio::test]
async fn la_fila_de_auditoria_de_invitar_no_lleva_datos_personales_ni_el_token() {
    let Some(m) = mundo(false).await else { return };
    let e = escenario(&m.app).await;
    let rosa = correo("rosa");
    invitar(&m, &e, &rosa, "Marketing", "google").await;
    let token = ultimo_token(&m, &e.empresa, &rosa).await;
    let id = EmpresaId::desde(Uuid::parse_str(&e.empresa).unwrap());
    let mut tx = transaccion_de(&m.pool, id).await.unwrap();
    let filas: Vec<String> = sqlx::query_scalar(
        "SELECT cambios::text FROM usuarios.auditoria WHERE empresa_id = $1 AND entidad = 'invitacion'",
    )
    .bind(id.valor())
    .fetch_all(&mut *tx)
    .await
    .unwrap();
    assert_eq!(filas.len(), 1);
    for prohibido in [rosa.as_str(), "Rosa Quispe", token.as_str()] {
        assert!(!filas[0].contains(prohibido), "{} contiene {prohibido}", filas[0]);
    }
    assert!(filas[0].contains("\"acceso\": \"google\"") || filas[0].contains("\"acceso\":\"google\""));
}

// Aceptación: 013-R8
#[tokio::test]
async fn con_contrasena_se_crea_la_cuenta_en_keycloak_con_la_cuenta_de_servicio() {
    let Some(m) = mundo(true).await else { return };
    let e = escenario(&m.app).await;
    let rosa = correo("rosa");
    let (s, inv) = invitar(&m, &e, &rosa, "Marketing", "contrasena").await;
    assert_eq!(s, StatusCode::CREATED, "{inv}");
    let llamadas = m.kc.lock().unwrap().clone();
    assert_eq!(llamadas[0], "POST /realms/crm/protocol/openid-connect/token");
    assert_eq!(llamadas[1], "POST /admin/realms/crm/users");
    assert!(
        llamadas[2].starts_with("PUT /admin/realms/crm/users/")
            && llamadas[2].ends_with("/execute-actions-email")
    );
    assert_eq!(llamadas.len(), 3, "{llamadas:?}");
    // Y además sale el correo de la invitación por notificaciones.
    assert_eq!(correos_a(&m.pool, &e.empresa, &rosa).await.len(), 1);
}

#[tokio::test]
async fn sin_cuenta_de_servicio_el_acceso_con_contrasena_da_503_y_con_google_funciona() {
    let Some(m) = mundo(false).await else { return };
    let e = escenario(&m.app).await;
    let (s, v) = invitar(&m, &e, &correo("rosa"), "Marketing", "contrasena").await;
    assert_eq!(s, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(v["error"]["codigo"], "cuentas_no_configuradas");
    assert_eq!(
        invitar(&m, &e, &correo("juan"), "Marketing", "google").await.0,
        StatusCode::CREATED
    );
}

// Seguridad: sin `invitaciones:manejar` es 403 en las cuatro rutas, de otra empresa es 404, y no se guarda ni se manda nada.
#[tokio::test]
async fn sin_el_permiso_es_403_y_de_otra_empresa_es_404_y_no_pasa_nada() {
    let Some(m) = mundo(true).await else { return };
    let e = escenario(&m.app).await;
    let otra = escenario(&m.app).await;
    let rosa = correo("rosa");
    let (_, inv) = invitar(&m, &e, &rosa, "Marketing", "google").await;
    let id = inv["id"].as_str().unwrap().to_owned();
    let llamadas_antes = m.kc.lock().unwrap().len();
    let nuevo = correo("nuevo");
    let cuerpo = json!({"correo": nuevo, "nombre": "Nuevo", "rol_id": rol(&m.app, &e.empresa, "Marketing").await, "acceso": "contrasena"});
    let rutas = [
        (Method::POST, e.url(), Some(cuerpo.clone())),
        (Method::GET, e.url(), None),
        (Method::POST, format!("{}/{id}/reenviar", e.url()), None),
        (Method::POST, format!("{}/{id}/anular", e.url()), None),
    ];
    for (metodo, ruta, cuerpo) in rutas {
        // Gerencia no tiene el permiso: 403.
        let (s, ..) = pedir_como(
            &m.app,
            Some(&e.como_gerencia()),
            metodo.clone(),
            &ruta,
            cuerpo.clone(),
        )
        .await;
        assert_eq!(s, StatusCode::FORBIDDEN, "{metodo} {ruta}");
        // El Administrador de OTRA empresa no ve ni que existe: 404.
        let (s, ..) = pedir_como(
            &m.app,
            Some(&otra.como_admin()),
            metodo.clone(),
            &ruta,
            cuerpo.clone(),
        )
        .await;
        assert_eq!(s, StatusCode::NOT_FOUND, "{metodo} {ruta}");
        // Quien no es de ninguna empresa, tampoco.
        let (s, ..) = pedir_como(
            &m.app,
            Some(&format!("persona:{}", correo("nadie"))),
            metodo.clone(),
            &ruta,
            cuerpo.clone(),
        )
        .await;
        assert_eq!(s, StatusCode::NOT_FOUND, "{metodo} {ruta}");
        // Sin sesión: 401.
        let (s, ..) = pedir_como(&m.app, None, metodo.clone(), &ruta, cuerpo).await;
        assert_eq!(s, StatusCode::UNAUTHORIZED, "{metodo} {ruta}");
    }
    // La invitación del Administrador sigue pendiente y nada nuevo salió.
    assert_eq!(
        de_la_invitacion(&m.pool, &e.empresa, &id, "estado").await,
        "pendiente"
    );
    assert_eq!(
        correos_a(&m.pool, &e.empresa, &rosa).await.len(),
        1,
        "no se reenvió"
    );
    assert!(correos_a(&m.pool, &e.empresa, &nuevo).await.is_empty());
    assert_eq!(m.kc.lock().unwrap().len(), llamadas_antes, "Keycloak no se tocó");
    // Una invitación de la empresa 1 con la ruta de la empresa 2 tampoco aparece, ni siquiera para su Administrador.
    let (s, ..) = pedir_como(
        &m.app,
        Some(&otra.como_admin()),
        Method::POST,
        &format!("{}/{id}/anular", otra.url()),
        None,
    )
    .await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    assert_eq!(
        de_la_invitacion(&m.pool, &e.empresa, &id, "estado").await,
        "pendiente"
    );
}

#[tokio::test]
async fn admin_plataforma_tambien_invita_y_los_datos_malos_dan_422_o_409() {
    let Some(m) = mundo(false).await else { return };
    let e = escenario(&m.app).await;
    let rosa = correo("rosa");
    let rol_id = rol(&m.app, &e.empresa, "Marketing").await;
    let (s, ..) = pedir(
        &m.app,
        Method::POST,
        &e.url(),
        Some(json!({"correo": rosa, "nombre": "Rosa Quispe", "rol_id": rol_id, "acceso": "google"})),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED);
    // Una segunda pendiente para el mismo correo: 409 invitacion_pendiente.
    let (s, v) = invitar(&m, &e, &rosa.to_uppercase(), "Marketing", "google").await;
    assert_eq!(
        (s, v["error"]["codigo"].as_str()),
        (StatusCode::CONFLICT, Some("invitacion_pendiente"))
    );
    // Quien ya está en la empresa: 409 ya_existe.
    let (s, v) = invitar(&m, &e, &e.gerencia, "Marketing", "google").await;
    assert_eq!(
        (s, v["error"]["codigo"].as_str()),
        (StatusCode::CONFLICT, Some("ya_existe"))
    );
    // Datos malos: correo, nombre, acceso y rol de otra empresa.
    let otra = escenario(&m.app).await;
    let rol_ajeno = rol(&m.app, &otra.empresa, "Marketing").await;
    for (cuerpo, campo) in [
        (
            json!({"correo": "mal", "nombre": "Rosa", "rol_id": rol_id, "acceso": "google"}),
            "correo",
        ),
        (
            json!({"correo": correo("x"), "nombre": "R", "rol_id": rol_id, "acceso": "google"}),
            "nombre",
        ),
        (
            json!({"correo": correo("x"), "nombre": "Rosa", "rol_id": rol_id, "acceso": "huella"}),
            "acceso",
        ),
        (
            json!({"correo": correo("x"), "nombre": "Rosa", "rol_id": rol_ajeno, "acceso": "google"}),
            "rol_id",
        ),
    ] {
        let (s, v, _) = pedir_como(
            &m.app,
            Some(&e.como_admin()),
            Method::POST,
            &e.url(),
            Some(cuerpo),
        )
        .await;
        assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{campo}: {v}");
        assert_eq!(v["error"]["campo"], campo);
    }
    // Un campo de más no se acepta.
    let (s, ..) = pedir_como(
        &m.app,
        Some(&e.como_admin()),
        Method::POST,
        &e.url(),
        Some(json!({"correo": correo("x"), "nombre": "Rosa", "rol_id": rol_id, "acceso": "google", "token": "mio"})),
    )
    .await;
    assert!(s.is_client_error());
}

// Aceptación: 013-R7
#[tokio::test]
async fn aceptar_con_el_mismo_correo_verificado_crea_la_membresia_con_el_rol() {
    let Some(m) = mundo(false).await else { return };
    let e = escenario(&m.app).await;
    let rosa = correo("rosa");
    let (_, inv) = invitar(&m, &e, &rosa, "Marketing", "google").await;
    let token = ultimo_token(&m, &e.empresa, &rosa).await;
    let sesion = format!("persona:{rosa}");
    // Antes de aceptar, no es de ninguna empresa.
    let (_, yo, _) = pedir_como(&m.app, Some(&sesion), Method::GET, "/v1/yo", None).await;
    assert_eq!(yo["membresias"].as_array().unwrap().len(), 0);
    let (s, a) = aceptar(&m, Some(&sesion), &token).await;
    assert_eq!(s, StatusCode::OK, "{a}");
    assert_eq!(a["empresa_id"], e.empresa.as_str());
    assert_eq!(a["miembro"]["rol"]["nombre"], "Marketing");
    assert_eq!(a["miembro"]["estado"], "activa");
    assert_eq!(a["miembro"]["correo"], rosa.as_str());
    assert_eq!(a["miembro"]["nombre"], "Rosa Quispe");
    assert!(es_miembro(&m, &e.empresa, &rosa).await);
    // Con la misma sesión ya es de la empresa con ese rol (el enlace con Keycloak ocurre en el pedido siguiente).
    let (_, yo, _) = pedir_como(&m.app, Some(&sesion), Method::GET, "/v1/yo", None).await;
    assert_eq!(yo["membresias"][0]["rol"], "Marketing");
    assert_eq!(yo["membresias"][0]["activa"], true);
    // La invitación quedó aceptada y ya no figura entre las pendientes; su auditoría tiene `aceptar` y `agregar`.
    let id = inv["id"].as_str().unwrap();
    assert_eq!(
        de_la_invitacion(&m.pool, &e.empresa, id, "estado").await,
        "aceptada"
    );
    let (_, lista, _) = pedir_como(&m.app, Some(&e.como_admin()), Method::GET, &e.url(), None).await;
    assert!(lista.as_array().unwrap().is_empty());
    assert_eq!(auditorias(&m.pool, &e.empresa, "aceptar", "invitacion").await, 1);
    assert_eq!(
        auditorias(&m.pool, &e.empresa, "agregar", "membresia").await,
        3,
        "Administrador, Gerencia y Rosa"
    );
}

// Seguridad (013-R7): lo que no sirve da SIEMPRE el mismo 404, sin revelar por qué, y no crea ninguna membresía.
#[tokio::test]
async fn un_enlace_vencido_usado_anulado_o_de_otro_correo_no_sirve_y_todos_dan_el_mismo_error() {
    let Some(m) = mundo(false).await else { return };
    let e = escenario(&m.app).await;
    let rosa = correo("rosa");
    let sesion = format!("persona:{rosa}");
    let mut errores: Vec<(StatusCode, Value)> = Vec::new();

    // 1. Aceptar con el correo de OTRA persona (verificado) y con el mismo correo pero SIN verificar.
    let (_, inv) = invitar(&m, &e, &rosa, "Marketing", "google").await;
    let id = inv["id"].as_str().unwrap().to_owned();
    let t1 = ultimo_token(&m, &e.empresa, &rosa).await;
    errores.push(aceptar(&m, Some(&format!("persona:{}", correo("otra"))), &t1).await);
    errores.push(aceptar(&m, Some(&format!("sinverificar:{rosa}")), &t1).await);
    // 2. Un token que no existe y uno de largo imposible.
    errores.push(aceptar(&m, Some(&sesion), &"0".repeat(64)).await);
    errores.push(aceptar(&m, Some(&sesion), &"a".repeat(5000)).await);
    errores.push(aceptar(&m, Some(&sesion), "").await);
    assert!(!es_miembro(&m, &e.empresa, &rosa).await);
    assert_eq!(
        de_la_invitacion(&m.pool, &e.empresa, &id, "estado").await,
        "pendiente",
        "nada cambió"
    );

    // 3. Vencido: el plazo pasó.
    let eid = EmpresaId::desde(Uuid::parse_str(&e.empresa).unwrap());
    let mut tx = transaccion_de(&m.pool, eid).await.unwrap();
    sqlx::query("UPDATE usuarios.invitaciones SET expira_en = now() - interval '1 second' WHERE id = $1")
        .bind(Uuid::parse_str(&id).unwrap())
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    errores.push(aceptar(&m, Some(&sesion), &t1).await);
    assert!(!es_miembro(&m, &e.empresa, &rosa).await);
    // La vencida se reenvía y sirve el token nuevo; el viejo sigue sin servir.
    envejecer_el_envio(&m.pool, &e.empresa, &id).await;
    let (s, re, _) = pedir_como(
        &m.app,
        Some(&e.como_admin()),
        Method::POST,
        &format!("{}/{id}/reenviar", e.url()),
        None,
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{re}");
    let t2 = ultimo_token(&m, &e.empresa, &rosa).await;
    assert_ne!(t1, t2);
    errores.push(aceptar(&m, Some(&sesion), &t1).await);

    // 4. Usado: se acepta una vez y la segunda ya no.
    assert_eq!(aceptar(&m, Some(&sesion), &t2).await.0, StatusCode::OK);
    errores.push(aceptar(&m, Some(&sesion), &t2).await);

    // 5. Anulado.
    let juan = correo("juan");
    let (_, inv2) = invitar(&m, &e, &juan, "Marketing", "google").await;
    let t3 = ultimo_token(&m, &e.empresa, &juan).await;
    let id2 = inv2["id"].as_str().unwrap();
    let (s, ..) = pedir_como(
        &m.app,
        Some(&e.como_admin()),
        Method::POST,
        &format!("{}/{id2}/anular", e.url()),
        None,
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    errores.push(aceptar(&m, Some(&format!("persona:{juan}")), &t3).await);
    assert!(!es_miembro(&m, &e.empresa, &juan).await);

    // 6. Sin sesión: 401, que no es de la invitación sino de la API.
    assert_eq!(aceptar(&m, None, &t3).await.0, StatusCode::UNAUTHORIZED);

    // Todos los rechazos son idénticos: mismo estado y mismo cuerpo.
    assert!(errores.len() >= 9);
    for (s, cuerpo) in &errores {
        assert_eq!(*s, StatusCode::NOT_FOUND, "{cuerpo}");
        assert_eq!(cuerpo, &errores[0].1, "el mensaje no revela el motivo");
    }
}

// Aceptación: 013-R6
#[tokio::test]
async fn reenviar_cambia_el_token_anula_el_anterior_renueva_el_plazo_y_deja_auditoria() {
    let Some(m) = mundo(true).await else { return };
    let e = escenario(&m.app).await;
    let rosa = correo("rosa");
    let (_, inv) = invitar(&m, &e, &rosa, "Marketing", "contrasena").await;
    let id = inv["id"].as_str().unwrap().to_owned();
    let viejo = ultimo_token(&m, &e.empresa, &rosa).await;
    envejecer_el_envio(&m.pool, &e.empresa, &id).await;
    let (s, re, _) = pedir_como(
        &m.app,
        Some(&e.como_admin()),
        Method::POST,
        &format!("{}/{id}/reenviar", e.url()),
        None,
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{re}");
    assert_eq!(re["envios"], 2);
    let nuevo = ultimo_token(&m, &e.empresa, &rosa).await;
    assert_ne!(viejo, nuevo);
    assert_eq!(
        correos_a(&m.pool, &e.empresa, &rosa).await.len(),
        2,
        "dos correos: el envío y el reenvío"
    );
    // Con contraseña, Keycloak recibió otra vez el correo de acciones (la cuenta ya existía en el doble: se crea de nuevo, es idempotente).
    assert!(
        m.kc.lock()
            .unwrap()
            .iter()
            .filter(|l| l.ends_with("/execute-actions-email"))
            .count()
            >= 2
    );
    assert_eq!(auditorias(&m.pool, &e.empresa, "reenviar", "invitacion").await, 1);
    let sesion = format!("persona:{rosa}");
    assert_eq!(
        aceptar(&m, Some(&sesion), &viejo).await.0,
        StatusCode::NOT_FOUND,
        "el token anterior dejó de servir"
    );
    assert_eq!(aceptar(&m, Some(&sesion), &nuevo).await.0, StatusCode::OK);
}

// Aceptación: 013-R6
#[tokio::test]
async fn anular_deja_la_invitacion_anulada_sin_borrarla_y_lo_cerrado_ya_no_cambia() {
    let Some(m) = mundo(false).await else { return };
    let e = escenario(&m.app).await;
    let rosa = correo("rosa");
    let (_, inv) = invitar(&m, &e, &rosa, "Marketing", "google").await;
    let id = inv["id"].as_str().unwrap().to_owned();
    let (s, a, _) = pedir_como(
        &m.app,
        Some(&e.como_admin()),
        Method::POST,
        &format!("{}/{id}/anular", e.url()),
        None,
    )
    .await;
    assert_eq!((s, a["estado"].as_str()), (StatusCode::OK, Some("anulada")));
    assert_eq!(
        de_la_invitacion(&m.pool, &e.empresa, &id, "estado").await,
        "anulada"
    );
    assert_eq!(auditorias(&m.pool, &e.empresa, "anular", "invitacion").await, 1);
    // Lo anulado ya no se reenvía ni se vuelve a anular (409), y una invitación que no existe es 404.
    for accion in ["reenviar", "anular"] {
        let (s, v, _) = pedir_como(
            &m.app,
            Some(&e.como_admin()),
            Method::POST,
            &format!("{}/{id}/{accion}", e.url()),
            None,
        )
        .await;
        assert_eq!(
            (s, v["error"]["codigo"].as_str()),
            (StatusCode::CONFLICT, Some("invitacion_cerrada")),
            "{accion}"
        );
    }
    let (s, ..) = pedir_como(
        &m.app,
        Some(&e.como_admin()),
        Method::POST,
        &format!("{}/{}/anular", e.url(), Uuid::new_v4()),
        None,
    )
    .await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    // Se puede volver a invitar al mismo correo (la anulada no cuenta como pendiente).
    assert_eq!(
        invitar(&m, &e, &rosa, "Marketing", "google").await.0,
        StatusCode::CREATED
    );
}

// Seguridad (013-R7): dos personas que aceptan el MISMO enlace a la vez: una gana, la otra recibe el error de siempre.
#[tokio::test]
async fn dos_aceptaciones_a_la_vez_dejan_una_sola_membresia() {
    let Some(m) = mundo(false).await else { return };
    let e = escenario(&m.app).await;
    let rosa = correo("rosa");
    invitar(&m, &e, &rosa, "Marketing", "google").await;
    let token = ultimo_token(&m, &e.empresa, &rosa).await;
    let sesion = format!("persona:{rosa}");
    let tareas: Vec<_> = (0..6)
        .map(|_| {
            let (app, sesion, token) = (m.app.clone(), sesion.clone(), token.clone());
            tokio::spawn(async move {
                let cuerpo = json!({"token": token});
                let (s, v, _) = pedir_como(
                    &app,
                    Some(&sesion),
                    Method::POST,
                    "/v1/invitaciones/aceptar",
                    Some(cuerpo),
                )
                .await;
                (s, v)
            })
        })
        .collect();
    let mut resultados = Vec::new();
    for t in tareas {
        resultados.push(t.await.unwrap());
    }
    let buenas = resultados.iter().filter(|(s, _)| *s == StatusCode::OK).count();
    assert_eq!(buenas, 1, "{resultados:?}");
    assert!(
        resultados
            .iter()
            .all(|(s, _)| *s == StatusCode::OK || *s == StatusCode::NOT_FOUND),
        "{resultados:?}"
    );
    assert_eq!(auditorias(&m.pool, &e.empresa, "aceptar", "invitacion").await, 1);
}

#[tokio::test]
async fn si_la_persona_ya_esta_en_la_empresa_al_aceptar_es_409_y_la_invitacion_sigue_pendiente() {
    let Some(m) = mundo(false).await else { return };
    let e = escenario(&m.app).await;
    let rosa = correo("rosa");
    let (_, inv) = invitar(&m, &e, &rosa, "Marketing", "google").await;
    let token = ultimo_token(&m, &e.empresa, &rosa).await;
    // Entre la invitación y el clic, alguien la agrega a mano.
    agregar(&m.app, &e.empresa, &rosa, "Gerencia").await;
    let (s, v) = aceptar(&m, Some(&format!("persona:{rosa}")), &token).await;
    assert_eq!(
        (s, v["error"]["codigo"].as_str()),
        (StatusCode::CONFLICT, Some("ya_existe"))
    );
    // Todo se deshizo: la invitación sigue pendiente y no se anotó `aceptar`.
    assert_eq!(
        de_la_invitacion(&m.pool, &e.empresa, inv["id"].as_str().unwrap(), "estado").await,
        "pendiente"
    );
    assert_eq!(auditorias(&m.pool, &e.empresa, "aceptar", "invitacion").await, 0);
}

// Aceptación: 013-R9
#[tokio::test]
async fn si_la_fila_de_auditoria_falla_la_invitacion_no_se_guarda_ni_se_acepta() {
    let Some(m) = mundo(false).await else { return };
    let e = escenario(&m.app).await;
    let escritura = EscrituraInvitacionesPg::nuevo(m.pool.clone());
    let eid = EmpresaId::desde(Uuid::parse_str(&e.empresa).unwrap());
    let rol_id = RolId::desde(Uuid::parse_str(&rol(&m.app, &e.empresa, "Marketing").await).unwrap());
    let rosa = correo("rosa");
    let nueva = NuevaInvitacion::validar(&rosa, "Rosa Quispe", "google").unwrap();
    let autor = Autor::equipo(&Actor {
        usuario: None,
        admin_plataforma: true,
        membresias: vec![],
    });
    let token = format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple());
    let alta = AltaInvitacion {
        nueva: &nueva,
        rol: rol_id,
        invitado_por: None,
        token: &token,
        expira_en: OffsetDateTime::now_utc() + time::Duration::days(7),
        ahora: OffsetDateTime::now_utc(),
        facultad: Facultad::ConAdministrador,
    };
    // Un id de pedido que la tabla de auditoría rechaza: el INSERT de la fila falla y la invitación también.
    let malo = "x".repeat(plataforma::auditoria::MAXIMO_ID_PEDIDO + 1);
    let r = plataforma::auditoria::con_id_de_pedido(malo.clone(), escritura.crear(&autor, eid, &alta)).await;
    assert!(r.is_err(), "si la fila falla, el cambio falla");
    let (_, lista, _) = pedir(&m.app, Method::GET, &e.url(), None).await;
    assert!(lista.as_array().unwrap().is_empty(), "no quedó la invitación");
    // Bien guardada, aceptar con la auditoría rota tampoco deja la membresía ni cambia el estado.
    let g = escritura.crear(&autor, eid, &alta).await.unwrap();
    let r = plataforma::auditoria::con_id_de_pedido(
        malo,
        escritura.aceptar(&g.invitacion, &token, OffsetDateTime::now_utc()),
    )
    .await;
    assert!(r.is_err());
    assert_eq!(
        de_la_invitacion(&m.pool, &e.empresa, &g.invitacion.id.to_string(), "estado").await,
        "pendiente"
    );
    assert!(!es_miembro(&m, &e.empresa, &rosa).await);
}

// Seguridad: la seguridad por fila y los permisos de la tabla.
#[tokio::test]
async fn la_base_no_deja_ver_borrar_ni_cambiar_lo_que_no_toca() {
    let Some(m) = mundo(false).await else { return };
    let e = escenario(&m.app).await;
    let otra = escenario(&m.app).await;
    let rosa = correo("rosa");
    let (_, inv) = invitar(&m, &e, &rosa, "Marketing", "google").await;
    let token = ultimo_token(&m, &e.empresa, &rosa).await;
    let id = Uuid::parse_str(inv["id"].as_str().unwrap()).unwrap();
    let eid = EmpresaId::desde(Uuid::parse_str(&e.empresa).unwrap());
    let oid = EmpresaId::desde(Uuid::parse_str(&otra.empresa).unwrap());
    // Sin empresa fijada, ninguna fila.
    let n: i64 = sqlx::query_scalar("SELECT count(*) FROM usuarios.invitaciones")
        .fetch_one(&m.pool)
        .await
        .unwrap();
    assert_eq!(n, 0, "sin empresa fijada no se ve nada");
    // Con OTRA empresa fijada, tampoco.
    let mut tx = transaccion_de(&m.pool, oid).await.unwrap();
    let n: i64 = sqlx::query_scalar("SELECT count(*) FROM usuarios.invitaciones WHERE id = $1")
        .bind(id)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    assert_eq!(n, 0, "lo ajeno no se ve");
    // Escribir en nombre de otra empresa es rechazado por la política.
    let r = sqlx::query(
        "INSERT INTO usuarios.invitaciones (empresa_id, email, nombre, rol_id, acceso, token_hash, expira_en)
         VALUES ($1, 'x@y.pe', 'Nadie', gen_random_uuid(), 'google', repeat('a', 64), now())",
    )
    .bind(eid.valor())
    .execute(&mut *tx)
    .await;
    assert!(r.is_err(), "no se escribe en otra empresa");
    drop(tx);
    // La política `por_token` deja ver la fila de ese token y solo esa; con otro hash, nada.
    let hash: String = sqlx::query_scalar("SELECT encode(sha256(convert_to($1, 'UTF8')), 'hex')")
        .bind(&token)
        .fetch_one(&m.pool)
        .await
        .unwrap();
    let mut tx = m.pool.begin().await.unwrap();
    sqlx::query("SELECT set_config('app.token_hash', $1, true)")
        .bind(&hash)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    let n: i64 = sqlx::query_scalar("SELECT count(*) FROM usuarios.invitaciones")
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    assert_eq!(n, 1);
    // Y esa política es SOLO de lectura: con ella no se escribe nada.
    let r =
        sqlx::query("UPDATE usuarios.invitaciones SET estado = 'anulada', anulada_en = now() WHERE id = $1")
            .bind(id)
            .execute(&mut *tx)
            .await
            .unwrap();
    assert_eq!(r.rows_affected(), 0, "por_token no deja escribir");
    drop(tx);
    let mut tx = m.pool.begin().await.unwrap();
    sqlx::query("SELECT set_config('app.token_hash', $1, true)")
        .bind("0".repeat(64))
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    let n: i64 = sqlx::query_scalar("SELECT count(*) FROM usuarios.invitaciones")
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    assert_eq!(n, 0, "otro hash no ve nada");
    drop(tx);
    // Mínimo privilegio: sin DELETE, y solo se actualizan las columnas que cambian (no el correo ni el rol).
    let mut tx = transaccion_de(&m.pool, eid).await.unwrap();
    let r = sqlx::query("DELETE FROM usuarios.invitaciones WHERE id = $1")
        .bind(id)
        .execute(&mut *tx)
        .await;
    assert!(r.is_err(), "crm_app no borra invitaciones");
    drop(tx);
    for columna in [
        "email = 'otro@y.pe'",
        "rol_id = gen_random_uuid()",
        "empresa_id = gen_random_uuid()",
        "nombre = 'Otro'",
    ] {
        let mut tx = transaccion_de(&m.pool, eid).await.unwrap();
        let r = sqlx::query(sqlx::AssertSqlSafe(format!(
            "UPDATE usuarios.invitaciones SET {columna} WHERE id = $1"
        )))
        .bind(id)
        .execute(&mut *tx)
        .await;
        assert!(r.is_err(), "crm_app no cambia {columna}");
    }
    // Y la auditoría sigue sin UPDATE ni DELETE.
    let mut tx = transaccion_de(&m.pool, eid).await.unwrap();
    assert!(
        sqlx::query("DELETE FROM usuarios.auditoria")
            .execute(&mut *tx)
            .await
            .is_err()
    );
}

// Seguridad (013-R8): la cuenta de servicio no puede nada fuera de manejar usuarios del realm. El Keycloak de mentira
// responde 403 a todo lo demás; el cliente solo llama a usuarios del realm `crm` (la prueba real, con el Keycloak de verdad, está
// en `scripts/e2e.sh`, sección «Invitaciones»).
#[tokio::test]
async fn el_backend_solo_pide_usuarios_del_realm_a_keycloak() {
    let Some(m) = mundo(true).await else { return };
    let e = escenario(&m.app).await;
    invitar(&m, &e, &correo("rosa"), "Marketing", "contrasena").await;
    let (_, re, _) = pedir_como(&m.app, Some(&e.como_admin()), Method::GET, &e.url(), None).await;
    let id = re[0]["id"].as_str().unwrap().to_owned();
    envejecer_el_envio(&m.pool, &e.empresa, &id).await;
    pedir_como(
        &m.app,
        Some(&e.como_admin()),
        Method::POST,
        &format!("{}/{id}/reenviar", e.url()),
        None,
    )
    .await;
    for l in m.kc.lock().unwrap().iter() {
        let ok = l.ends_with("/protocol/openid-connect/token") || l.contains(" /admin/realms/crm/users");
        assert!(ok, "llamada fuera de los usuarios del realm: {l}");
        assert!(!l.starts_with("DELETE"), "{l}");
    }
}

/// Le da a Gerencia (que no tiene ninguno de los dos) `invitaciones:manejar`, con el `PUT …/permisos` del Administrador de la
/// empresa que conserva los permisos que ya tenía.
async fn dar_invitaciones_a_gerencia(m: &Mundo, e: &Escenario) {
    let gerencia = rol(&m.app, &e.empresa, "Gerencia").await;
    let ruta = format!("/v1/empresas/{}/roles/{gerencia}/permisos", e.empresa);
    let (_, actual, _) = pedir(&m.app, Method::GET, &ruta, None).await;
    let mut permisos = actual["permisos"].as_array().unwrap().clone();
    permisos.push(json!("invitaciones:manejar"));
    let (s, r, _) = pedir_como(
        &m.app,
        Some(&e.como_admin()),
        Method::PUT,
        &ruta,
        Some(json!({"version": actual["version"], "permisos": permisos})),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{r}");
}

// Aceptación: 013-R13
// Seguridad: quien solo tiene invitaciones:manejar no invita a nadie como Administrador (issue #45).
#[tokio::test]
async fn quien_solo_maneja_invitaciones_no_invita_administradores_pero_si_los_demas_roles() {
    let Some(m) = mundo(true).await else { return };
    let e = escenario(&m.app).await;
    dar_invitaciones_a_gerencia(&m, &e).await;
    let invitar_como = |token: String, correo: String, rol_id: String| {
        let (app, url) = (m.app.clone(), e.url());
        async move {
            let cuerpo =
                json!({"correo": correo, "nombre": "Rosa Quispe", "rol_id": rol_id, "acceso": "contrasena"});
            let (s, v, _) = pedir_como(&app, Some(&token), Method::POST, &url, Some(cuerpo)).await;
            (s, v)
        }
    };
    let administrador = rol(&m.app, &e.empresa, "Administrador").await;
    let marketing = rol(&m.app, &e.empresa, "Marketing").await;
    // El camino que falla: 403 `solo_administrador`, y no se guarda, ni se manda correo, ni se llama a Keycloak.
    let kc_antes = m.kc.lock().unwrap().len();
    let luis = correo("luis");
    let (s, v) = invitar_como(e.como_gerencia(), luis.clone(), administrador.clone()).await;
    assert_eq!(
        (s, v["error"]["codigo"].as_str()),
        (StatusCode::FORBIDDEN, Some("solo_administrador")),
        "{v}"
    );
    assert!(correos_a(&m.pool, &e.empresa, &luis).await.is_empty());
    assert_eq!(m.kc.lock().unwrap().len(), kc_antes, "no se llamó a Keycloak");
    let (_, lista, _) = pedir_como(&m.app, Some(&e.como_admin()), Method::GET, &e.url(), None).await;
    assert!(lista.as_array().unwrap().is_empty(), "no quedó la invitación");
    assert_eq!(auditorias(&m.pool, &e.empresa, "invitar", "invitacion").await, 0);
    // Los demás roles sí los invita Gerencia; el Administrador de la empresa y admin-plataforma, también el Administrador.
    let (s, v) = invitar_como(e.como_gerencia(), correo("ana"), marketing).await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    for (token, quien) in [(e.como_admin(), "jefa"), (ADMIN.to_owned(), "jefe")] {
        let (s, v) = invitar_como(token, correo(quien), administrador.clone()).await;
        assert_eq!(s, StatusCode::CREATED, "{v}");
        assert_eq!(v["rol"]["nombre"], "Administrador");
    }
}

// Aceptación: 013-R13
// Seguridad: quien solo tiene invitaciones:manejar no reenvía una invitación de Administrador: 403, y ni cambia el token, ni sale
// correo, ni queda auditoría. Las de los demás roles sí las reenvía.
#[tokio::test]
async fn quien_solo_maneja_invitaciones_no_reenvia_las_de_administrador() {
    let Some(m) = mundo(false).await else { return };
    let e = escenario(&m.app).await;
    dar_invitaciones_a_gerencia(&m, &e).await;
    let (jefa, ana) = (correo("jefa"), correo("ana"));
    let (_, de_admin) = invitar(&m, &e, &jefa, "Administrador", "google").await;
    let (_, de_marketing) = invitar(&m, &e, &ana, "Marketing", "google").await;
    let (de_admin, de_marketing) = (
        de_admin["id"].as_str().unwrap().to_owned(),
        de_marketing["id"].as_str().unwrap().to_owned(),
    );
    for id in [&de_admin, &de_marketing] {
        envejecer_el_envio(&m.pool, &e.empresa, id).await;
    }
    let reenviar = |sesion: String, id: String| {
        let (app, ruta) = (m.app.clone(), format!("{}/{id}/reenviar", e.url()));
        async move {
            let (s, v, _) = pedir_como(&app, Some(&sesion), Method::POST, &ruta, None).await;
            (s, v["error"]["codigo"].as_str().map(str::to_owned))
        }
    };
    let hash_antes = de_la_invitacion(&m.pool, &e.empresa, &de_admin, "token_hash").await;
    // El camino que falla: 403 `solo_administrador` y nada cambia.
    assert_eq!(
        reenviar(e.como_gerencia(), de_admin.clone()).await,
        (StatusCode::FORBIDDEN, Some("solo_administrador".into()))
    );
    assert_eq!(
        de_la_invitacion(&m.pool, &e.empresa, &de_admin, "token_hash").await,
        hash_antes
    );
    assert_eq!(
        de_la_invitacion(&m.pool, &e.empresa, &de_admin, "envios").await,
        "1"
    );
    assert_eq!(
        correos_a(&m.pool, &e.empresa, &jefa).await.len(),
        1,
        "no salió otro correo"
    );
    assert_eq!(auditorias(&m.pool, &e.empresa, "reenviar", "invitacion").await, 0);
    // La de Marketing sí la reenvía Gerencia; la de Administrador, el Administrador de la empresa.
    assert_eq!(
        reenviar(e.como_gerencia(), de_marketing).await,
        (StatusCode::OK, None)
    );
    assert_eq!(
        reenviar(e.como_admin(), de_admin.clone()).await,
        (StatusCode::OK, None)
    );
    assert_eq!(correos_a(&m.pool, &e.empresa, &jefa).await.len(), 2);
}

// Aceptación: 013-R6
// Seguridad: aceptar exige, en el mismo `UPDATE`, que el hash guardado sea el del token con que se acepta: si un reenvío cambió el
// token entre buscar la invitación y aceptarla, el token anterior ya no sirve (la búsqueda sola no lo cubre).
#[tokio::test]
async fn tras_un_reenvio_el_token_anterior_no_acepta_aunque_ya_se_hubiera_buscado() {
    let Some(m) = mundo(false).await else { return };
    let e = escenario(&m.app).await;
    let escritura = EscrituraInvitacionesPg::nuevo(m.pool.clone());
    let eid = EmpresaId::desde(Uuid::parse_str(&e.empresa).unwrap());
    let rol_id = RolId::desde(Uuid::parse_str(&rol(&m.app, &e.empresa, "Marketing").await).unwrap());
    let rosa = correo("rosa");
    let nueva = NuevaInvitacion::validar(&rosa, "Rosa Quispe", "google").unwrap();
    let autor = Autor::equipo(&Actor {
        usuario: None,
        admin_plataforma: true,
        membresias: vec![],
    });
    let nuevo_token = || format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple());
    let (viejo, nuevo) = (nuevo_token(), nuevo_token());
    let ahora = OffsetDateTime::now_utc();
    let alta = AltaInvitacion {
        nueva: &nueva,
        rol: rol_id,
        invitado_por: None,
        token: &viejo,
        expira_en: ahora + time::Duration::days(7),
        ahora,
        facultad: Facultad::ConAdministrador,
    };
    // La invitación ya buscada con el token viejo (lo que hace el caso de uso antes de aceptar) y, mientras, un reenvío.
    let buscada = escritura.crear(&autor, eid, &alta).await.unwrap().invitacion;
    let despues = ahora + time::Duration::minutes(2);
    let reenvio = Reenvio {
        token: &nuevo,
        expira_en: despues + time::Duration::days(7),
        ahora: despues,
        facultad: Facultad::ConAdministrador,
    };
    escritura
        .reenviar(&autor, eid, buscada.id, &reenvio)
        .await
        .unwrap();
    // El camino que falla: con el token viejo no acepta, y la invitación sigue pendiente y sin membresía.
    let r = escritura.aceptar(&buscada, &viejo, despues).await;
    assert_eq!(r.unwrap_err(), ErrorGuardarInvitacion::NoPendiente);
    let id = buscada.id.to_string();
    assert_eq!(
        de_la_invitacion(&m.pool, &e.empresa, &id, "estado").await,
        "pendiente"
    );
    assert!(!es_miembro(&m, &e.empresa, &rosa).await);
    // Con el nuevo, sí.
    escritura.aceptar(&buscada, &nuevo, despues).await.unwrap();
    assert_eq!(
        de_la_invitacion(&m.pool, &e.empresa, &id, "estado").await,
        "aceptada"
    );
}

// Aceptación: 013-R14
// Seguridad: reenviar tiene tope de 5 envíos y un minuto entre envíos, y al pasarse no sale correo ni llamada a Keycloak.
#[tokio::test]
async fn reenviar_tiene_tope_de_cinco_envios_y_un_minuto_y_al_pasarse_no_sale_nada() {
    let Some(m) = mundo(true).await else { return };
    let e = escenario(&m.app).await;
    let rosa = correo("rosa");
    let (_, inv) = invitar(&m, &e, &rosa, "Marketing", "contrasena").await;
    let id = inv["id"].as_str().unwrap().to_owned();
    let ruta = format!("{}/{id}/reenviar", e.url());
    let reenviar = || async {
        let (s, v, _) = pedir_como(&m.app, Some(&e.como_admin()), Method::POST, &ruta, None).await;
        (
            s,
            v["error"]["codigo"].as_str().map(str::to_owned),
            v["envios"].as_i64(),
        )
    };
    let salidas = || async {
        (
            correos_a(&m.pool, &e.empresa, &rosa).await.len(),
            m.kc.lock().unwrap().len(),
        )
    };
    assert_eq!(salidas().await.0, 1);
    // Al instante: 429 `envio_muy_reciente` y no sale nada.
    let antes = salidas().await;
    assert_eq!(
        reenviar().await,
        (
            StatusCode::TOO_MANY_REQUESTS,
            Some("envio_muy_reciente".into()),
            None
        )
    );
    assert_eq!(salidas().await, antes);
    // Pasado el minuto, los envíos 2 a 5 salen.
    for esperado in 2..=i64::from(MAX_ENVIOS_POR_INVITACION) {
        envejecer_el_envio(&m.pool, &e.empresa, &id).await;
        assert_eq!(reenviar().await, (StatusCode::OK, None, Some(esperado)));
    }
    assert_eq!(correos_a(&m.pool, &e.empresa, &rosa).await.len(), 5);
    // El sexto no sale, por mucho que se espere: 429 `demasiados_envios`.
    let antes = salidas().await;
    envejecer_el_envio(&m.pool, &e.empresa, &id).await;
    assert_eq!(
        reenviar().await,
        (
            StatusCode::TOO_MANY_REQUESTS,
            Some("demasiados_envios".into()),
            None
        )
    );
    assert_eq!(salidas().await, antes);
    assert_eq!(de_la_invitacion(&m.pool, &e.empresa, &id, "envios").await, "5");
}

// Aceptación: 013-R14
// Seguridad: seis reenvíos a la vez dejan pasar uno solo: el tope de un minuto aguanta pedidos simultáneos.
#[tokio::test]
async fn seis_reenvios_a_la_vez_dejan_pasar_uno_solo() {
    let Some(m) = mundo(false).await else { return };
    let e = escenario(&m.app).await;
    let rosa = correo("rosa");
    let (_, inv) = invitar(&m, &e, &rosa, "Marketing", "google").await;
    let id = inv["id"].as_str().unwrap().to_owned();
    envejecer_el_envio(&m.pool, &e.empresa, &id).await;
    let tareas: Vec<_> = (0..6)
        .map(|_| {
            let (app, token, ruta) = (
                m.app.clone(),
                e.como_admin(),
                format!("{}/{id}/reenviar", e.url()),
            );
            tokio::spawn(async move {
                let (s, v, _) = pedir_como(&app, Some(&token), Method::POST, &ruta, None).await;
                (s, v["error"]["codigo"].as_str().map(str::to_owned))
            })
        })
        .collect();
    let mut resultados = Vec::new();
    for t in tareas {
        resultados.push(t.await.unwrap());
    }
    let buenos = resultados.iter().filter(|(s, _)| *s == StatusCode::OK).count();
    assert_eq!(buenos, 1, "{resultados:?}");
    assert!(
        resultados
            .iter()
            .filter(|(s, _)| *s != StatusCode::OK)
            .all(|r| *r == (StatusCode::TOO_MANY_REQUESTS, Some("envio_muy_reciente".into()))),
        "{resultados:?}"
    );
    assert_eq!(de_la_invitacion(&m.pool, &e.empresa, &id, "envios").await, "2");
    assert_eq!(
        correos_a(&m.pool, &e.empresa, &rosa).await.len(),
        2,
        "el primero y un solo reenvío"
    );
}

// Aceptación: 013-R14
// Seguridad: una empresa crea como máximo 50 invitaciones por día, y al pasarse no sale correo ni llamada a Keycloak.
#[tokio::test]
async fn la_invitacion_cincuenta_y_una_del_dia_da_429_y_no_manda_nada() {
    let Some(m) = mundo(true).await else { return };
    let e = escenario(&m.app).await;
    for n in 0..MAX_INVITACIONES_POR_VENTANA {
        let (s, v) = invitar(&m, &e, &correo(&format!("p{n}")), "Marketing", "google").await;
        assert_eq!(s, StatusCode::CREATED, "{n}: {v}");
    }
    let una_mas = correo("una-mas");
    let kc_antes = m.kc.lock().unwrap().len();
    let (s, v) = invitar(&m, &e, &una_mas, "Marketing", "contrasena").await;
    assert_eq!(
        (s, v["error"]["codigo"].as_str()),
        (StatusCode::TOO_MANY_REQUESTS, Some("demasiadas_invitaciones")),
        "{v}"
    );
    assert!(correos_a(&m.pool, &e.empresa, &una_mas).await.is_empty());
    assert_eq!(m.kc.lock().unwrap().len(), kc_antes, "no se llamó a Keycloak");
    // Otra empresa no se ve afectada.
    let otra = escenario(&m.app).await;
    assert_eq!(
        invitar(&m, &otra, &correo("x"), "Marketing", "google").await.0,
        StatusCode::CREATED
    );
}

// Aceptación: 013-R14
// Seguridad: 60 altas a la vez de una misma empresa dejan exactamente 50: contar sin candado dejaría pasar de más.
#[tokio::test]
async fn sesenta_altas_a_la_vez_dejan_exactamente_cincuenta() {
    let Some(m) = mundo(false).await else { return };
    let e = escenario(&m.app).await;
    let escritura = EscrituraInvitacionesPg::nuevo(m.pool.clone());
    let eid = EmpresaId::desde(Uuid::parse_str(&e.empresa).unwrap());
    let rol_id = RolId::desde(Uuid::parse_str(&rol(&m.app, &e.empresa, "Marketing").await).unwrap());
    let ahora = OffsetDateTime::now_utc();
    let tareas: Vec<_> = (0..60)
        .map(|n| {
            let escritura = escritura.clone();
            let correo = correo(&format!("c{n}"));
            tokio::spawn(async move {
                let nueva = NuevaInvitacion::validar(&correo, "Rosa Quispe", "google").unwrap();
                let autor = Autor::equipo(&Actor {
                    usuario: None,
                    admin_plataforma: true,
                    membresias: vec![],
                });
                let alta = AltaInvitacion {
                    nueva: &nueva,
                    rol: rol_id,
                    invitado_por: None,
                    token: &format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple()),
                    expira_en: ahora + time::Duration::days(7),
                    ahora,
                    facultad: Facultad::ConAdministrador,
                };
                escritura.crear(&autor, eid, &alta).await.map(|_| ())
            })
        })
        .collect();
    let mut buenas = 0;
    for t in tareas {
        match t.await.unwrap() {
            Ok(()) => buenas += 1,
            Err(r) => assert_eq!(
                r,
                ErrorGuardarInvitacion::Tope(TopeDeCorreo::DemasiadasInvitaciones),
                "solo el tope puede rechazarlas"
            ),
        }
    }
    assert_eq!(buenas, 50);
    let (_, lista, _) = pedir_como(&m.app, Some(&e.como_admin()), Method::GET, &e.url(), None).await;
    assert_eq!(lista.as_array().unwrap().len(), 50);
}
