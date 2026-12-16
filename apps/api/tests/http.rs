//! Pruebas de integración: pedidos HTTP reales a la aplicación completa contra PostgreSQL 18 de prueba
//! (`scripts/bd-prueba.sh`) y un Keycloak de mentira (`comun`). Recorren los requisitos de specs/001-empresas-usuarios
//! y specs/003-login-keycloak.
//!
//! Necesitan `TEST_DATABASE_URL` (crm_app) y `TEST_DATABASE_URL_MIGRACIONES` (dueño de las tablas). Sin ella se saltan, salvo con `EXIGIR_BD=1` (lo pone `scripts/verificar.sh`), que
//! las hace fallar: así no pasan en silencio sin haber corrido.
#![allow(clippy::unwrap_used)]

mod comun;

use axum::Router;
use axum::http::{Method, StatusCode};
use comun::{agregar, app_con, correo, crear_empresa, pedir, pedir_como, rol, slug};
use serde_json::{Value, json};
use uuid::Uuid;

/// La aplicación conectada a la base de prueba, ya migrada, con un Keycloak de mentira que responde.
async fn app() -> Option<(Router, sqlx::PgPool)> {
    let keycloak = comun::keycloak().await;
    app_con(keycloak).await
}

/// RUC de 11 dígitos distinto en cada llamada.
fn ruc() -> String {
    format!("20{:09}", Uuid::new_v4().as_u128() % 1_000_000_000)
}

#[tokio::test]
async fn empresas_crear_ver_editar_y_estados() {
    let Some((app, _)) = app().await else { return };
    // Aceptación: 001-R1, 003-H2-E1 — nace activa (la crea admin-plataforma), con zona de Lima, versión 1 y su dirección en Location.
    let (s, e, id_pedido) = pedir(
        &app,
        Method::POST,
        "/v1/empresas",
        Some(json!({"nombre": "  Escuela  Renaser ", "slug": slug()})),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED);
    // Aceptación: 001-R16 — todo pedido lleva su x-request-id.
    assert!(id_pedido.is_some(), "todo pedido lleva x-request-id");
    assert_eq!(
        (
            e["estado"].as_str(),
            e["zona_horaria"].as_str(),
            e["version"].as_i64()
        ),
        (Some("activa"), Some("America/Lima"), Some(1))
    );
    assert_eq!(e["nombre"], "Escuela Renaser");
    let id = e["id"].as_str().unwrap();
    // Aceptación: 001-R3 — verla.
    let (s, vista, _) = pedir(&app, Method::GET, &format!("/v1/empresas/{id}"), None).await;
    assert_eq!((s, vista["id"].as_str()), (StatusCode::OK, Some(id)));
    // Aceptación: 001-R4 — editar nombre, RUC y zona; la versión sube.
    let r = ruc();
    let cambio =
        json!({"version": 1, "nombre": "Escuela Renaser SAC", "ruc": r, "zona_horaria": "America/Bogota"});
    let (s, ed, _) = pedir(
        &app,
        Method::PATCH,
        &format!("/v1/empresas/{id}"),
        Some(cambio.clone()),
    )
    .await;
    assert_eq!(
        (s, ed["version"].as_i64(), ed["ruc"].as_str()),
        (StatusCode::OK, Some(2), Some(r.as_str()))
    );
    // Aceptación: 001-R14 — la misma edición con la versión vieja es conflicto.
    let (s, err, _) = pedir(&app, Method::PATCH, &format!("/v1/empresas/{id}"), Some(cambio)).await;
    assert_eq!(
        (s, err["error"]["codigo"].as_str()),
        (StatusCode::CONFLICT, Some("conflicto_version"))
    );
    // Aceptación: 001-R4 — el slug no se edita (campo desconocido = pedido mal formado).
    let (s, _, _) = pedir(
        &app,
        Method::PATCH,
        &format!("/v1/empresas/{id}"),
        Some(json!({"version": 2, "slug": "otro"})),
    )
    .await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    // Aceptación: 001-R4 — "ruc": null lo quita.
    let (_, sin_ruc, _) = pedir(
        &app,
        Method::PATCH,
        &format!("/v1/empresas/{id}"),
        Some(json!({"version": 2, "ruc": null})),
    )
    .await;
    assert!(sin_ruc["ruc"].is_null());
    // Aceptación: 001-R5 — suspender dos veces no cambia nada la segunda; reactivar.
    let (_, s1, _) = pedir(&app, Method::POST, &format!("/v1/empresas/{id}/suspender"), None).await;
    let (_, s2, _) = pedir(&app, Method::POST, &format!("/v1/empresas/{id}/suspender"), None).await;
    assert_eq!(
        (
            s1["estado"].as_str(),
            s1["version"].as_i64(),
            s2["version"].as_i64()
        ),
        (Some("suspendida"), Some(4), Some(4))
    );
    let (_, a, _) = pedir(&app, Method::POST, &format!("/v1/empresas/{id}/activar"), None).await;
    assert_eq!(a["estado"], "activa");
}

#[tokio::test]
async fn empresas_slug_y_ruc_unicos_y_reintento_sin_duplicar() {
    let Some((app, pool)) = app().await else { return };
    let (s, r) = (slug(), ruc());
    let cuerpo = json!({"nombre": "Kelin", "slug": s, "ruc": r});
    let (primero, _, _) = pedir(&app, Method::POST, "/v1/empresas", Some(cuerpo.clone())).await;
    // Aceptación: 001-R15 — reintentar la misma creación no duplica: responde «ya existe».
    let (segundo, err, _) = pedir(&app, Method::POST, "/v1/empresas", Some(cuerpo)).await;
    assert_eq!((primero, segundo), (StatusCode::CREATED, StatusCode::CONFLICT));
    assert_eq!(err["error"]["codigo"], "ya_existe");
    let n: i64 = sqlx::query_scalar("SELECT count(*) FROM empresas.empresas WHERE slug = $1")
        .bind(&s)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(n, 1);
    // Aceptación: 001-R6 — el RUC tampoco se repite.
    let (s2, _, _) = pedir(
        &app,
        Method::POST,
        "/v1/empresas",
        Some(json!({"nombre": "Otra", "slug": slug(), "ruc": r})),
    )
    .await;
    assert_eq!(s2, StatusCode::CONFLICT);
}

#[tokio::test]
async fn empresas_errores_claros() {
    let Some((app, _)) = app().await else { return };
    // Aceptación: 001-R13 — dato inválido dice el campo.
    let (s, e, _) = pedir(
        &app,
        Method::POST,
        "/v1/empresas",
        Some(json!({"nombre": "Renaser", "slug": "Mal Slug"})),
    )
    .await;
    assert_eq!(
        (s, e["error"]["campo"].as_str()),
        (StatusCode::UNPROCESSABLE_ENTITY, Some("slug"))
    );
    // Una zona con buena forma que no existe la rechaza la base.
    let (s, e, _) = pedir(
        &app,
        Method::POST,
        "/v1/empresas",
        Some(json!({"nombre": "Renaser", "slug": slug(), "zona_horaria": "Marte/Olimpo"})),
    )
    .await;
    assert_eq!(
        (s, e["error"]["campo"].as_str()),
        (StatusCode::UNPROCESSABLE_ENTITY, Some("zona_horaria"))
    );
    // JSON roto y id con mala forma: 400. Lo que no existe: 404.
    let (s, _, _) = pedir(&app, Method::POST, "/v1/empresas", Some(json!("no es un objeto"))).await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    let (s, _, _) = pedir(&app, Method::GET, "/v1/empresas/no-es-un-id", None).await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    let (s, e, _) = pedir(
        &app,
        Method::GET,
        &format!("/v1/empresas/{}", Uuid::new_v4()),
        None,
    )
    .await;
    assert_eq!(
        (s, e["error"]["codigo"].as_str()),
        (StatusCode::NOT_FOUND, Some("no_existe"))
    );
    let (s, _, _) = pedir(&app, Method::GET, "/v1/empresas?estado=borrada", None).await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
}

