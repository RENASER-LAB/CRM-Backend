//! Pruebas HTTP de las marcas (spec 012, T1): pedidos reales a la aplicación completa contra PostgreSQL 18 de prueba y un
//! Keycloak de mentira (`comun`). Cada regla con su camino que debe fallar, y el aislamiento entre empresas por HTTP.
//!
//! Necesitan `TEST_DATABASE_URL` y `TEST_DATABASE_URL_MIGRACIONES`. Sin ellas se saltan, salvo con `EXIGIR_BD=1`.
#![allow(clippy::unwrap_used)]

mod comun;

use axum::Router;
use axum::http::{Method, StatusCode};
use comun::{agregar, app_con, correo, crear_empresa, pedir, pedir_como};
use empresas_api::{ConsultaMarcas, EstadoMarcaPublico};
use empresas_application::ServicioConsultasMarcas;
use empresas_outbound::{LecturaEmpresasPg, LecturaMarcasPg};
use kernel::{EmpresaId, MarcaId};
use serde_json::{Value, json};
use uuid::Uuid;

/// La aplicación conectada a la base de prueba, ya migrada, con un Keycloak de mentira que responde.
async fn app() -> Option<(Router, sqlx::PgPool)> {
    app_con(comun::keycloak().await).await
}

/// Una empresa con una persona de cada rol que importa aquí. Solo el Administrador cambia marcas (decisión del dueño,
/// 2026-12-15); los demás las leen. Devuelve (id de la empresa, token del Administrador, token de otro rol que solo lee:
/// Marketing). La Gerencia se prueba aparte con [`token_de`].
async fn empresa_con_gente(app: &Router) -> (String, String, String) {
    let e = crear_empresa(app).await;
    let id = e["id"].as_str().unwrap().to_owned();
    let (admin, marketing) = (
        token_de(app, &id, "Administrador").await,
        token_de(app, &id, "Marketing").await,
    );
    (id, admin, marketing)
}

/// Agrega una persona nueva a la empresa con ese rol y devuelve su token.
async fn token_de(app: &Router, empresa: &str, rol: &str) -> String {
    let c = correo("persona");
    agregar(app, empresa, &c, rol).await;
    format!("persona:{c}")
}

fn cuerpo(nombre: &str) -> Value {
    json!({"nombre": nombre, "nombre_corto": "Corto", "color": "#C8102E"})
}

/// Crea una marca como ese token y devuelve su JSON (exige 201).
async fn crear_marca(app: &Router, token: &str, empresa: &str, nombre: &str) -> Value {
    let (s, m, _) = pedir_como(
        app,
        Some(token),
        Method::POST,
        &format!("/v1/empresas/{empresa}/marcas"),
        Some(cuerpo(nombre)),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED, "{m}");
    m
}