#[tokio::test]
async fn empresas_lista_por_paginas_sin_repetir() {
    let Some((app, _)) = app().await else { return };
    // Aceptación: 001-R3 — la lista por páginas no repite empresas.
    for _ in 0..3 {
        crear_empresa(&app).await;
    }
    let (s, p1, _) = pedir(&app, Method::GET, "/v1/empresas?limite=2", None).await;
    assert_eq!((s, p1["datos"].as_array().unwrap().len()), (StatusCode::OK, 2));
    let siguiente = p1["siguiente"].as_str().unwrap();
    let (_, p2, _) = pedir(
        &app,
        Method::GET,
        &format!("/v1/empresas?limite=2&despues={siguiente}"),
        None,
    )
    .await;
    let ids1: Vec<&Value> = p1["datos"].as_array().unwrap().iter().map(|e| &e["id"]).collect();
    assert!(
        p2["datos"]
            .as_array()
            .unwrap()
            .iter()
            .all(|e| !ids1.contains(&&e["id"]))
    );
}

/// Los nombres de los roles de la empresa, los que devuelve `GET …/roles`, ordenados.
async fn nombres_de_roles(app: &Router, empresa: &str) -> Vec<String> {
    let (_, roles, _) = pedir(app, Method::GET, &format!("/v1/empresas/{empresa}/roles"), None).await;
    roles
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["nombre"].as_str().unwrap().to_owned())
        .collect()
}

#[tokio::test]
async fn crear_una_empresa_deja_sus_5_roles_base_y_se_puede_agregar_sin_listarlos_antes() {
    let Some((app, pool)) = app().await else { return };
    let a = crear_empresa(&app).await["id"].as_str().unwrap().to_owned();
    // Sin pedir `GET …/roles`: el id del rol se lee de la base, con la seguridad por fila fijada a la empresa.
    let mut tx = pool.begin().await.unwrap();
    sqlx::query("SELECT set_config('app.empresa_id', $1, true)")
        .bind(&a)
        .execute(&mut *tx)
        .await
        .unwrap();
    let marketing: Uuid = sqlx::query_scalar("SELECT id FROM usuarios.roles WHERE nombre = 'Marketing'")
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let (estado, m, _) = pedir(
        &app,
        Method::POST,
        &format!("/v1/empresas/{a}/usuarios"),
        Some(json!({"correo": correo("ana"), "nombre": "Ana", "rol_id": marketing})),
    )
    .await;
    assert_eq!(
        (estado, m["rol"]["nombre"].as_str()),
        (StatusCode::CREATED, Some("Marketing"))
    );
    assert_eq!(nombres_de_roles(&app, &a).await.len(), 5);
}

#[tokio::test]
async fn completar_los_roles_base_de_una_empresa_vieja_la_deja_con_los_5_sin_duplicados() {
    let Some((app, pool)) = app().await else { return };
    let url_dueno = std::env::var("TEST_DATABASE_URL_MIGRACIONES").unwrap();
    let dueno = plataforma::bd::conectar(&url_dueno, 2).await.unwrap();
    // Una empresa de antes de la spec 007: creada directo en la base, sin roles, y con uno solo de ellos a medias.
    let vieja: Uuid = sqlx::query_scalar(
        "INSERT INTO empresas.empresas (nombre, slug, zona_horaria) VALUES ('Vieja', $1, 'America/Lima') RETURNING id",
    )
    .bind(slug())
    .fetch_one(&dueno)
    .await
    .unwrap();
    let mut tx = dueno.begin().await.unwrap();
    sqlx::query("SELECT set_config('app.empresa_id', $1, true)")
        .bind(vieja.to_string())
        .execute(&mut *tx)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO usuarios.roles (empresa_id, nombre, es_sistema) VALUES ($1, 'Gerencia', true)
         ON CONFLICT ON CONSTRAINT roles_nombre_unico DO NOTHING",
    )
    .bind(vieja)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    dueno.close().await;
    // Se completa por las API (con el pool de la app) dos veces. No se afirma cuántos roles crea cada vuelta: otras pruebas
    // de este mismo archivo crean empresas y completan roles a la vez. Solo importa cómo queda la empresa vieja.
    crm_api::completar_roles_ahora(&pool).await.unwrap();
    crm_api::completar_roles_ahora(&pool).await.unwrap();
    // Queda con exactamente los 5 roles base, sin duplicados: los mismos que una empresa recién creada.
    let vieja = vieja.to_string();
    let nueva = crear_empresa(&app).await["id"].as_str().unwrap().to_owned();
    let mut de_la_vieja = nombres_de_roles(&app, &vieja).await;
    let mut de_la_nueva = nombres_de_roles(&app, &nueva).await;
    de_la_vieja.sort();
    de_la_nueva.sort();
    assert_eq!(de_la_nueva.len(), 5);
    assert_eq!(de_la_vieja, de_la_nueva);
    let sin_repetir: std::collections::HashSet<_> = de_la_vieja.iter().collect();
    assert_eq!(sin_repetir.len(), 5);
}

#[tokio::test]
async fn usuarios_roles_base_agregar_y_persona_unica() {
    let Some((app, _)) = app().await else { return };
    let a = crear_empresa(&app).await["id"].as_str().unwrap().to_owned();
    let b = crear_empresa(&app).await["id"].as_str().unwrap().to_owned();
    // Aceptación: 001-R2 — 5 roles base, sin repetirse al pedirlos otra vez.
    let (_, roles, _) = pedir(&app, Method::GET, &format!("/v1/empresas/{a}/roles"), None).await;
    let (_, otra_vez, _) = pedir(&app, Method::GET, &format!("/v1/empresas/{a}/roles"), None).await;
    assert_eq!(
        (
            roles.as_array().unwrap().len(),
            otra_vez.as_array().unwrap().len()
        ),
        (5, 5)
    );
    // Aceptación: 001-R7 — agregar; el correo se guarda en minúsculas.
    let correo = format!("Rosa.{}@Renaser.pe", &Uuid::new_v4().simple().to_string()[..8]);
    let alta = |rol: String| json!({"correo": correo, "nombre": "Rosa Quispe", "rol_id": rol});
    let (s, m, _) = pedir(
        &app,
        Method::POST,
        &format!("/v1/empresas/{a}/usuarios"),
        Some(alta(rol(&app, &a, "Marketing").await)),
    )
    .await;
    assert_eq!(
        (s, m["correo"].as_str(), m["rol"]["nombre"].as_str()),
        (
            StatusCode::CREATED,
            Some(correo.to_lowercase().as_str()),
            Some("Marketing")
        )
    );
    // Aceptación: 001-R7 — la misma persona en otra empresa es la misma persona.
    let (_, en_b, _) = pedir(
        &app,
        Method::POST,
        &format!("/v1/empresas/{b}/usuarios"),
        Some(alta(rol(&app, &b, "Gerencia").await)),
    )
    .await;
    assert_eq!(m["usuario_id"], en_b["usuario_id"]);
    // Aceptación: 001-R8 — una sola membresía por empresa.
    let (s, e, _) = pedir(
        &app,
        Method::POST,
        &format!("/v1/empresas/{a}/usuarios"),
        Some(alta(rol(&app, &a, "Gerencia").await)),
    )
    .await;
    assert_eq!(
        (s, e["error"]["codigo"].as_str()),
        (StatusCode::CONFLICT, Some("ya_existe"))
    );
    // Un rol de otra empresa no sirve.
    let (s, e, _) = pedir(&app, Method::POST, &format!("/v1/empresas/{a}/usuarios"),
        Some(json!({"correo": "otro@renaser.pe", "nombre": "Luis Paredes", "rol_id": rol(&app, &b, "Gerencia").await}))).await;
    assert_eq!(
        (s, e["error"]["campo"].as_str()),
        (StatusCode::UNPROCESSABLE_ENTITY, Some("rol_id"))
    );
}