#[tokio::test]
async fn marcas_crear_ver_listar_editar_archivar_y_activar() {
    let Some((app, _)) = app().await else { return };
    let (e, admin, marketing) = empresa_con_gente(&app).await;
    let ruta = format!("/v1/empresas/{e}/marcas");
    // Crear: nace activa, versión 1, color en minúsculas y su dirección en Location.
    let (s, m, id_pedido) = pedir_como(
        &app,
        Some(&admin),
        Method::POST,
        &ruta,
        Some(cuerpo("Escuela Renaser")),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED);
    assert!(id_pedido.is_some());
    assert_eq!(
        (m["estado"].as_str(), m["version"].as_i64(), m["color"].as_str()),
        (Some("activa"), Some(1), Some("#c8102e"))
    );
    let id = m["id"].as_str().unwrap();
    let una = format!("{ruta}/{id}");
    // Cualquier miembro la ve y la lista; Marketing también, aunque no pueda cambiarla.
    let (s, v, _) = pedir_como(&app, Some(&marketing), Method::GET, &una, None).await;
    assert_eq!(
        (s, v["nombre"].as_str()),
        (StatusCode::OK, Some("Escuela Renaser"))
    );
    let (s, lista, _) = pedir_como(&app, Some(&marketing), Method::GET, &ruta, None).await;
    assert_eq!(
        (s, lista["datos"].as_array().map(Vec::len)),
        (StatusCode::OK, Some(1))
    );
    // Editar sube la versión; la versión vieja es conflicto.
    let cambio = json!({"version": 1, "color": "#00FF00", "nombre_corto": "Escuela"});
    let (s, ed, _) = pedir_como(&app, Some(&admin), Method::PATCH, &una, Some(cambio.clone())).await;
    assert_eq!(
        (s, ed["version"].as_i64(), ed["color"].as_str()),
        (StatusCode::OK, Some(2), Some("#00ff00"))
    );
    let (s, err, _) = pedir_como(&app, Some(&admin), Method::PATCH, &una, Some(cambio)).await;
    assert_eq!(
        (s, err["error"]["codigo"].as_str()),
        (StatusCode::CONFLICT, Some("conflicto_version"))
    );
    // Archivar dos veces sube la versión una vez; activar la reactiva; el filtro separa los estados.
    let (_, a1, _) = pedir_como(&app, Some(&admin), Method::POST, &format!("{una}/archivar"), None).await;
    let (_, a2, _) = pedir_como(&app, Some(&admin), Method::POST, &format!("{una}/archivar"), None).await;
    assert_eq!(
        (
            a1["estado"].as_str(),
            a1["version"].as_i64(),
            a2["version"].as_i64()
        ),
        (Some("archivada"), Some(3), Some(3))
    );
    let (_, archivadas, _) = pedir_como(
        &app,
        Some(&admin),
        Method::GET,
        &format!("{ruta}?estado=archivada"),
        None,
    )
    .await;
    let (_, activas, _) = pedir_como(
        &app,
        Some(&admin),
        Method::GET,
        &format!("{ruta}?estado=activa"),
        None,
    )
    .await;
    assert_eq!(
        (
            archivadas["datos"].as_array().map(Vec::len),
            activas["datos"].as_array().map(Vec::len)
        ),
        (Some(1), Some(0))
    );
    let (_, v, _) = pedir_como(&app, Some(&admin), Method::POST, &format!("{una}/activar"), None).await;
    assert_eq!(
        (v["estado"].as_str(), v["version"].as_i64()),
        (Some("activa"), Some(4))
    );
}