#[tokio::test]
async fn usuarios_listar_ver_cambiar_rol_y_estados() {
    let Some((app, _)) = app().await else { return };
    let a = crear_empresa(&app).await["id"].as_str().unwrap().to_owned();
    let mk = rol(&app, &a, "Marketing").await;
    let mut ids = vec![];
    for n in 0..3 {
        let (_, m, _) = pedir(&app, Method::POST, &format!("/v1/empresas/{a}/usuarios"),
            Some(json!({"correo": format!("p{n}.{}@renaser.pe", Uuid::new_v4().simple()), "nombre": "Persona Prueba", "rol_id": mk}))).await;
        ids.push(m["usuario_id"].as_str().unwrap().to_owned());
    }
    // Aceptación: 001-R9 — lista por páginas y filtra por rol.
    let (_, p, _) = pedir(
        &app,
        Method::GET,
        &format!("/v1/empresas/{a}/usuarios?limite=2&rol_id={mk}"),
        None,
    )
    .await;
    assert_eq!(p["datos"].as_array().unwrap().len(), 2);
    assert!(p["siguiente"].is_string());
    // Aceptación: 001-R10 — cambiar el rol exige la versión.
    let u = &ids[0];
    let at = rol(&app, &a, "Atención al cliente").await;
    let (s, c, _) = pedir(
        &app,
        Method::PATCH,
        &format!("/v1/empresas/{a}/usuarios/{u}"),
        Some(json!({"version": 1, "rol_id": at})),
    )
    .await;
    assert_eq!(
        (s, c["rol"]["nombre"].as_str(), c["version"].as_i64()),
        (StatusCode::OK, Some("Atención al cliente"), Some(2))
    );
    let (s, _, _) = pedir(
        &app,
        Method::PATCH,
        &format!("/v1/empresas/{a}/usuarios/{u}"),
        Some(json!({"version": 1, "rol_id": mk})),
    )
    .await;
    assert_eq!(s, StatusCode::CONFLICT);
    // Aceptación: 001-R11 — suspender y reactivar la membresía; filtrar por estado.
    let (_, sus, _) = pedir(
        &app,
        Method::POST,
        &format!("/v1/empresas/{a}/usuarios/{u}/suspender"),
        None,
    )
    .await;
    assert_eq!(sus["estado"], "suspendida");
    let (_, solo_sus, _) = pedir(
        &app,
        Method::GET,
        &format!("/v1/empresas/{a}/usuarios?estado=suspendida"),
        None,
    )
    .await;
    assert_eq!(solo_sus["datos"].as_array().unwrap().len(), 1);
    let (_, act, _) = pedir(
        &app,
        Method::POST,
        &format!("/v1/empresas/{a}/usuarios/{u}/activar"),
        None,
    )
    .await;
    assert_eq!(act["estado"], "activa");
}

#[tokio::test]
async fn usuarios_empresa_suspendida_o_inexistente() {
    let Some((app, _)) = app().await else { return };
    let a = crear_empresa(&app).await["id"].as_str().unwrap().to_owned();
    let mk = rol(&app, &a, "Marketing").await;
    pedir(&app, Method::POST, &format!("/v1/empresas/{a}/suspender"), None).await;
    let (s, e, _) = pedir(
        &app,
        Method::POST,
        &format!("/v1/empresas/{a}/usuarios"),
        Some(json!({"correo": "rosa@renaser.pe", "nombre": "Rosa Quispe", "rol_id": mk})),
    )
    .await;
    assert_eq!(
        (s, e["error"]["codigo"].as_str()),
        (StatusCode::CONFLICT, Some("empresa_suspendida"))
    );
    // Leer sí se puede con la empresa suspendida.
    let (s, _, _) = pedir(&app, Method::GET, &format!("/v1/empresas/{a}/usuarios"), None).await;
    assert_eq!(s, StatusCode::OK);
    let (s, _, _) = pedir(
        &app,
        Method::GET,
        &format!("/v1/empresas/{}/roles", Uuid::new_v4()),
        None,
    )
    .await;
    assert_eq!(s, StatusCode::NOT_FOUND);
}

// Seguridad: una empresa no ve ni toca a las personas de otra, ni por la API ni por la seguridad por fila de la base.
#[tokio::test]
async fn usuarios_una_empresa_no_ve_ni_toca_a_otra() {
    let Some((app, pool)) = app().await else { return };
    let a = crear_empresa(&app).await["id"].as_str().unwrap().to_owned();
    let b = crear_empresa(&app).await["id"].as_str().unwrap().to_owned();
    let (_, m, _) = pedir(&app, Method::POST, &format!("/v1/empresas/{a}/usuarios"),
        Some(json!({"correo": format!("solo-a.{}@renaser.pe", Uuid::new_v4().simple()), "nombre": "Solo de A", "rol_id": rol(&app, &a, "Gerencia").await}))).await;
    let u = m["usuario_id"].as_str().unwrap();
    // Aceptación: 001-R12 — por la API, B no la ve ni la puede suspender.
    let (s, _, _) = pedir(&app, Method::GET, &format!("/v1/empresas/{b}/usuarios/{u}"), None).await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    let (s, _, _) = pedir(
        &app,
        Method::POST,
        &format!("/v1/empresas/{b}/usuarios/{u}/suspender"),
        None,
    )
    .await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    // Aceptación: 001-R12 — y en la base misma, sin empresa fijada, la seguridad por fila no deja ver ninguna membresía.
    let sin_empresa: i64 = sqlx::query_scalar("SELECT count(*) FROM usuarios.membresias")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(sin_empresa, 0);
    let mut tx = plataforma::bd::transaccion_de(&pool, kernel_id(&b))
        .await
        .unwrap();
    let desde_b: i64 = sqlx::query_scalar("SELECT count(*) FROM usuarios.membresias WHERE usuario_id = $1")
        .bind(Uuid::parse_str(u).unwrap())
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    assert_eq!(desde_b, 0);
}

fn kernel_id(texto: &str) -> kernel::EmpresaId {
    kernel::EmpresaId::desde(Uuid::parse_str(texto).unwrap())
}

#[tokio::test]
async fn salud_y_listo() {
    let Some((app, pool)) = app().await else { return };
    // Aceptación: 001-R17 — vivo y listo con la base arriba.
    assert_eq!(
        pedir(&app, Method::GET, "/salud", None).await.0,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        pedir(&app, Method::GET, "/listo", None).await.0,
        StatusCode::NO_CONTENT
    );
    // Sin base, «listo» dice 503 y «salud» sigue en 204: el balanceador deja de mandar pedidos sin reiniciar.
    pool.close().await;
    assert_eq!(
        pedir(&app, Method::GET, "/listo", None).await.0,
        StatusCode::SERVICE_UNAVAILABLE
    );
    assert_eq!(
        pedir(&app, Method::GET, "/salud", None).await.0,
        StatusCode::NO_CONTENT
    );
}

/// El código SQLSTATE de un error de la base; 42501 es «permiso denegado».
fn codigo(r: Result<sqlx::postgres::PgQueryResult, sqlx::Error>) -> Option<String> {
    match r {
        Err(sqlx::Error::Database(d)) => d.code().map(|c| c.into_owned()),
        _ => None,
    }
}

// Seguridad: la app (crm_app) no puede apagar la seguridad por fila, cambiar la estructura ni borrar datos.
#[tokio::test]
async fn la_app_no_puede_apagar_la_seguridad_por_fila_ni_borrar() {
    let Some((app, pool)) = app().await else { return };
    let a = crear_empresa(&app).await["id"].as_str().unwrap().to_owned();
    // crm_app no es dueño de las tablas: no puede quitar el candado ni cambiar la estructura.
    let quitar = sqlx::query("ALTER TABLE usuarios.membresias DISABLE ROW LEVEL SECURITY")
        .execute(&pool)
        .await;
    assert_eq!(
        codigo(quitar),
        Some("42501".into()),
        "crm_app no debería poder apagar la seguridad por fila"
    );
    // Borrar es desactivar: la app no tiene permiso de DELETE.
    let borrar = sqlx::query("DELETE FROM empresas.empresas WHERE id = $1")
        .bind(Uuid::parse_str(&a).unwrap())
        .execute(&pool)
        .await;
    assert_eq!(
        codigo(borrar),
        Some("42501".into()),
        "crm_app no debería poder borrar empresas"
    );
}

#[tokio::test]
async fn dos_ediciones_a_la_vez_con_la_misma_version_una_gana_y_la_otra_es_conflicto() {
    let Some((app, _)) = app().await else { return };
    let id = crear_empresa(&app).await["id"].as_str().unwrap().to_owned();
    let ruta = format!("/v1/empresas/{id}");
    let (r1, r2) = tokio::join!(
        pedir(
            &app,
            Method::PATCH,
            &ruta,
            Some(json!({"version": 1, "nombre": "Primera"}))
        ),
        pedir(
            &app,
            Method::PATCH,
            &ruta,
            Some(json!({"version": 1, "nombre": "Segunda"}))
        ),
    );
    let mut estados = [r1.0, r2.0];
    estados.sort();
    assert_eq!(estados, [StatusCode::OK, StatusCode::CONFLICT]);
    let (_, final_, _) = pedir(&app, Method::GET, &ruta, None).await;
    assert_eq!(final_["version"], 2);
}

#[tokio::test]
async fn dos_suspensiones_a_la_vez_suben_la_version_una_sola_vez() {
    let Some((app, _)) = app().await else { return };
    let id = crear_empresa(&app).await["id"].as_str().unwrap().to_owned();
    let ruta = format!("/v1/empresas/{id}/suspender");
    let (r1, r2) = tokio::join!(
        pedir(&app, Method::POST, &ruta, None),
        pedir(&app, Method::POST, &ruta, None)
    );
    assert_eq!((r1.0, r2.0), (StatusCode::OK, StatusCode::OK));
    let (_, e, _) = pedir(&app, Method::GET, &format!("/v1/empresas/{id}"), None).await;
    assert_eq!(
        (e["estado"].as_str(), e["version"].as_i64()),
        (Some("suspendida"), Some(2))
    );
}

/// Issue #3: si la empresa A agrega un correo que ya existe en la empresa B, A no puede ver el nombre que puso B.
/// Cada empresa guarda su propio nombre para la persona.
// Seguridad: aislamiento entre empresas: una no ve el dato que otra guardó de la misma persona.
#[tokio::test]
async fn una_empresa_no_ve_el_nombre_que_otra_le_puso_a_una_persona() {
    let Some((app, _)) = app().await else { return };
    let a = crear_empresa(&app).await["id"].as_str().unwrap().to_owned();
    let b = crear_empresa(&app).await["id"].as_str().unwrap().to_owned();
    let correo = format!("rosa.{}@renaser.pe", Uuid::new_v4().simple());
    let alta = |nombre: &str, rol: String| json!({"correo": correo, "nombre": nombre, "rol_id": rol});
    let (_, en_b, _) = pedir(
        &app,
        Method::POST,
        &format!("/v1/empresas/{b}/usuarios"),
        Some(alta("Rosa Quispe", rol(&app, &b, "Gerencia").await)),
    )
    .await;
    let (s, en_a, _) = pedir(
        &app,
        Method::POST,
        &format!("/v1/empresas/{a}/usuarios"),
        Some(alta("R. Q.", rol(&app, &a, "Marketing").await)),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED);
    assert_eq!(
        en_a["nombre"], "R. Q.",
        "A debe ver el nombre que escribió A, no el de B"
    );
    assert_eq!(
        en_a["usuario_id"], en_b["usuario_id"],
        "sigue siendo la misma persona"
    );
    let u = en_b["usuario_id"].as_str().unwrap();
    let (_, vista_b, _) = pedir(&app, Method::GET, &format!("/v1/empresas/{b}/usuarios/{u}"), None).await;
    assert_eq!(
        vista_b["nombre"], "Rosa Quispe",
        "lo que hizo A no cambia lo que ve B"
    );
    let (_, lista_a, _) = pedir(&app, Method::GET, &format!("/v1/empresas/{a}/usuarios"), None).await;
    let nombres: Vec<&str> = lista_a["datos"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["nombre"].as_str().unwrap())
        .collect();
    assert_eq!(
        nombres,
        vec!["R. Q."],
        "el listado de A también usa el nombre de A"
    );
}

// ---------- Spec 003: login con Keycloak y permisos ----------

// Seguridad: sin sesión o con una sesión inválida no se atiende ninguna ruta protegida.
#[tokio::test]
async fn login_sin_sesion_valida_es_401_y_salud_no_pide_token() {
    let Some((app, _)) = app().await else { return };
    // Aceptación: 003-H1-E1, 003-H1-E2 (FR-001 y FR-003) — sin token o con token vencido, 401.
    for token in [None, Some("vencido")] {
        let (s, e, _) = pedir_como(&app, token, Method::GET, "/v1/empresas", None).await;
        assert_eq!(
            (s, e["error"]["codigo"].as_str()),
            (StatusCode::UNAUTHORIZED, Some("no_autenticado"))
        );
    }
    let (s, _, _) = pedir_como(
        &app,
        None,
        Method::POST,
        "/v1/empresas",
        Some(json!({"nombre": "X"})),
    )
    .await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);
    // Aceptación: 003-H1-E4 — «salud» y «listo» se atienden sin sesión.
    for ruta in ["/salud", "/listo"] {
        assert_eq!(
            pedir_como(&app, None, Method::GET, ruta, None).await.0,
            StatusCode::NO_CONTENT
        );
    }
}

// Seguridad: con Keycloak caído o roto nunca se deja pasar un pedido sin validar.
#[tokio::test]
async fn login_con_keycloak_caido_es_503_y_nunca_deja_pasar() {
    let Some((caido, _)) = app_con(comun::keycloak_caido().await).await else {
        return;
    };
    // FR-008 y SC-004.
    let (s, e, _) = pedir(&caido, Method::GET, "/v1/empresas", None).await;
    assert_eq!(
        (s, e["error"]["codigo"].as_str()),
        (StatusCode::SERVICE_UNAVAILABLE, Some("no_disponible"))
    );
    assert_eq!(
        pedir_como(&caido, None, Method::GET, "/salud", None).await.0,
        StatusCode::NO_CONTENT
    );
    // Keycloak responde 500: igual 503.
    let Some((sano, _)) = app().await else { return };
    assert_eq!(
        pedir_como(&sano, Some("roto"), Method::GET, "/v1/empresas", None)
            .await
            .0,
        StatusCode::SERVICE_UNAVAILABLE
    );
}