#[tokio::test]
async fn marcas_errores_claros_y_permisos() {
    let Some((app, _)) = app().await else { return };
    let (e, admin, marketing) = empresa_con_gente(&app).await;
    let ruta = format!("/v1/empresas/{e}/marcas");
    let m = crear_marca(&app, &admin, &e, "Kelin").await;
    let una = format!("{ruta}/{}", m["id"].as_str().unwrap());
    // Nombre repetido en la empresa: «ya existe».
    let (s, err, _) = pedir_como(&app, Some(&admin), Method::POST, &ruta, Some(cuerpo("Kelin"))).await;
    assert_eq!(
        (s, err["error"]["codigo"].as_str()),
        (StatusCode::CONFLICT, Some("ya_existe"))
    );
    // Dato inválido dice el campo.
    for (malo, campo) in [
        (
            json!({"nombre": "K", "nombre_corto": "K", "color": "#000000"}),
            "nombre",
        ),
        (
            json!({"nombre": "Paraíso", "nombre_corto": "", "color": "#000000"}),
            "nombre_corto",
        ),
        (
            json!({"nombre": "Paraíso", "nombre_corto": "P", "color": "verde"}),
            "color",
        ),
    ] {
        let (s, err, _) = pedir_como(&app, Some(&admin), Method::POST, &ruta, Some(malo)).await;
        assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{campo}");
        assert_eq!(err["error"]["campo"].as_str(), Some(campo), "{err}");
    }
    // Campo desconocido: pedido mal formado (400). Edición sin cambios: dato inválido (422).
    let (s, _, _) = pedir_como(
        &app,
        Some(&admin),
        Method::POST,
        &ruta,
        Some(json!({"nombre": "Paraíso", "nombre_corto": "P", "color": "#000000", "extra": 1})),
    )
    .await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    let (s, _, _) = pedir_como(
        &app,
        Some(&admin),
        Method::PATCH,
        &una,
        Some(json!({"version": 1})),
    )
    .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    // Marketing y Gerencia leen pero no cambian: 403 en cada comando. Sin token: 401. La marca no cambió.
    let gerencia = token_de(&app, &e, "Gerencia").await;
    for (metodo, ruta, c) in [
        (Method::POST, ruta.clone(), Some(cuerpo("Otra"))),
        (
            Method::PATCH,
            una.clone(),
            Some(json!({"version": 1, "color": "#000000"})),
        ),
        (Method::POST, format!("{una}/archivar"), None),
        (Method::POST, format!("{una}/activar"), None),
    ] {
        for token in [&marketing, &gerencia] {
            let (s, _, _) = pedir_como(&app, Some(token), metodo.clone(), &ruta, c.clone()).await;
            assert_eq!(s, StatusCode::FORBIDDEN, "{metodo} {ruta}");
        }
        let (s, _, _) = pedir_como(&app, None, metodo, &ruta, c).await;
        assert_eq!(s, StatusCode::UNAUTHORIZED);
    }
    let (_, v, _) = pedir_como(&app, Some(&admin), Method::GET, &una, None).await;
    assert_eq!(
        (v["estado"].as_str(), v["version"].as_i64(), v["color"].as_str()),
        (Some("activa"), Some(1), Some("#c8102e"))
    );
    let (s, _, _) = pedir_como(&app, Some(&gerencia), Method::GET, &una, None).await;
    assert_eq!(s, StatusCode::OK, "la Gerencia sí las ve");
    // Una marca que no existe: 404.
    let (s, _, _) = pedir_como(
        &app,
        Some(&admin),
        Method::GET,
        &format!("{ruta}/{}", Uuid::new_v4()),
        None,
    )
    .await;
    assert_eq!(s, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn marcas_una_empresa_no_ve_ni_toca_las_de_otra() {
    let Some((app, _)) = app().await else { return };
    let (a, admin_a, _) = empresa_con_gente(&app).await;
    let (b, admin_b, _) = empresa_con_gente(&app).await;
    let de_a = crear_marca(&app, &admin_a, &a, "Solo de A").await;
    let id_a = de_a["id"].as_str().unwrap();
    crear_marca(&app, &admin_b, &b, "Solo de B").await;
    // El admin de B no ve nada de A: ni la lista, ni la marca, ni puede crear, editar o archivar. Todo es 404.
    let ruta_a = format!("/v1/empresas/{a}/marcas");
    let intentos = [
        (Method::GET, ruta_a.clone(), None),
        (Method::GET, format!("{ruta_a}/{id_a}"), None),
        (Method::POST, ruta_a.clone(), Some(cuerpo("Intrusa"))),
        (
            Method::PATCH,
            format!("{ruta_a}/{id_a}"),
            Some(json!({"version": 1, "nombre": "Robada"})),
        ),
        (Method::POST, format!("{ruta_a}/{id_a}/archivar"), None),
        (Method::POST, format!("{ruta_a}/{id_a}/activar"), None),
    ];
    for (metodo, ruta, c) in intentos {
        let (s, _, _) = pedir_como(&app, Some(&admin_b), metodo.clone(), &ruta, c).await;
        assert_eq!(s, StatusCode::NOT_FOUND, "{metodo} {ruta}");
    }
    // La marca de A pedida desde la ruta de B tampoco existe, y la lista de B solo trae lo suyo.
    let (s, _, _) = pedir_como(
        &app,
        Some(&admin_b),
        Method::GET,
        &format!("/v1/empresas/{b}/marcas/{id_a}"),
        None,
    )
    .await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    let (_, lista, _) = pedir_como(
        &app,
        Some(&admin_b),
        Method::GET,
        &format!("/v1/empresas/{b}/marcas"),
        None,
    )
    .await;
    let nombres: Vec<&str> = lista["datos"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["nombre"].as_str().unwrap())
        .collect();
    assert_eq!(nombres, vec!["Solo de B"]);
    // La de A quedó intacta y admin-plataforma sí la ve.
    let (s, v, _) = pedir(&app, Method::GET, &format!("{ruta_a}/{id_a}"), None).await;
    assert_eq!(
        (s, v["nombre"].as_str(), v["version"].as_i64()),
        (StatusCode::OK, Some("Solo de A"), Some(1))
    );
}

#[tokio::test]
async fn marcas_con_la_empresa_suspendida_o_inexistente() {
    let Some((app, _)) = app().await else { return };
    let (e, admin, _) = empresa_con_gente(&app).await;
    let ruta = format!("/v1/empresas/{e}/marcas");
    crear_marca(&app, &admin, &e, "Kelin").await;
    pedir(&app, Method::POST, &format!("/v1/empresas/{e}/suspender"), None).await;
    // Admin-plataforma ve que está suspendida; el Administrador de la empresa ya no la ve.
    let (s, err, _) = pedir(&app, Method::POST, &ruta, Some(cuerpo("Otra"))).await;
    assert_eq!(
        (s, err["error"]["codigo"].as_str()),
        (StatusCode::CONFLICT, Some("empresa_suspendida"))
    );
    let (s, _, _) = pedir_como(&app, Some(&admin), Method::POST, &ruta, Some(cuerpo("Otra"))).await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    let (s, _, _) = pedir_como(&app, Some(&admin), Method::GET, &ruta, None).await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    // Una empresa que no existe.
    let (s, _, _) = pedir(
        &app,
        Method::GET,
        &format!("/v1/empresas/{}/marcas", Uuid::new_v4()),
        None,
    )
    .await;
    assert_eq!(s, StatusCode::NOT_FOUND);
}

/// La consulta pública que usarán otros módulos, conectada a la base real: da la marca de su empresa y nunca la de otra.
#[tokio::test]
async fn consulta_publica_de_marcas_contra_la_base() {
    let Some((app, pool)) = app().await else { return };
    let (a, admin_a, _) = empresa_con_gente(&app).await;
    let (b, admin_b, _) = empresa_con_gente(&app).await;
    let activa = crear_marca(&app, &admin_a, &a, "Activa").await;
    let archivada = crear_marca(&app, &admin_a, &a, "Archivada").await;
    let de_b = crear_marca(&app, &admin_b, &b, "De B").await;
    pedir_como(
        &app,
        Some(&admin_a),
        Method::POST,
        &format!(
            "/v1/empresas/{a}/marcas/{}/archivar",
            archivada["id"].as_str().unwrap()
        ),
        None,
    )
    .await;
    // La plantilla de render de la activa llega por la consulta pública; la de la archivada, sin ella, va en None.
    let (s, _, _) = pedir_como(
        &app,
        Some(&admin_a),
        Method::PATCH,
        &format!("/v1/empresas/{a}/marcas/{}", activa["id"].as_str().unwrap()),
        Some(json!({"version": 1, "plantilla_render": "escuela_renaser"})),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let consulta = ServicioConsultasMarcas::nuevo(
        LecturaMarcasPg::nuevo(pool.clone()),
        LecturaEmpresasPg::nuevo(pool),
    );
    let id = |v: &Value| MarcaId::desde(Uuid::parse_str(v["id"].as_str().unwrap()).unwrap());
    let empresa = |e: &str| EmpresaId::desde(Uuid::parse_str(e).unwrap());
    let publica = consulta.marca(empresa(&a), id(&activa)).await.unwrap().unwrap();
    assert_eq!(
        (publica.nombre.as_str(), publica.estado),
        ("Activa", EstadoMarcaPublico::Activa)
    );
    assert_eq!(publica.plantilla_render.as_deref(), Some("escuela_renaser"));
    let vieja = consulta
        .marca(empresa(&a), id(&archivada))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(vieja.estado, EstadoMarcaPublico::Archivada);
    assert_eq!(vieja.plantilla_render, None);
    // La marca de B, pedida con la empresa A, no existe; y las activas de A son solo la suya.
    assert_eq!(consulta.marca(empresa(&a), id(&de_b)).await.unwrap(), None);
    let activas = consulta.marcas_activas(empresa(&a)).await.unwrap();
    assert_eq!(
        activas.iter().map(|m| m.id).collect::<Vec<_>>(),
        vec![id(&activa)]
    );
}

#[tokio::test]
async fn hashtag_de_la_marca_null_lo_quita_y_vacio_es_dato_invalido() {
    let Some((app, _)) = app().await else { return };
    let (empresa, admin, _) = empresa_con_gente(&app).await;
    let (s, m, _) = pedir_como(
        &app,
        Some(&admin),
        Method::POST,
        &format!("/v1/empresas/{empresa}/marcas"),
        Some(json!({"nombre": "Escuela", "nombre_corto": "Escuela", "color": "#C8102E", "hashtag": "EscuelaRenaser"})),
    )
    .await;
    assert_eq!(
        (s, m["hashtag"].as_str()),
        (StatusCode::CREATED, Some("#EscuelaRenaser")),
        "{m}"
    );
    let una = format!("/v1/empresas/{empresa}/marcas/{}", m["id"].as_str().unwrap());
    // Sin el campo, no cambia.
    let (s, ed, _) = pedir_como(
        &app,
        Some(&admin),
        Method::PATCH,
        &una,
        Some(json!({"version": 1, "color": "#00FF00"})),
    )
    .await;
    assert_eq!(
        (s, ed["hashtag"].as_str()),
        (StatusCode::OK, Some("#EscuelaRenaser"))
    );
    // Vacío es un dato inválido, con su campo.
    let (s, err, _) = pedir_como(
        &app,
        Some(&admin),
        Method::PATCH,
        &una,
        Some(json!({"version": 2, "hashtag": ""})),
    )
    .await;
    assert_eq!(
        (s, err["error"]["campo"].as_str()),
        (StatusCode::UNPROCESSABLE_ENTITY, Some("hashtag")),
        "{err}"
    );
    // null lo quita.
    let (s, ed, _) = pedir_como(
        &app,
        Some(&admin),
        Method::PATCH,
        &una,
        Some(json!({"version": 2, "hashtag": null})),
    )
    .await;
    assert_eq!((s, ed["hashtag"].clone()), (StatusCode::OK, Value::Null), "{ed}");
}

#[tokio::test]
async fn plantilla_render_de_la_marca_null_la_quita_y_vacia_es_dato_invalido() {
    let Some((app, _)) = app().await else { return };
    let (empresa, admin, _) = empresa_con_gente(&app).await;
    let (s, m, _) = pedir_como(
        &app,
        Some(&admin),
        Method::POST,
        &format!("/v1/empresas/{empresa}/marcas"),
        Some(json!({"nombre": "Escuela", "nombre_corto": "Escuela", "color": "#C8102E", "plantilla_render": "escuela_renaser"})),
    )
    .await;
    assert_eq!(
        (s, m["plantilla_render"].as_str()),
        (StatusCode::CREATED, Some("escuela_renaser")),
        "{m}"
    );
    let una = format!("/v1/empresas/{empresa}/marcas/{}", m["id"].as_str().unwrap());
    // Sin el campo, no cambia.
    let (s, ed, _) = pedir_como(
        &app,
        Some(&admin),
        Method::PATCH,
        &una,
        Some(json!({"version": 1, "color": "#00FF00"})),
    )
    .await;
    assert_eq!(
        (s, ed["plantilla_render"].as_str()),
        (StatusCode::OK, Some("escuela_renaser"))
    );
    // Vacía o con una forma mala es un dato inválido, con su campo.
    for mala in ["", "Con Espacio"] {
        let (s, err, _) = pedir_como(
            &app,
            Some(&admin),
            Method::PATCH,
            &una,
            Some(json!({"version": 2, "plantilla_render": mala})),
        )
        .await;
        assert_eq!(
            (s, err["error"]["campo"].as_str()),
            (StatusCode::UNPROCESSABLE_ENTITY, Some("plantilla_render")),
            "{mala:?}: {err}"
        );
    }
    // null la quita: la marca deja de usar plantillas.
    let (s, ed, _) = pedir_como(
        &app,
        Some(&admin),
        Method::PATCH,
        &una,
        Some(json!({"version": 2, "plantilla_render": null})),
    )
    .await;
    assert_eq!(
        (s, ed["plantilla_render"].clone()),
        (StatusCode::OK, Value::Null),
        "{ed}"
    );
}