// Seguridad: solo el Administrador maneja personas y solo admin-plataforma maneja empresas; los demás roles reciben 403.
#[tokio::test]
async fn login_el_administrador_maneja_personas_y_los_demas_solo_ven() {
    let Some((app, _)) = app().await else { return };
    let a = crear_empresa(&app).await["id"].as_str().unwrap().to_owned();
    let (rosa, juan) = (correo("rosa"), correo("juan"));
    agregar(&app, &a, &rosa, "Administrador").await;
    agregar(&app, &a, &juan, "Gerencia").await;
    let (t_rosa, t_juan) = (format!("persona:{rosa}"), format!("persona:{juan}"));
    let ruta = format!("/v1/empresas/{a}/usuarios");

    // Aceptación: 003-H4-E1 (FR-006 y FR-007) — la primera vez se enlaza por correo y ve su empresa, sus roles y sus personas.
    for r in [
        format!("/v1/empresas/{a}"),
        format!("/v1/empresas/{a}/roles"),
        ruta.clone(),
    ] {
        assert_eq!(
            pedir_como(&app, Some(&t_juan), Method::GET, &r, None).await.0,
            StatusCode::OK,
            "{r}"
        );
    }
    // Aceptación: 003-H3-E2 (FR-005) — solo el Administrador agrega personas; Gerencia recibe 403.
    let nueva = json!({"correo": correo("ana"), "nombre": "Ana", "rol_id": rol(&app, &a, "Marketing").await});
    let (s, _, _) = pedir_como(&app, Some(&t_juan), Method::POST, &ruta, Some(nueva.clone())).await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    let (s, ana, _) = pedir_como(&app, Some(&t_rosa), Method::POST, &ruta, Some(nueva)).await;
    assert_eq!(s, StatusCode::CREATED);
    // Aceptación: 003-H3-E1, 003-H3-E2 (FR-005) — Gerencia no cambia el rol ni suspende a nadie (403);
    // el Administrador sí: agrega (arriba), cambia el rol, suspende y reactiva.
    let ruta_ana = format!("{ruta}/{}", ana["usuario_id"].as_str().unwrap());
    let cambio = json!({"version": 1, "rol_id": rol(&app, &a, "Gerencia").await});
    for (metodo, r, cuerpo) in [
        (Method::PATCH, ruta_ana.clone(), Some(cambio.clone())),
        (Method::POST, format!("{ruta_ana}/suspender"), None),
        (Method::POST, format!("{ruta_ana}/activar"), None),
    ] {
        let (s, _, _) = pedir_como(&app, Some(&t_juan), metodo, &r, cuerpo).await;
        assert_eq!(s, StatusCode::FORBIDDEN, "{r}");
    }
    let (s, c, _) = pedir_como(&app, Some(&t_rosa), Method::PATCH, &ruta_ana, Some(cambio)).await;
    assert_eq!(
        (s, c["rol"]["nombre"].as_str()),
        (StatusCode::OK, Some("Gerencia"))
    );
    let (s, sus, _) = pedir_como(
        &app,
        Some(&t_rosa),
        Method::POST,
        &format!("{ruta_ana}/suspender"),
        None,
    )
    .await;
    assert_eq!((s, sus["estado"].as_str()), (StatusCode::OK, Some("suspendida")));
    let (s, act, _) = pedir_como(
        &app,
        Some(&t_rosa),
        Method::POST,
        &format!("{ruta_ana}/activar"),
        None,
    )
    .await;
    assert_eq!((s, act["estado"].as_str()), (StatusCode::OK, Some("activa")));
    // Aceptación: 003-H2-E2 (FR-004 y FR-013) — crear, listar todas y editar empresas es solo de admin-plataforma.
    let (s, _, _) = pedir_como(&app, Some(&t_rosa), Method::GET, "/v1/empresas", None).await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    let alta = json!({"nombre": "Otra", "slug": slug()});
    let (s, _, _) = pedir_como(&app, Some(&t_rosa), Method::POST, "/v1/empresas", Some(alta)).await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    let (s, _, _) = pedir_como(
        &app,
        Some(&t_rosa),
        Method::POST,
        &format!("/v1/empresas/{a}/suspender"),
        None,
    )
    .await;
    assert_eq!(s, StatusCode::FORBIDDEN);
}

// Seguridad: una empresa ajena no existe para quien no es de ella y un correo sin verificar no se enlaza.
#[tokio::test]
async fn login_una_empresa_ajena_es_404_y_sin_correo_verificado_no_se_entra() {
    let Some((app, _)) = app().await else { return };
    let a = crear_empresa(&app).await["id"].as_str().unwrap().to_owned();
    let b = crear_empresa(&app).await["id"].as_str().unwrap().to_owned();
    let rosa = correo("rosa");
    agregar(&app, &a, &rosa, "Administrador").await;
    // Aceptación: 003-H2-E3, 003-H3-E3 (SC-003) — la empresa ajena no existe para ella, ni para ver ni para cambiar.
    let t = format!("persona:{rosa}");
    for r in [format!("/v1/empresas/{b}"), format!("/v1/empresas/{b}/usuarios")] {
        assert_eq!(
            pedir_como(&app, Some(&t), Method::GET, &r, None).await.0,
            StatusCode::NOT_FOUND,
            "{r}"
        );
    }
    // Aceptación: 003-H4-E2 (FR-010) — con el correo sin verificar no se enlaza: su propia empresa también es 404.
    let otra = correo("otra");
    agregar(&app, &a, &otra, "Administrador").await;
    let t_otra = format!("sinverificar:{otra}");
    assert_eq!(
        pedir_como(
            &app,
            Some(&t_otra),
            Method::GET,
            &format!("/v1/empresas/{a}"),
            None
        )
        .await
        .0,
        StatusCode::NOT_FOUND
    );
}

// Seguridad: con la empresa o la membresía suspendida la persona no ve nada; solo admin-plataforma.
#[tokio::test]
async fn login_empresa_o_membresia_suspendida_no_ve_nada_pero_admin_plataforma_si() {
    let Some((app, _)) = app().await else { return };
    let a = crear_empresa(&app).await["id"].as_str().unwrap().to_owned();
    let (rosa, juan) = (correo("rosa"), correo("juan"));
    agregar(&app, &a, &rosa, "Administrador").await;
    let id_juan = agregar(&app, &a, &juan, "Gerencia").await;
    let ver = format!("/v1/empresas/{a}");
    let (t_rosa, t_juan) = (format!("persona:{rosa}"), format!("persona:{juan}"));
    assert_eq!(
        pedir_como(&app, Some(&t_juan), Method::GET, &ver, None).await.0,
        StatusCode::OK
    );
    // Aceptación: 003-H3-E4 — con la membresía suspendida, deja de ver su empresa en el siguiente pedido.
    let (s, _, _) = pedir(
        &app,
        Method::POST,
        &format!("/v1/empresas/{a}/usuarios/{id_juan}/suspender"),
        None,
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(
        pedir_como(&app, Some(&t_juan), Method::GET, &ver, None).await.0,
        StatusCode::NOT_FOUND
    );
    // FR-012: empresa suspendida, su gente no ve nada; admin-plataforma sí, y la puede reactivar.
    assert_eq!(
        pedir(&app, Method::POST, &format!("{ver}/suspender"), None)
            .await
            .0,
        StatusCode::OK
    );
    assert_eq!(
        pedir_como(&app, Some(&t_rosa), Method::GET, &ver, None).await.0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(pedir(&app, Method::GET, &ver, None).await.0, StatusCode::OK);
    assert_eq!(
        pedir(&app, Method::POST, &format!("{ver}/activar"), None).await.0,
        StatusCode::OK
    );
    assert_eq!(
        pedir_como(&app, Some(&t_rosa), Method::GET, &ver, None).await.0,
        StatusCode::OK
    );
}

/// Todas las rutas protegidas, con un cuerpo válido donde hace falta, sobre la empresa `e` y la persona `u`.
fn todas_las_rutas(e: &str, u: &str, rol: &str) -> Vec<(Method, String, Option<Value>)> {
    let alta = json!({"correo": correo("x"), "nombre": "X", "rol_id": rol});
    vec![
        (Method::GET, "/v1/empresas".into(), None),
        (
            Method::POST,
            "/v1/empresas".into(),
            Some(json!({"nombre": "X", "slug": slug()})),
        ),
        (Method::GET, format!("/v1/empresas/{e}"), None),
        (
            Method::PATCH,
            format!("/v1/empresas/{e}"),
            Some(json!({"version": 1, "nombre": "Y"})),
        ),
        (Method::POST, format!("/v1/empresas/{e}/suspender"), None),
        (Method::POST, format!("/v1/empresas/{e}/activar"), None),
        (Method::GET, "/v1/permisos".into(), None),
        (Method::GET, format!("/v1/empresas/{e}/roles"), None),
        (
            Method::GET,
            format!("/v1/empresas/{e}/roles/{rol}/permisos"),
            None,
        ),
        (
            Method::PUT,
            format!("/v1/empresas/{e}/roles/{rol}/permisos"),
            Some(json!({"version": 1, "permisos": []})),
        ),
        (Method::GET, format!("/v1/empresas/{e}/usuarios"), None),
        (Method::POST, format!("/v1/empresas/{e}/usuarios"), Some(alta)),
        (Method::GET, format!("/v1/empresas/{e}/usuarios/{u}"), None),
        (
            Method::PATCH,
            format!("/v1/empresas/{e}/usuarios/{u}"),
            Some(json!({"version": 1, "rol_id": rol})),
        ),
        (
            Method::POST,
            format!("/v1/empresas/{e}/usuarios/{u}/suspender"),
            None,
        ),
        (
            Method::POST,
            format!("/v1/empresas/{e}/usuarios/{u}/activar"),
            None,
        ),
    ]
}

// Seguridad: ninguna ruta se salta la sesión ni el aislamiento entre empresas (se prueban todas).
#[tokio::test]
async fn login_cada_ruta_sin_sesion_es_401_y_cada_ruta_de_empresa_ajena_es_403_o_404() {
    let Some((app, _)) = app().await else { return };
    let a = crear_empresa(&app).await["id"].as_str().unwrap().to_owned();
    let b = crear_empresa(&app).await["id"].as_str().unwrap().to_owned();
    let rosa = correo("rosa");
    agregar(&app, &a, &rosa, "Administrador").await;
    let gente_b = agregar(&app, &b, &correo("juan"), "Gerencia").await;
    let rol_b = rol(&app, &b, "Marketing").await;
    // SC-001: sin sesión, todas 401.
    for (m, r, c) in todas_las_rutas(&b, &gente_b, &rol_b) {
        let (s, _, _) = pedir_como(&app, None, m.clone(), &r, c).await;
        assert_eq!(s, StatusCode::UNAUTHORIZED, "{m} {r}");
    }
    // SC-003: el Administrador de A no ve ni cambia nada de B. Las rutas de toda la plataforma dan 403; las de B, 404; el
    // catálogo de permisos es global y lo lee cualquier sesión (200).
    let t = format!("persona:{rosa}");
    for (m, r, c) in todas_las_rutas(&b, &gente_b, &rol_b) {
        let (s, _, _) = pedir_como(&app, Some(&t), m.clone(), &r, c).await;
        let esperado = match r.as_str() {
            "/v1/empresas" => StatusCode::FORBIDDEN,
            "/v1/permisos" => StatusCode::OK,
            _ => StatusCode::NOT_FOUND,
        };
        assert_eq!(s, esperado, "{m} {r}");
    }
    // Y B quedó igual: su persona sigue activa con su rol, y el rol Marketing de B sigue con sus permisos y su versión.
    let (_, permisos_b, _) = pedir(
        &app,
        Method::GET,
        &format!("/v1/empresas/{b}/roles/{rol_b}/permisos"),
        None,
    )
    .await;
    assert_eq!(permisos_b["version"], 1);
    let (_, juan, _) = pedir(
        &app,
        Method::GET,
        &format!("/v1/empresas/{b}/usuarios/{gente_b}"),
        None,
    )
    .await;
    assert_eq!(
        (juan["estado"].as_str(), juan["rol"]["nombre"].as_str()),
        (Some("activa"), Some("Gerencia"))
    );
}

// Seguridad: otra cuenta de Keycloak con el mismo correo no hereda a la persona ya enlazada.
#[tokio::test]
async fn login_una_persona_tiene_una_sola_cuenta_de_keycloak() {
    let Some((app, _)) = app().await else { return };
    let a = crear_empresa(&app).await["id"].as_str().unwrap().to_owned();
    let rosa = correo("rosa");
    agregar(&app, &a, &rosa, "Administrador").await;
    let ver = format!("/v1/empresas/{a}");
    // Diez primeros pedidos a la vez con la misma cuenta: todos entran y queda un solo enlace (issue #5).
    let t = format!("persona:{rosa}");
    let mut a_la_vez = tokio::task::JoinSet::new();
    for _ in 0..10 {
        let (app, t, ver) = (app.clone(), t.clone(), ver.clone());
        a_la_vez.spawn(async move { pedir_como(&app, Some(&t), Method::GET, &ver, None).await.0 });
    }
    while let Some(estado) = a_la_vez.join_next().await {
        assert_eq!(estado.unwrap(), StatusCode::OK);
    }
    // Otra cuenta de Keycloak con el mismo correo no hereda a la persona.
    let otra = format!("otracuenta:{rosa}");
    let (s, e, _) = pedir_como(&app, Some(&otra), Method::GET, &ver, None).await;
    assert_eq!(
        (s, e["error"]["codigo"].as_str()),
        (StatusCode::UNAUTHORIZED, Some("no_autenticado"))
    );
}

// Seguridad: la seguridad por fila de «propias» solo deja leer la membresía de la propia persona y ninguna escritura.
#[tokio::test]
async fn la_politica_propias_solo_deja_leer_las_membresias_de_la_persona() {
    let Some((app, pool)) = app().await else { return };
    let a = crear_empresa(&app).await["id"].as_str().unwrap().to_owned();
    let rosa = agregar(&app, &a, &correo("rosa"), "Administrador").await;
    agregar(&app, &a, &correo("juan"), "Gerencia").await;
    let mut tx = pool.begin().await.unwrap();
    sqlx::query("SELECT set_config('app.usuario_id', $1, true)")
        .bind(&rosa)
        .execute(&mut *tx)
        .await
        .unwrap();
    // Con app.usuario_id de Rosa: solo su membresía, aunque la empresa tenga dos.
    let vistas: Vec<Uuid> = sqlx::query_scalar("SELECT usuario_id FROM usuarios.membresias")
        .fetch_all(&mut *tx)
        .await
        .unwrap();
    assert_eq!(vistas, vec![Uuid::parse_str(&rosa).unwrap()]);
    // Es solo de lectura: no puede cambiar ni su propia membresía.
    let cambiadas = sqlx::query("UPDATE usuarios.membresias SET nombre = 'X'")
        .execute(&mut *tx)
        .await
        .unwrap()
        .rows_affected();
    assert_eq!(cambiadas, 0);
    tx.rollback().await.unwrap();
}

#[tokio::test]
async fn login_una_persona_bloqueada_deja_de_ver_su_empresa_en_el_siguiente_pedido() {
    let Some((app, _)) = app().await else { return };
    let a = crear_empresa(&app).await["id"].as_str().unwrap().to_owned();
    let rosa = correo("rosa");
    agregar(&app, &a, &rosa, "Administrador").await;
    let (t, ver) = (format!("persona:{rosa}"), format!("/v1/empresas/{a}"));
    assert_eq!(
        pedir_como(&app, Some(&t), Method::GET, &ver, None).await.0,
        StatusCode::OK
    );
    // Seguridad: crm_app no puede bloquear personas; lo hace el dueño de las tablas.
    let dueno = plataforma::bd::conectar(&std::env::var("TEST_DATABASE_URL_MIGRACIONES").unwrap(), 1)
        .await
        .unwrap();
    sqlx::query("UPDATE usuarios.usuarios SET estado = 'bloqueado' WHERE email = $1")
        .bind(&rosa)
        .execute(&dueno)
        .await
        .unwrap();
    dueno.close().await;
    // Ya enlazada y con la sesión en caché, igual pierde sus membresías al instante.
    assert_eq!(
        pedir_como(&app, Some(&t), Method::GET, &ver, None).await.0,
        StatusCode::NOT_FOUND
    );
}

#[tokio::test]
async fn enlazar_la_misma_cuenta_50_veces_a_la_vez_siempre_devuelve_la_persona() {
    use identidad_application::ports::Identidades;
    let Some((app, pool)) = app().await else { return };
    let a = crear_empresa(&app).await["id"].as_str().unwrap().to_owned();
    let id = agregar(&app, &a, &correo("rosa"), "Gerencia").await;
    let persona = kernel::UsuarioId::desde(Uuid::parse_str(&id).unwrap());
    let repo = std::sync::Arc::new(identidad_outbound::RepoIdentidadesPg::nuevo(pool));
    let sujeto = format!("kc-{}", Uuid::new_v4());
    // Contrato de enlazar (issue #5): la misma cuenta siempre recibe su persona, nunca «otra cuenta». La carrera real
    // es rara de provocar aquí; la detecta login_una_persona_tiene_una_sola_cuenta_de_keycloak (10 pedidos a la vez).
    let mut a_la_vez = tokio::task::JoinSet::new();
    for _ in 0..50 {
        let (repo, sujeto) = (repo.clone(), sujeto.clone());
        a_la_vez.spawn(async move { repo.enlazar(comun::EMISOR, &sujeto, persona).await.unwrap() });
    }
    while let Some(r) = a_la_vez.join_next().await {
        assert_eq!(r.unwrap(), Some(persona));
    }
}

// Seguridad: un texto de inyección SQL en el slug, el nombre, el correo y los filtros no ejecuta nada: se rechaza o se
// guarda como texto.
/// Un `' OR 1=1 --` se rechaza (400 o 422) donde la regla del campo no lo deja pasar, y donde sí cabe (nombre y
/// correo) se guarda tal cual como texto. Las tablas siguen ahí y no apareció ninguna fila de más.
#[tokio::test]
async fn una_inyeccion_sql_se_rechaza_o_es_solo_texto_y_no_tiene_efectos() {
    let Some((app, pool)) = app().await else { return };
    let veneno = "x' OR 1=1 --";
    let rechazado = |s: StatusCode| s == StatusCode::BAD_REQUEST || s == StatusCode::UNPROCESSABLE_ENTITY;
    // El slug solo admite minúsculas, números y guiones: se rechaza y no crea nada.
    let (s, e, _) = pedir(
        &app,
        Method::POST,
        "/v1/empresas",
        Some(json!({"nombre": "Renaser", "slug": veneno})),
    )
    .await;
    assert_eq!(
        (s, e["error"]["campo"].as_str()),
        (StatusCode::UNPROCESSABLE_ENTITY, Some("slug"))
    );
    // El nombre sí admite el texto: se guarda tal cual, no como parte de una consulta.
    let (s, creada, _) = pedir(
        &app,
        Method::POST,
        "/v1/empresas",
        Some(json!({"nombre": veneno, "slug": slug()})),
    )
    .await;
    assert_eq!(
        (s, creada["nombre"].as_str()),
        (StatusCode::CREATED, Some(veneno))
    );
    let id = creada["id"].as_str().unwrap();
    // Los filtros y las rutas con texto de inyección se rechazan.
    let (s, _, _) = pedir(
        &app,
        Method::GET,
        "/v1/empresas?estado=x%27%20OR%201%3D1%20--",
        None,
    )
    .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    let (s, _, _) = pedir(
        &app,
        Method::GET,
        "/v1/empresas?despues=x%27%20OR%201%3D1%20--",
        None,
    )
    .await;
    assert!(
        rechazado(s),
        "el cursor con texto de SQL debe rechazarse, dio {s}"
    );
    let (s, _, _) = pedir(&app, Method::GET, "/v1/empresas/x%27%20OR%201%3D1%20--", None).await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    let (s, _, _) = pedir(
        &app,
        Method::GET,
        &format!("/v1/empresas/{id}/usuarios?rol_id=x%27%20OR%201%3D1%20--"),
        None,
    )
    .await;
    assert!(
        rechazado(s),
        "el filtro por rol con texto de SQL debe rechazarse, dio {s}"
    );
    // Un correo con comilla y comentario de SQL, pero sin espacios, es un correo raro y se guarda como texto.
    let correo = "o'x'--@renaser.pe";
    let alta = json!({"correo": correo, "nombre": veneno, "rol_id": rol(&app, id, "Gerencia").await});
    let (s, m, _) = pedir(
        &app,
        Method::POST,
        &format!("/v1/empresas/{id}/usuarios"),
        Some(alta),
    )
    .await;
    assert_eq!(
        (s, m["correo"].as_str(), m["nombre"].as_str()),
        (StatusCode::CREATED, Some(correo), Some(veneno))
    );
    // Con espacios y punto y coma no es un correo: 422.
    let mala = json!({"correo": "a'; DROP TABLE usuarios.usuarios; --@renaser.pe", "nombre": "Ana", "rol_id": rol(&app, id, "Gerencia").await});
    let (s, e, _) = pedir(
        &app,
        Method::POST,
        &format!("/v1/empresas/{id}/usuarios"),
        Some(mala),
    )
    .await;
    assert_eq!(
        (s, e["error"]["campo"].as_str()),
        (StatusCode::UNPROCESSABLE_ENTITY, Some("correo"))
    );
    // Sin efectos: las tablas siguen ahí, el slug venenoso no se creó y el filtro no devolvió «todo».
    let con_slug_venenoso: i64 = sqlx::query_scalar("SELECT count(*) FROM empresas.empresas WHERE slug = $1")
        .bind(veneno)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(con_slug_venenoso, 0);
    let tablas: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM pg_tables WHERE (schemaname, tablename) IN (('empresas', 'empresas'), ('usuarios', 'usuarios'), ('usuarios', 'membresias'))",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(tablas, 3, "una inyección no debe borrar tablas");
    let (_, lista, _) = pedir(&app, Method::GET, &format!("/v1/empresas/{id}/usuarios"), None).await;
    assert_eq!(lista["datos"].as_array().unwrap().len(), 1);
}

#[tokio::test]
async fn yo_dice_quien_entro_sus_empresas_y_su_rol_en_cada_una() {
    let Some((app, _)) = app().await else { return };
    let a = crear_empresa(&app).await["id"].as_str().unwrap().to_owned();
    let b = crear_empresa(&app).await["id"].as_str().unwrap().to_owned();
    let rosa = correo("rosa");
    let id = agregar(&app, &a, &rosa, "Administrador").await;
    agregar(&app, &b, &rosa, "Marketing").await;
    let (s, yo, _) = pedir_como(
        &app,
        Some(&format!("persona:{rosa}")),
        Method::GET,
        "/v1/yo",
        None,
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(
        (yo["usuario_id"].as_str(), yo["admin_plataforma"].as_bool()),
        (Some(id.as_str()), Some(false))
    );
    let mut roles: Vec<(String, String, bool)> = yo["membresias"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| {
            (
                m["empresa_id"].as_str().unwrap().into(),
                m["rol"].as_str().unwrap().into(),
                m["activa"].as_bool().unwrap(),
            )
        })
        .collect();
    roles.sort();
    let mut esperado = vec![
        (a, "Administrador".to_string(), true),
        (b, "Marketing".to_string(), true),
    ];
    esperado.sort();
    assert_eq!(roles, esperado);
    // admin-plataforma sin persona del CRM: sin usuario y sin membresías.
    let (_, admin, _) = pedir(&app, Method::GET, "/v1/yo", None).await;
    assert_eq!(
        (admin["usuario_id"].is_null(), admin["admin_plataforma"].as_bool()),
        (true, Some(true))
    );
    assert!(admin["membresias"].as_array().unwrap().is_empty());
    // Seguridad: sin sesión, 401.
    assert_eq!(
        pedir_como(&app, None, Method::GET, "/v1/yo", None).await.0,
        StatusCode::UNAUTHORIZED
    );
}

#[tokio::test]
async fn la_funcion_membresias_de_respeta_la_politica_y_no_deja_el_ajuste_puesto() {
    let Some((app, pool)) = app().await else { return };
    let a = crear_empresa(&app).await["id"].as_str().unwrap().to_owned();
    let b = crear_empresa(&app).await["id"].as_str().unwrap().to_owned();
    let rosa = agregar(&app, &a, &correo("rosa"), "Administrador").await;
    let juan = agregar(&app, &a, &correo("juan"), "Gerencia").await;
    agregar(&app, &b, &correo("ana"), "Gerencia").await;
    let consulta = "SELECT empresa_id FROM usuarios.membresias_de($1)";
    // Cada persona recibe solo sus membresías, no las de las otras personas de la empresa.
    for persona in [&rosa, &juan] {
        let id = Uuid::parse_str(persona).unwrap();
        let vistas: Vec<Uuid> = sqlx::query_scalar(consulta)
            .bind(id)
            .fetch_all(&pool)
            .await
            .unwrap();
        assert_eq!(vistas, vec![Uuid::parse_str(&a).unwrap()]);
    }
    // Quien no existe no recibe nada.
    let nadie: Vec<Uuid> = sqlx::query_scalar(consulta)
        .bind(Uuid::new_v4())
        .fetch_all(&pool)
        .await
        .unwrap();
    assert!(nadie.is_empty());
    // Una persona bloqueada no tiene membresías.
    sqlx::query("UPDATE usuarios.usuarios SET estado = 'bloqueado' WHERE id = $1")
        .bind(Uuid::parse_str(&juan).unwrap())
        .execute(&pool)
        .await
        .unwrap();
    let bloqueada: Vec<Uuid> = sqlx::query_scalar(consulta)
        .bind(Uuid::parse_str(&juan).unwrap())
        .fetch_all(&pool)
        .await
        .unwrap();
    assert!(bloqueada.is_empty());
    // El ajuste dura lo que la sentencia: en la MISMA conexión donde corrió la función, la siguiente consulta ya no ve
    // membresías (ni app.usuario_id puesto).
    let mut conexion = pool.acquire().await.unwrap();
    let propias: Vec<Uuid> = sqlx::query_scalar(consulta)
        .bind(Uuid::parse_str(&rosa).unwrap())
        .fetch_all(&mut *conexion)
        .await
        .unwrap();
    assert_eq!(propias.len(), 1);
    let visibles: i64 = sqlx::query_scalar("SELECT count(*) FROM usuarios.membresias")
        .fetch_one(&mut *conexion)
        .await
        .unwrap();
    let ajuste: Option<String> =
        sqlx::query_scalar("SELECT NULLIF(current_setting('app.usuario_id', true), '')")
            .fetch_one(&mut *conexion)
            .await
            .unwrap();
    assert_eq!((visibles, ajuste), (0, None));
}

#[tokio::test]
async fn suspender_dos_veces_una_membresia_no_sube_la_version_en_la_base() {
    let Some((app, _)) = app().await else { return };
    let a = crear_empresa(&app).await["id"].as_str().unwrap().to_owned();
    let juan = agregar(&app, &a, &correo("juan"), "Gerencia").await;
    let ruta = format!("/v1/empresas/{a}/usuarios/{juan}/suspender");
    let (_, una, _) = pedir(&app, Method::POST, &ruta, None).await;
    let (_, dos, _) = pedir(&app, Method::POST, &ruta, None).await;
    assert_eq!(
        (una["estado"].as_str(), una["version"].as_i64()),
        (Some("suspendida"), Some(2))
    );
    assert_eq!(
        dos["version"].as_i64(),
        Some(2),
        "repetir no reescribe la versión"
    );
}

#[tokio::test]
async fn editar_sin_leer_antes_sigue_diciendo_por_que_no_se_edito() {
    let Some((app, _)) = app().await else { return };
    let id = crear_empresa(&app).await["id"].as_str().unwrap().to_owned();
    let ruta = format!("/v1/empresas/{id}");
    let error = |e: &Value| e["error"]["codigo"].as_str().map(str::to_owned);
    // Una empresa que no existe es 404, aunque la zona sea mala (la empresa se mira primero).
    let inexistente = format!("/v1/empresas/{}", Uuid::new_v4());
    let mala = json!({"version": 1, "zona_horaria": "Marte/Olimpo"});
    let (s, e, _) = pedir(&app, Method::PATCH, &inexistente, Some(mala.clone())).await;
    assert_eq!(
        (s, error(&e).as_deref()),
        (StatusCode::NOT_FOUND, Some("no_existe"))
    );
    let (s, _, _) = pedir(&app, Method::POST, &format!("{inexistente}/suspender"), None).await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    // Zona que no existe: 422 con la versión buena y también con una vieja (la zona se dice antes que el conflicto).
    for version in [1, 99] {
        let cuerpo = json!({"version": version, "zona_horaria": "Marte/Olimpo"});
        let (s, e, _) = pedir(&app, Method::PATCH, &ruta, Some(cuerpo)).await;
        assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "versión {version}: {e}");
    }
    // Zona buena con versión vieja: conflicto. Sin zona y con versión vieja: también conflicto.
    for cuerpo in [
        json!({"version": 99, "zona_horaria": "America/Lima"}),
        json!({"version": 99, "nombre": "Otro nombre"}),
    ] {
        let (s, e, _) = pedir(&app, Method::PATCH, &ruta, Some(cuerpo)).await;
        assert_eq!(
            (s, error(&e).as_deref()),
            (StatusCode::CONFLICT, Some("conflicto_version"))
        );
    }
    // Nada de lo anterior tocó la empresa: sigue en la versión 1.
    let (_, e, _) = pedir(&app, Method::GET, &ruta, None).await;
    assert_eq!(e["version"].as_i64(), Some(1));
}
