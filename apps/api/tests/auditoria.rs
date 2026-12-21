//! La auditoría (spec 013, pieza C) contra PostgreSQL de verdad, con la app completa y con los adaptadores sueltos:
//! cada cambio deja su fila en la misma transacción (013-R9), la ven solo quienes deben (013-R10) y lo que pide la IA
//! queda con su herramienta (013-R11). Las de seguridad se demuestran rompiendo a propósito lo que protegen: la evidencia
//! está en la entrega de la pieza.
//!
//! Necesita la base de prueba (`TEST_DATABASE_URL` y `TEST_DATABASE_URL_MIGRACIONES`); sin ella se salta, salvo con
//! `EXIGIR_BD=1`.
#![allow(clippy::unwrap_used, clippy::panic)]

mod comun;

use axum::Router;
use axum::body::Body;
use axum::http::{Method, Request, StatusCode};
use axum::middleware::{Next, from_fn};
use comun::{ADMIN, agregar, app_con, correo, crear_empresa, pedir, pedir_como, rol};
use crm_api::auditoria::{ServicioAuditoria, Unidas, rutas};
use empresas_application::ServicioConsultasEmpresas;
use empresas_domain::CambiosEmpresa;
use empresas_outbound::{EscrituraEmpresasPg, LecturaEmpresasPg};
use kernel::{
    Actor, Autor, ConsultaAuditoria, CursorAuditoria, EmpresaId, EventoAuditoria, Limite, Membresia, Permiso,
    RegistrarAuditoria, UsuarioId, Version,
};
use plataforma::bd::transaccion_de;
use serde_json::{Value, json};
use sqlx::PgPool;
use std::sync::Arc;
use tower::ServiceExt;
use usuarios_domain::EstadoMembresia;
use usuarios_outbound::{EscrituraUsuariosPg, LecturaUsuariosPg};
use uuid::Uuid;

/// Una fila de auditoría como la ve una prueba: lo que importa de cada columna.
#[derive(Debug, Clone, PartialEq)]
struct Fila {
    accion: String,
    entidad: String,
    entidad_id: Option<Uuid>,
    actor_tipo: String,
    usuario_id: Option<Uuid>,
    resultado: String,
    herramienta: Option<String>,
    id_pedido: Option<String>,
    cambios: Option<Value>,
}

type FilaSql = (
    String,
    String,
    Option<Uuid>,
    String,
    Option<Uuid>,
    String,
    Option<String>,
    Option<String>,
    Option<String>,
);

const LEER_EMPRESAS: &str = "SELECT accion, entidad, entidad_id, actor_tipo, usuario_id, resultado, herramienta, \
    id_pedido, cambios::text FROM empresas.auditoria WHERE empresa_id = $1 ORDER BY creado_en, id";
const LEER_USUARIOS: &str = "SELECT accion, entidad, entidad_id, actor_tipo, usuario_id, resultado, herramienta, \
    id_pedido, cambios::text FROM usuarios.auditoria WHERE empresa_id = $1 ORDER BY creado_en, id";

/// Las filas de la tabla de auditoría de un módulo (`empresas` o `usuarios`) para esa empresa, de la más vieja a la más
/// nueva, leídas con el pool de la app y la empresa fijada, como las lee el servicio.
async fn filas(pool: &PgPool, modulo: &str, empresa: &str) -> Vec<Fila> {
    let sql = if modulo == "empresas" {
        LEER_EMPRESAS
    } else {
        LEER_USUARIOS
    };
    let empresa = Uuid::parse_str(empresa).unwrap();
    let mut tx = transaccion_de(pool, EmpresaId::desde(empresa)).await.unwrap();
    let filas: Vec<FilaSql> = sqlx::query_as(sql)
        .bind(empresa)
        .fetch_all(&mut *tx)
        .await
        .unwrap();
    filas
        .into_iter()
        .map(|f| Fila {
            accion: f.0,
            entidad: f.1,
            entidad_id: f.2,
            actor_tipo: f.3,
            usuario_id: f.4,
            resultado: f.5,
            herramienta: f.6,
            id_pedido: f.7,
            cambios: f.8.map(|t| serde_json::from_str(&t).unwrap()),
        })
        .collect()
}

fn uuid(texto: &str) -> Uuid {
    Uuid::parse_str(texto).unwrap()
}

/// Crea una empresa y a Rosa (Administrador) y Juan (Gerencia); devuelve la empresa, el id de Rosa y los correos.
async fn empresa_con_gente(app: &Router) -> (String, String, String, String) {
    let empresa = crear_empresa(app).await["id"].as_str().unwrap().to_owned();
    let (rosa, juan) = (correo("rosa"), correo("juan"));
    let rosa_id = agregar(app, &empresa, &rosa, "Administrador").await;
    agregar(app, &empresa, &juan, "Gerencia").await;
    (empresa, rosa_id, rosa, juan)
}

// Aceptación: 013-R9
#[tokio::test]
async fn cada_cambio_de_usuarios_deja_su_fila_con_quien_lo_hizo_y_lo_que_cambio() {
    let Some((app, pool)) = app_con(comun::keycloak().await).await else {
        return;
    };
    let (empresa, rosa_id, rosa, _) = empresa_con_gente(&app).await;
    let como_rosa = format!("persona:{rosa}");
    let usuarios = format!("/v1/empresas/{empresa}/usuarios");
    let (marketing, gerencia) = (
        rol(&app, &empresa, "Marketing").await,
        rol(&app, &empresa, "Gerencia").await,
    );

    let (s, ana, pedido) = pedir_como(
        &app,
        Some(&como_rosa),
        Method::POST,
        &usuarios,
        Some(json!({"correo": correo("ana"), "nombre": "Ana", "rol_id": marketing})),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED);
    let ana_id = ana["usuario_id"].as_str().unwrap().to_owned();
    let ana_url = format!("{usuarios}/{ana_id}");
    for (metodo, ruta, cuerpo) in [
        (
            Method::PATCH,
            ana_url.clone(),
            Some(json!({"version": 1, "rol_id": gerencia})),
        ),
        (Method::POST, format!("{ana_url}/suspender"), None),
        (Method::POST, format!("{ana_url}/activar"), None),
    ] {
        assert_eq!(
            pedir_como(&app, Some(&como_rosa), metodo, &ruta, cuerpo).await.0,
            StatusCode::OK
        );
    }

    let hechas = filas(&pool, "usuarios", &empresa).await;
    // Las dos altas de `empresa_con_gente` las hizo admin-plataforma (sin persona); las de Ana, Rosa.
    let acciones: Vec<_> = hechas.iter().map(|f| f.accion.as_str()).collect();
    assert_eq!(
        acciones,
        [
            "agregar",
            "agregar",
            "agregar",
            "cambiar_rol",
            "suspender",
            "activar"
        ]
    );
    let alta_de_ana = &hechas[2];
    assert_eq!(
        (
            alta_de_ana.entidad.as_str(),
            alta_de_ana.entidad_id,
            alta_de_ana.actor_tipo.as_str()
        ),
        ("membresia", Some(uuid(&ana_id)), "equipo")
    );
    assert_eq!(alta_de_ana.usuario_id, Some(uuid(&rosa_id)), "quién actuó: Rosa");
    assert_eq!(alta_de_ana.resultado, "hecho");
    assert_eq!(
        alta_de_ana.id_pedido, pedido,
        "el id del pedido cruza con las trazas"
    );
    assert_eq!(
        alta_de_ana.cambios,
        Some(json!({"antes": null, "despues": {"rol_id": marketing, "estado": "activa"}}))
    );
    assert_eq!(
        hechas[0].usuario_id, None,
        "admin-plataforma sin persona enlazada"
    );
    assert_eq!(
        hechas[3].cambios,
        Some(json!({"antes": {"rol_id": marketing}, "despues": {"rol_id": gerencia}}))
    );
    assert_eq!(
        hechas[4].cambios,
        Some(json!({"antes": {"estado": "activa"}, "despues": {"estado": "suspendida"}}))
    );
    assert_eq!(
        hechas[5].cambios,
        Some(json!({"antes": {"estado": "suspendida"}, "despues": {"estado": "activa"}}))
    );
    // Nada de datos personales ni de secretos en `cambios`.
    let texto = format!("{hechas:?}");
    assert!(!texto.contains("@renaser.pe"), "el correo no va en la auditoría");
}

// Aceptación: 013-R9
#[tokio::test]
async fn cada_cambio_de_empresas_deja_su_fila_y_repetir_un_estado_no_deja_otra() {
    let Some((app, pool)) = app_con(comun::keycloak().await).await else {
        return;
    };
    let creada = crear_empresa(&app).await;
    let empresa = creada["id"].as_str().unwrap().to_owned();
    let url = format!("/v1/empresas/{empresa}");
    // Un RUC distinto en cada corrida: es único en toda la base y la de prueba se reutiliza entre corridas.
    let ruc = format!("20{:09}", Uuid::new_v4().as_u128() % 1_000_000_000);
    let (s, _, pedido) = pedir(
        &app,
        Method::PATCH,
        &url,
        Some(json!({"version": 1, "nombre": "Renaser SAC", "ruc": ruc})),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    for ruta in ["suspender", "suspender", "activar"] {
        assert_eq!(
            pedir(&app, Method::POST, &format!("{url}/{ruta}"), None).await.0,
            StatusCode::OK
        );
    }

    let hechas = filas(&pool, "empresas", &empresa).await;
    let acciones: Vec<_> = hechas.iter().map(|f| f.accion.as_str()).collect();
    assert_eq!(
        acciones,
        ["crear", "editar", "suspender", "activar"],
        "la 2.ª suspensión no cambió nada"
    );
    assert!(
        hechas
            .iter()
            .all(|f| f.entidad == "empresa" && f.entidad_id == Some(uuid(&empresa)))
    );
    assert!(
        hechas
            .iter()
            .all(|f| f.actor_tipo == "equipo" && f.resultado == "hecho")
    );
    assert_eq!(
        hechas[0].cambios,
        Some(json!({"antes": null, "despues": {
            "nombre": "Renaser", "slug": creada["slug"], "ruc": null, "zona_horaria": "America/Lima", "estado": "activa"
        }}))
    );
    assert_eq!(hechas[1].id_pedido, pedido);
    assert_eq!(
        hechas[1].cambios,
        Some(
            json!({"antes": {"nombre": "Renaser", "ruc": null}, "despues": {"nombre": "Renaser SAC", "ruc": ruc}})
        ),
        "solo lo que cambió: la zona horaria no está"
    );
    assert_eq!(
        hechas[2].cambios,
        Some(json!({"antes": {"estado": "activa"}, "despues": {"estado": "suspendida"}}))
    );
}

// Aceptación: 013-R9
#[tokio::test]
async fn si_el_cambio_falla_no_queda_fila() {
    let Some((app, pool)) = app_con(comun::keycloak().await).await else {
        return;
    };
    let (empresa, _, _, juan) = empresa_con_gente(&app).await;
    let antes_e = filas(&pool, "empresas", &empresa).await.len();
    let antes_u = filas(&pool, "usuarios", &empresa).await.len();
    let url = format!("/v1/empresas/{empresa}");
    // Versión vieja (409), dato inválido (422) y empresa repetida (409): fallan y no anotan.
    let (s, ..) = pedir(
        &app,
        Method::PATCH,
        &url,
        Some(json!({"version": 9, "nombre": "Otro"})),
    )
    .await;
    assert_eq!(s, StatusCode::CONFLICT);
    let (s, ..) = pedir(
        &app,
        Method::PATCH,
        &url,
        Some(json!({"version": 1, "ruc": "123"})),
    )
    .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    let slug = pedir(&app, Method::GET, &url, None).await.1["slug"].clone();
    let (s, ..) = pedir(
        &app,
        Method::POST,
        "/v1/empresas",
        Some(json!({"nombre": "Copia", "slug": slug})),
    )
    .await;
    assert_eq!(s, StatusCode::CONFLICT);
    // En usuarios: la misma persona dos veces (409), versión vieja (409) y sin permiso (403).
    let gerencia = rol(&app, &empresa, "Gerencia").await;
    let usuarios = format!("{url}/usuarios");
    let repetida = json!({"correo": juan, "nombre": "Juan", "rol_id": gerencia});
    assert_eq!(
        pedir(&app, Method::POST, &usuarios, Some(repetida.clone()))
            .await
            .0,
        StatusCode::CONFLICT
    );
    let (s, lista, _) = pedir(&app, Method::GET, &usuarios, None).await;
    assert_eq!(s, StatusCode::OK);
    let juan_id = lista["datos"]
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["correo"] == juan.as_str())
        .unwrap()["usuario_id"]
        .clone();
    let patch = format!("{usuarios}/{}", juan_id.as_str().unwrap());
    let (s, ..) = pedir(
        &app,
        Method::PATCH,
        &patch,
        Some(json!({"version": 9, "rol_id": gerencia})),
    )
    .await;
    assert_eq!(s, StatusCode::CONFLICT);
    let como_juan = format!("persona:{juan}");
    assert_eq!(
        pedir_como(&app, Some(&como_juan), Method::POST, &usuarios, Some(repetida))
            .await
            .0,
        StatusCode::FORBIDDEN
    );
    assert_eq!(filas(&pool, "empresas", &empresa).await.len(), antes_e);
    assert_eq!(filas(&pool, "usuarios", &empresa).await.len(), antes_u);
}

/// Un `x-request-id` más largo que lo que admite la tabla: hace fallar el `INSERT` de auditoría y nada más.
fn id_que_rompe_la_auditoria() -> String {
    "x".repeat(plataforma::auditoria::MAXIMO_ID_PEDIDO + 1)
}

// Aceptación: 013-R9
#[tokio::test]
async fn si_la_fila_de_auditoria_falla_el_cambio_de_empresas_no_se_guarda() {
    let Some((app, pool)) = app_con(comun::keycloak().await).await else {
        return;
    };
    let empresa = crear_empresa(&app).await["id"].as_str().unwrap().to_owned();
    let escritura = EscrituraEmpresasPg::nuevo(pool.clone());
    let autor = Autor::ia(UsuarioId::desde(Uuid::from_u128(1)), "prueba").unwrap();
    // Editar: el cambio es válido (versión 1) pero la fila de auditoría no entra.
    let cambios = CambiosEmpresa::validar(Some("Nombre que no debe quedar"), None, None).unwrap();
    let r = plataforma::auditoria::con_id_de_pedido(
        id_que_rompe_la_auditoria(),
        escritura_editar(&escritura, &autor, &empresa, &cambios),
    )
    .await;
    assert!(r.is_err(), "si la fila falla, el cambio falla");
    let (_, e, _) = pedir(&app, Method::GET, &format!("/v1/empresas/{empresa}"), None).await;
    assert_eq!(
        (e["nombre"].as_str(), e["version"].as_i64()),
        (Some("Renaser"), Some(1)),
        "no se guardó"
    );
    // Suspender: igual.
    let r = plataforma::auditoria::con_id_de_pedido(id_que_rompe_la_auditoria(), async {
        empresas_application::ports::outbound::GuardarEmpresa::cambiar_estado(
            &escritura,
            &autor,
            EmpresaId::desde(uuid(&empresa)),
            empresas_domain::EstadoEmpresa::Suspendida,
        )
        .await
    })
    .await;
    assert!(r.is_err());
    let (_, e, _) = pedir(&app, Method::GET, &format!("/v1/empresas/{empresa}"), None).await;
    assert_eq!(e["estado"], "activa");
    // Crear: la empresa tampoco queda.
    let slug = comun::slug();
    let nueva = empresas_domain::NuevaEmpresa::validar("Fantasma", &slug, None, None).unwrap();
    let r = plataforma::auditoria::con_id_de_pedido(id_que_rompe_la_auditoria(), async {
        empresas_application::ports::outbound::GuardarEmpresa::crear(&escritura, &autor, &nueva).await
    })
    .await;
    assert!(r.is_err());
    let hay: i64 = sqlx::query_scalar("SELECT count(*) FROM empresas.empresas WHERE slug = $1")
        .bind(&slug)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(hay, 0, "la empresa no quedó guardada");
    assert_eq!(
        filas(&pool, "empresas", &empresa).await.len(),
        1,
        "solo la creación del principio"
    );
}

/// `GuardarEmpresa::editar` con la versión 1, para no repetir el camino largo.
async fn escritura_editar(
    escritura: &EscrituraEmpresasPg,
    autor: &Autor,
    empresa: &str,
    cambios: &CambiosEmpresa,
) -> Result<empresas_domain::Empresa, empresas_application::ports::outbound::ErrorGuardar> {
    empresas_application::ports::outbound::GuardarEmpresa::editar(
        escritura,
        autor,
        EmpresaId::desde(uuid(empresa)),
        cambios,
        Version(1),
    )
    .await
}

// Aceptación: 013-R9
#[tokio::test]
async fn si_la_fila_de_auditoria_falla_el_cambio_de_usuarios_no_se_guarda() {
    use usuarios_application::ports::outbound::GuardarMiembro;
    let Some((app, pool)) = app_con(comun::keycloak().await).await else {
        return;
    };
    let (empresa, _, _, juan) = empresa_con_gente(&app).await;
    let escritura = EscrituraUsuariosPg::nuevo(pool.clone());
    let autor = Autor::sistema();
    let (e, juan_id) = (
        EmpresaId::desde(uuid(&empresa)),
        juan_id(&app, &empresa, &juan).await,
    );
    let r = plataforma::auditoria::con_id_de_pedido(
        id_que_rompe_la_auditoria(),
        escritura.cambiar_estado(
            &autor,
            e,
            juan_id,
            EstadoMembresia::Suspendida,
            usuarios_domain::Facultad::ConAdministrador,
        ),
    )
    .await;
    assert!(r.is_err(), "si la fila falla, el cambio falla");
    let (_, m, _) = pedir(
        &app,
        Method::GET,
        &format!("/v1/empresas/{empresa}/usuarios/{juan_id}"),
        None,
    )
    .await;
    assert_eq!(
        (m["estado"].as_str(), m["version"].as_i64()),
        (Some("activa"), Some(1)),
        "no se guardó"
    );
    // Agregar: la persona nueva tampoco queda en la empresa.
    let nuevo = usuarios_domain::NuevoMiembro::validar(&correo("fantasma"), "Fantasma").unwrap();
    let marketing = kernel::RolId::desde(uuid(&rol(&app, &empresa, "Marketing").await));
    let r = plataforma::auditoria::con_id_de_pedido(
        id_que_rompe_la_auditoria(),
        escritura.agregar(
            &autor,
            e,
            &nuevo,
            marketing,
            usuarios_domain::Facultad::ConAdministrador,
        ),
    )
    .await;
    assert!(r.is_err());
    let (_, lista, _) = pedir(
        &app,
        Method::GET,
        &format!("/v1/empresas/{empresa}/usuarios"),
        None,
    )
    .await;
    assert_eq!(lista["datos"].as_array().unwrap().len(), 2, "solo Rosa y Juan");
}

/// El id de la persona con ese correo en la empresa.
async fn juan_id(app: &Router, empresa: &str, correo: &str) -> UsuarioId {
    let (_, lista, _) = pedir(
        app,
        Method::GET,
        &format!("/v1/empresas/{empresa}/usuarios"),
        None,
    )
    .await;
    let id = lista["datos"]
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["correo"] == correo)
        .unwrap()["usuario_id"]
        .as_str()
        .unwrap()
        .to_owned();
    UsuarioId::desde(uuid(&id))
}

/// Ejecuta `sql` con la empresa fijada, como la app (`crm_app`), y devuelve el código SQLSTATE del error, si lo hubo.
async fn codigo_de_error(pool: &PgPool, empresa: Option<EmpresaId>, sql: &'static str) -> Option<String> {
    let mut tx = match empresa {
        Some(e) => transaccion_de(pool, e).await.unwrap(),
        None => plataforma::bd::transaccion(pool).await.unwrap(),
    };
    match sqlx::query(sql).execute(&mut *tx).await {
        Ok(_) => None,
        Err(sqlx::Error::Database(d)) => d.code().map(|c| c.to_string()),
        Err(e) => panic!("error inesperado: {e}"),
    }
}

// Aceptación: 013-R9
#[tokio::test]
async fn la_app_no_puede_corregir_ni_borrar_la_auditoria() {
    let Some((app, pool)) = app_con(comun::keycloak().await).await else {
        return;
    };
    let empresa = crear_empresa(&app).await["id"].as_str().unwrap().to_owned();
    let e = EmpresaId::desde(uuid(&empresa));
    // 42501 = insufficient_privilege: crm_app solo tiene INSERT y SELECT.
    for sql in [
        "UPDATE empresas.auditoria SET accion = 'borrada'",
        "DELETE FROM empresas.auditoria",
        "TRUNCATE empresas.auditoria",
        "UPDATE usuarios.auditoria SET accion = 'borrada'",
        "DELETE FROM usuarios.auditoria",
        "TRUNCATE usuarios.auditoria",
    ] {
        assert_eq!(
            codigo_de_error(&pool, Some(e), sql).await.as_deref(),
            Some("42501"),
            "{sql}"
        );
    }
    assert_eq!(
        filas(&pool, "empresas", &empresa).await.len(),
        1,
        "la fila sigue ahí"
    );
}

// Aceptación: 013-R9
#[tokio::test]
async fn la_seguridad_por_fila_esconde_la_auditoria_ajena_y_no_deja_escribir_en_otra_empresa() {
    let Some((app, pool)) = app_con(comun::keycloak().await).await else {
        return;
    };
    let (a, b) = (
        crear_empresa(&app).await["id"].as_str().unwrap().to_owned(),
        crear_empresa(&app).await["id"].as_str().unwrap().to_owned(),
    );
    let (ea, eb) = (EmpresaId::desde(uuid(&a)), uuid(&b));
    // Fijada la empresa A, la fila de B no se ve (ni por su id, ni sin filtro).
    let mut tx = transaccion_de(&pool, ea).await.unwrap();
    let de_b: i64 = sqlx::query_scalar("SELECT count(*) FROM empresas.auditoria WHERE empresa_id = $1")
        .bind(eb)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    let todas: Vec<Uuid> = sqlx::query_scalar("SELECT DISTINCT empresa_id FROM empresas.auditoria")
        .fetch_all(&mut *tx)
        .await
        .unwrap();
    assert_eq!((de_b, todas), (0, vec![uuid(&a)]));
    // Y no deja anotar una fila de B estando fijada A: 42501 = viola la política de seguridad por fila.
    let intento = sqlx::query(
        "INSERT INTO empresas.auditoria (empresa_id, actor_tipo, accion, entidad, resultado) \
         VALUES ($1, 'sistema', 'crear', 'empresa', 'hecho')",
    )
    .bind(eb)
    .execute(&mut *tx)
    .await;
    assert!(matches!(intento, Err(sqlx::Error::Database(d)) if d.code().as_deref() == Some("42501")));
    drop(tx);
    // Sin empresa fijada no se ve nada, ni siquiera con la fila de A existiendo.
    let mut tx = plataforma::bd::transaccion(&pool).await.unwrap();
    for sql in [
        "SELECT count(*) FROM empresas.auditoria",
        "SELECT count(*) FROM usuarios.auditoria",
    ] {
        let n: i64 = sqlx::query_scalar(sql).fetch_one(&mut *tx).await.unwrap();
        assert_eq!(n, 0, "{sql}");
    }
}

/// Intenta anotar una fila con esos valores (columnas de la tabla, en SQL fijo) y dice con qué código falló, si falló.
async fn intento_de_fila(pool: &PgPool, empresa: Uuid, sql: &'static str) -> Option<String> {
    let mut tx = transaccion_de(pool, EmpresaId::desde(empresa)).await.unwrap();
    match sqlx::query(sql).bind(empresa).execute(&mut *tx).await {
        Ok(_) => None,
        Err(sqlx::Error::Database(d)) => d.code().map(|c| c.to_string()),
        Err(e) => panic!("error inesperado: {e}"),
    }
}

/// Un `INSERT` en `empresas.auditoria` con la empresa en `$1` y los valores de `actor_tipo, usuario_id, herramienta,
/// accion, entidad, resultado, cambios, id_pedido`, en ese orden.
macro_rules! fila {
    ($valores:literal) => {
        concat!(
            "INSERT INTO empresas.auditoria (empresa_id, actor_tipo, usuario_id, herramienta, accion, entidad, \
             resultado, cambios, id_pedido) VALUES ($1, ",
            $valores,
            ")"
        )
    };
}

// Aceptación: 013-R11
#[tokio::test]
async fn la_tabla_rechaza_las_filas_que_no_tienen_la_forma_comun() {
    let Some((app, pool)) = app_con(comun::keycloak().await).await else {
        return;
    };
    let empresa = uuid(crear_empresa(&app).await["id"].as_str().unwrap());
    // 23514 = check_violation. Cada una rompe una regla de la forma común; la última, válida, entra.
    let malas: [(&str, &str); 9] = [
        (
            fila!("'robot', NULL, NULL, 'a', 'e', 'hecho', NULL, NULL"),
            "actor_tipo fuera de la lista",
        ),
        (
            fila!("'equipo', NULL, NULL, 'a', 'e', 'quizás', NULL, NULL"),
            "resultado fuera de la lista",
        ),
        (
            fila!("'equipo', NULL, 'crear_publicacion', 'a', 'e', 'hecho', NULL, NULL"),
            "herramienta sin ser IA",
        ),
        (
            fila!("'ia', '00000000-0000-0000-0000-000000000001', NULL, 'a', 'e', 'hecho', NULL, NULL"),
            "IA sin herramienta",
        ),
        (
            fila!("'ia', NULL, 'crear_publicacion', 'a', 'e', 'hecho', NULL, NULL"),
            "IA sin persona",
        ),
        (
            fila!("'equipo', NULL, NULL, 'a', 'e', 'negado', '{\"antes\":null,\"despues\":{}}', NULL"),
            "negado con cambios",
        ),
        (
            fila!("'equipo', NULL, NULL, 'a', 'e', 'hecho', '{\"solo\":1}', NULL"),
            "cambios sin antes y despues",
        ),
        (
            fila!("'equipo', NULL, NULL, 'a', 'e', 'hecho', '[1]', NULL"),
            "cambios que no es un objeto",
        ),
        (
            fila!(
                "'equipo', NULL, NULL, 'a', 'e', 'hecho', NULL, 'xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx'"
            ),
            "id_pedido de más de 100",
        ),
    ];
    for (sql, motivo) in malas {
        assert_eq!(
            intento_de_fila(&pool, empresa, sql).await.as_deref(),
            Some("23514"),
            "{motivo}"
        );
    }
    let buena = fila!(
        "'ia', '00000000-0000-0000-0000-000000000001', 'crear_publicacion', 'a', 'e', 'hecho', NULL, NULL"
    );
    assert_eq!(
        intento_de_fila(&pool, empresa, buena).await,
        None,
        "una fila válida sí entra"
    );
}

// Aceptación: 013-R11
#[tokio::test]
async fn lo_que_pide_la_ia_queda_con_su_herramienta_la_persona_y_si_se_hizo_o_se_nego() {
    use usuarios_application::ports::outbound::GuardarMiembro;
    let Some((app, pool)) = app_con(comun::keycloak().await).await else {
        return;
    };
    let (empresa, rosa_id, _, juan) = empresa_con_gente(&app).await;
    let (e, rosa) = (EmpresaId::desde(uuid(&empresa)), UsuarioId::desde(uuid(&rosa_id)));
    let juan = juan_id(&app, &empresa, &juan).await;
    let editar = Autor::ia(rosa, "cambiar_nombre_empresa").unwrap();
    let suspender = Autor::ia(rosa, "suspender_persona").unwrap();

    // Hecho: la IA pidió y el sistema ejecutó por el mismo puerto de escritura que usa una persona.
    let cambios = CambiosEmpresa::validar(Some("Nombre que pidió la IA"), None, None).unwrap();
    escritura_editar(
        &EscrituraEmpresasPg::nuevo(pool.clone()),
        &editar,
        &empresa,
        &cambios,
    )
    .await
    .unwrap();
    EscrituraUsuariosPg::nuevo(pool.clone())
        .cambiar_estado(
            &suspender,
            e,
            juan,
            EstadoMembresia::Suspendida,
            usuarios_domain::Facultad::ConAdministrador,
        )
        .await
        .unwrap();
    // Negado: lo que la IA pidió y no se le dejó hacer también queda, sin cambios.
    let negado_e = EventoAuditoria::nuevo(e, editar.clone(), "suspender", "empresa")
        .sobre(e.valor())
        .negado();
    EscrituraEmpresasPg::nuevo(pool.clone())
        .registrar(&negado_e)
        .await
        .unwrap();
    let negado_u = EventoAuditoria::nuevo(e, suspender.clone(), "cambiar_rol", "membresia")
        .sobre(juan.valor())
        .negado();
    EscrituraUsuariosPg::nuevo(pool.clone())
        .registrar(&negado_u)
        .await
        .unwrap();

    let de_empresas = filas(&pool, "empresas", &empresa).await;
    let de_usuarios = filas(&pool, "usuarios", &empresa).await;
    let hecho_e = &de_empresas[1];
    assert_eq!(
        (
            hecho_e.actor_tipo.as_str(),
            hecho_e.herramienta.as_deref(),
            hecho_e.usuario_id,
            hecho_e.resultado.as_str()
        ),
        ("ia", Some("cambiar_nombre_empresa"), Some(rosa.valor()), "hecho")
    );
    assert_eq!(hecho_e.accion, "editar");
    assert!(hecho_e.cambios.is_some());
    let negado = &de_empresas[2];
    assert_eq!(
        (
            negado.actor_tipo.as_str(),
            negado.herramienta.as_deref(),
            negado.usuario_id,
            negado.resultado.as_str()
        ),
        ("ia", Some("cambiar_nombre_empresa"), Some(rosa.valor()), "negado")
    );
    assert_eq!(
        (negado.accion.as_str(), negado.cambios.clone()),
        ("suspender", None)
    );
    let (hecho_u, negado_u) = (&de_usuarios[2], &de_usuarios[3]);
    assert_eq!(
        (
            hecho_u.actor_tipo.as_str(),
            hecho_u.herramienta.as_deref(),
            hecho_u.resultado.as_str()
        ),
        ("ia", Some("suspender_persona"), "hecho")
    );
    assert_eq!(
        (negado_u.resultado.as_str(), negado_u.entidad_id),
        ("negado", Some(juan.valor()))
    );

    // Y quien la lee por la ruta ve lo mismo.
    let (s, lista, _) = pedir(
        &app,
        Method::GET,
        &format!("/v1/empresas/{empresa}/auditoria?limite=100"),
        None,
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let de_ia: Vec<_> = lista["datos"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|f| f["actor_tipo"] == "ia")
        .collect();
    assert_eq!(de_ia.len(), 4);
    assert!(
        de_ia
            .iter()
            .all(|f| f["usuario_id"] == rosa_id.as_str() && f["herramienta"].is_string())
    );
    assert_eq!(de_ia.iter().filter(|f| f["resultado"] == "negado").count(), 2);
}

/// Una página como la devuelve la ruta: los datos y el cursor de la siguiente.
async fn leer_pagina(app: &Router, token: &str, empresa: &str, consulta: &str) -> (StatusCode, Value) {
    let ruta = format!("/v1/empresas/{empresa}/auditoria{consulta}");
    let (s, cuerpo, _) = pedir_como(app, Some(token), Method::GET, &ruta, None).await;
    (s, cuerpo)
}

/// Qué cambió en cada fila, de la más nueva a la más vieja: `entidad:accion`.
fn resumen(pagina: &Value) -> Vec<String> {
    pagina["datos"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| {
            format!(
                "{}:{}",
                f["entidad"].as_str().unwrap(),
                f["accion"].as_str().unwrap()
            )
        })
        .collect()
}

// Aceptación: 013-R10
#[tokio::test]
async fn admin_plataforma_ve_los_dos_modulos_juntos_de_la_mas_nueva_a_la_mas_vieja_y_por_paginas() {
    let Some((app, _)) = app_con(comun::keycloak().await).await else {
        return;
    };
    let (empresa, _, _, juan) = empresa_con_gente(&app).await;
    let url = format!("/v1/empresas/{empresa}");
    let juan_id = juan_id(&app, &empresa, &juan).await;
    pedir(
        &app,
        Method::PATCH,
        &url,
        Some(json!({"version": 1, "nombre": "Renaser SAC"})),
    )
    .await;
    pedir(
        &app,
        Method::POST,
        &format!("{url}/usuarios/{juan_id}/suspender"),
        None,
    )
    .await;
    pedir(
        &app,
        Method::POST,
        &format!("{url}/usuarios/{juan_id}/activar"),
        None,
    )
    .await;
    pedir(&app, Method::POST, &format!("{url}/suspender"), None).await;
    pedir(&app, Method::POST, &format!("{url}/activar"), None).await;

    let (s, todo) = leer_pagina(&app, ADMIN, &empresa, "?limite=100").await;
    assert_eq!(s, StatusCode::OK);
    // El orden de los pedidos, al revés, con los dos módulos entreverados por fecha.
    let esperado = [
        "empresa:activar",
        "empresa:suspender",
        "membresia:activar",
        "membresia:suspender",
        "empresa:editar",
        "membresia:agregar",
        "membresia:agregar",
        "empresa:crear",
    ];
    assert_eq!(resumen(&todo), esperado);
    assert_eq!(todo["siguiente"], Value::Null);

    // Por páginas de 3: 3 + 3 + 2, sin repetir ni saltarse ninguna, y la suma es la lista entera.
    let mut vistas = Vec::new();
    let mut cursor = String::new();
    let mut tamanos = Vec::new();
    loop {
        let (s, p) = leer_pagina(&app, ADMIN, &empresa, &format!("?limite=3{cursor}")).await;
        assert_eq!(s, StatusCode::OK);
        tamanos.push(p["datos"].as_array().unwrap().len());
        vistas.extend(p["datos"].as_array().unwrap().iter().map(|f| f["id"].clone()));
        match p["siguiente"].as_str() {
            Some(c) => cursor = format!("&despues={c}"),
            None => break,
        }
    }
    assert_eq!(tamanos, [3, 3, 2]);
    let ids: Vec<Value> = todo["datos"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["id"].clone())
        .collect();
    assert_eq!(vistas, ids);
}

// Aceptación: 013-R10
#[tokio::test]
async fn la_ruta_de_auditoria_niega_a_los_demas_y_valida_lo_que_recibe() {
    let Some((app, _)) = app_con(comun::keycloak().await).await else {
        return;
    };
    let (empresa, _, _, juan) = empresa_con_gente(&app).await;
    let (_, _, otra_rosa, _) = empresa_con_gente(&app).await;
    let ruta = |e: &str| format!("/v1/empresas/{e}/auditoria");
    let con = |t: &str, e: &str| {
        let (app, t, ruta) = (app.clone(), t.to_owned(), ruta(e));
        async move { pedir_como(&app, Some(&t), Method::GET, &ruta, None).await }
    };
    // Gerencia no tiene `auditoria:ver`: 403. Un Administrador de otra empresa no la ve: 404.
    let (s, e, _) = con(&format!("persona:{juan}"), &empresa).await;
    assert_eq!(
        (s, e["error"]["codigo"].as_str()),
        (StatusCode::FORBIDDEN, Some("sin_permiso"))
    );
    assert_eq!(
        con(&format!("persona:{otra_rosa}"), &empresa).await.0,
        StatusCode::NOT_FOUND
    );
    // Una empresa que no existe es 404 hasta para admin-plataforma; sin token es 401.
    assert_eq!(
        con(ADMIN, &Uuid::new_v4().to_string()).await.0,
        StatusCode::NOT_FOUND
    );
    let (s, ..) = pedir_como(&app, None, Method::GET, &ruta(&empresa), None).await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);
    // Lo que se manda se valida: un cursor inventado, un parámetro de más y un id que no es UUID son 400.
    for mala in ["?despues=cualquier-cosa", "?despues=1_no-uuid", "?otro=1"] {
        let (s, _) = leer_pagina(&app, ADMIN, &empresa, mala).await;
        assert_eq!(s, StatusCode::BAD_REQUEST, "{mala}");
    }
    assert_eq!(con(ADMIN, "no-es-uuid").await.0, StatusCode::BAD_REQUEST);
    // `limite=0` se lleva a 1, como en las demás listas.
    let (s, p) = leer_pagina(&app, ADMIN, &empresa, "?limite=0").await;
    assert_eq!((s, p["datos"].as_array().unwrap().len()), (StatusCode::OK, 1));
}

/// La ruta de auditoría con el servicio real sobre la base, pero con un actor fijo que decide la prueba: así se prueba la
/// regla de `auditoria:ver` sin depender de cómo llegan hoy los permisos desde la base (pieza A).
fn ruta_con_actor(pool: &PgPool, actor: Actor) -> Router {
    let empresas = Arc::new(ServicioConsultasEmpresas::nuevo(LecturaEmpresasPg::nuevo(
        pool.clone(),
    )));
    let fuentes = Unidas(
        LecturaEmpresasPg::nuevo(pool.clone()),
        LecturaUsuariosPg::nuevo(pool.clone()),
    );
    rutas(Arc::new(ServicioAuditoria::nuevo(empresas, fuentes))).layer(from_fn(
        move |mut req: Request<Body>, next: Next| {
            let actor = actor.clone();
            async move {
                req.extensions_mut().insert(actor);
                next.run(req).await
            }
        },
    ))
}

fn administrador(empresa: &str, permisos: &[Permiso], activa: bool) -> Actor {
    Actor {
        usuario: Some(UsuarioId::desde(Uuid::new_v4())),
        admin_plataforma: false,
        membresias: vec![Membresia {
            empresa: EmpresaId::desde(uuid(empresa)),
            rol: "Administrador".into(),
            permisos: permisos.to_vec(),
            marcas: None,
            activa,
        }],
    }
}

/// Pide la auditoría de `empresa` con ese actor y devuelve el estado.
async fn ver_como(pool: &PgPool, actor: Actor, empresa: &str) -> StatusCode {
    let req = Request::get(format!("/v1/empresas/{empresa}/auditoria"))
        .body(Body::empty())
        .unwrap();
    ruta_con_actor(pool, actor).oneshot(req).await.unwrap().status()
}

// Aceptación: 013-R10
#[tokio::test]
async fn el_administrador_con_auditoria_ver_la_ve_y_sin_el_permiso_o_ajeno_no() {
    let Some((app, pool)) = app_con(comun::keycloak().await).await else {
        return;
    };
    let (empresa, ..) = empresa_con_gente(&app).await;
    let (otra, ..) = empresa_con_gente(&app).await;
    let con_permiso = [Permiso::AuditoriaVer];
    assert_eq!(
        ver_como(&pool, administrador(&empresa, &con_permiso, true), &empresa).await,
        StatusCode::OK
    );
    // El nombre del rol no da el permiso: un «Administrador» sin `auditoria:ver` recibe 403.
    assert_eq!(
        ver_como(
            &pool,
            administrador(&empresa, &[Permiso::PersonasManejar], true),
            &empresa
        )
        .await,
        StatusCode::FORBIDDEN
    );
    // Con el permiso, pero en OTRA empresa, o con la membresía suspendida: 404.
    assert_eq!(
        ver_como(&pool, administrador(&otra, &con_permiso, true), &empresa).await,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        ver_como(&pool, administrador(&empresa, &con_permiso, false), &empresa).await,
        StatusCode::NOT_FOUND
    );
    // Con la empresa suspendida solo la ve admin-plataforma.
    assert_eq!(
        pedir(
            &app,
            Method::POST,
            &format!("/v1/empresas/{empresa}/suspender"),
            None
        )
        .await
        .0,
        StatusCode::OK
    );
    assert_eq!(
        ver_como(&pool, administrador(&empresa, &con_permiso, true), &empresa).await,
        StatusCode::NOT_FOUND
    );
    assert_eq!(leer_pagina(&app, ADMIN, &empresa, "").await.0, StatusCode::OK);
}

/// Un `POST /v1/empresas` con ese `x-request-id` (o ninguno); devuelve el estado y el id de la empresa creada.
async fn crear_con_id(app: &Router, x_request_id: Option<&str>) -> (StatusCode, String) {
    let mut req = Request::post("/v1/empresas")
        .header("authorization", format!("Bearer {ADMIN}"))
        .header("content-type", "application/json");
    if let Some(id) = x_request_id {
        req = req.header("x-request-id", id);
    }
    let cuerpo = json!({"nombre": "Renaser", "slug": comun::slug()}).to_string();
    let r = app
        .clone()
        .oneshot(req.body(Body::from(cuerpo)).unwrap())
        .await
        .unwrap();
    let estado = r.status();
    let bytes = axum::body::to_bytes(r.into_body(), 1 << 20).await.unwrap();
    let json: Value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    (estado, json["id"].as_str().unwrap_or_default().to_owned())
}

// Aceptación: 013-R9
#[tokio::test]
async fn el_id_del_pedido_que_manda_el_cliente_no_puede_romper_un_cambio() {
    let Some((app, pool)) = app_con(comun::keycloak().await).await else {
        return;
    };
    // Un id normal queda en la fila; uno enorme o con espacios se descarta, y el cambio se hace igual.
    let (s, normal) = crear_con_id(&app, Some("pedido-de-prueba-123")).await;
    assert_eq!(s, StatusCode::CREATED);
    let (s, enorme) = crear_con_id(&app, Some(&"x".repeat(5000))).await;
    assert_eq!(
        s,
        StatusCode::CREATED,
        "un x-request-id enorme no debe hacer fallar el pedido"
    );
    let (s, raro) = crear_con_id(&app, Some("con espacios y n")).await;
    assert_eq!(s, StatusCode::CREATED);
    let id_de = |filas: Vec<Fila>| filas[0].id_pedido.clone();
    assert_eq!(
        id_de(filas(&pool, "empresas", &normal).await).as_deref(),
        Some("pedido-de-prueba-123")
    );
    assert_eq!(id_de(filas(&pool, "empresas", &enorme).await), None);
    assert_eq!(id_de(filas(&pool, "empresas", &raro).await), None);
}

// Aceptación: 013-R10
#[tokio::test]
async fn cada_modulo_lee_solo_su_tabla_y_solo_la_de_la_empresa_pedida() {
    let Some((app, pool)) = app_con(comun::keycloak().await).await else {
        return;
    };
    let (empresa, ..) = empresa_con_gente(&app).await;
    empresa_con_gente(&app).await; // otra empresa: sus filas no deben aparecer
    let e = EmpresaId::desde(uuid(&empresa));
    let todas = Limite::desde(Some(100));
    let (de_empresas, de_usuarios) = (
        LecturaEmpresasPg::nuevo(pool.clone())
            .auditoria(e, None, todas)
            .await
            .unwrap(),
        LecturaUsuariosPg::nuevo(pool.clone())
            .auditoria(e, None, todas)
            .await
            .unwrap(),
    );
    assert!(
        de_empresas
            .iter()
            .all(|r| r.entidad == "empresa" && r.empresa == e)
    );
    assert!(
        de_usuarios
            .iter()
            .all(|r| r.entidad == "membresia" && r.empresa == e)
    );
    assert_eq!((de_empresas.len(), de_usuarios.len()), (1, 2));
    // El cursor sigue desde donde quedó la página: después de la más nueva quedan las demás.
    let primera = LecturaUsuariosPg::nuevo(pool.clone())
        .auditoria(e, None, Limite::desde(Some(1)))
        .await
        .unwrap();
    let resto = LecturaUsuariosPg::nuevo(pool)
        .auditoria(e, Some(CursorAuditoria::de(&primera[0])), todas)
        .await
        .unwrap();
    assert_eq!(
        (primera.len(), resto.len()),
        (2, 1),
        "limite 1 trae 2 (la de más avisa que hay otra página)"
    );
    assert_eq!(resto[0].id, de_usuarios[1].id);
}

// Aceptación: 013-R9
#[tokio::test]
async fn editar_o_cambiar_el_rol_sin_cambios_reales_no_deja_fila() {
    let Some((app, pool)) = app_con(comun::keycloak().await).await else {
        return;
    };
    let (empresa, _, _, juan) = empresa_con_gente(&app).await;
    let url = format!("/v1/empresas/{empresa}");
    let antes_e = filas(&pool, "empresas", &empresa).await.len();
    let antes_u = filas(&pool, "usuarios", &empresa).await.len();
    // Mismo nombre y misma zona horaria: la versión sube y no hay nada que anotar.
    let (s, e, _) = pedir(&app, Method::GET, &url, None).await;
    assert_eq!(s, StatusCode::OK);
    let igual = json!({"version": 1, "nombre": e["nombre"], "zona_horaria": e["zona_horaria"]});
    let (s, editada, _) = pedir(&app, Method::PATCH, &url, Some(igual)).await;
    assert_eq!((s, editada["version"].as_i64()), (StatusCode::OK, Some(2)));
    // El mismo rol que ya tiene Juan.
    let juan_id = juan_id(&app, &empresa, &juan).await;
    let (s, m, _) = pedir(&app, Method::GET, &format!("{url}/usuarios/{juan_id}"), None).await;
    assert_eq!(s, StatusCode::OK);
    let mismo_rol = json!({"version": m["version"], "rol_id": m["rol"]["id"]});
    let (s, cambiada, _) = pedir(
        &app,
        Method::PATCH,
        &format!("{url}/usuarios/{juan_id}"),
        Some(mismo_rol),
    )
    .await;
    assert_eq!((s, cambiada["version"].as_i64()), (StatusCode::OK, Some(2)));
    assert_eq!(
        filas(&pool, "empresas", &empresa).await.len(),
        antes_e,
        "editar lo mismo no anota"
    );
    assert_eq!(
        filas(&pool, "usuarios", &empresa).await.len(),
        antes_u,
        "el mismo rol no anota"
    );
    // Y un cambio de verdad sí: la fila nueva trae solo lo que cambió.
    let (s, ..) = pedir(
        &app,
        Method::PATCH,
        &url,
        Some(json!({"version": 2, "nombre": "Otro nombre"})),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let hechas = filas(&pool, "empresas", &empresa).await;
    assert_eq!(hechas.len(), antes_e + 1);
    assert_eq!(
        hechas.last().unwrap().cambios,
        Some(json!({"antes": {"nombre": "Renaser"}, "despues": {"nombre": "Otro nombre"}}))
    );
}

/// `PUT …/roles/{rol}/permisos` como esa persona; devuelve el estado.
async fn poner_permisos(
    app: &Router,
    token: &str,
    empresa: &str,
    rol: &str,
    version: i64,
    permisos: &[&str],
) -> StatusCode {
    pedir_como(
        app,
        Some(token),
        Method::PUT,
        &format!("/v1/empresas/{empresa}/roles/{rol}/permisos"),
        Some(json!({"version": version, "permisos": permisos})),
    )
    .await
    .0
}

// Aceptación: 013-R9, 013-R10
#[tokio::test]
async fn el_administrador_real_ve_la_auditoria_y_cada_cambio_de_permisos_de_un_rol_deja_su_fila() {
    let Some((app, pool)) = app_con(comun::keycloak().await).await else {
        return;
    };
    let (empresa, rosa_id, rosa, juan) = empresa_con_gente(&app).await;
    let (como_rosa, como_juan) = (format!("persona:{rosa}"), format!("persona:{juan}"));
    let gerencia = rol(&app, &empresa, "Gerencia").await;
    let administrador = rol(&app, &empresa, "Administrador").await;
    let ver = format!("/v1/empresas/{empresa}/auditoria");

    // El Administrador real (sus permisos salen de la base) la ve; Gerencia, que no tiene `auditoria:ver`, no.
    let (s, _, _) = pedir_como(&app, Some(&como_rosa), Method::GET, &ver, None).await;
    assert_eq!(s, StatusCode::OK, "Rosa tiene auditoria:ver por su rol");
    let (s, _, _) = pedir_como(&app, Some(&como_juan), Method::GET, &ver, None).await;
    assert_eq!(s, StatusCode::FORBIDDEN, "Gerencia no tiene auditoria:ver");

    // Un cambio real de permisos: Gerencia pierde las publicaciones y gana personas:manejar.
    let nuevos = [
        "personas:ver",
        "personas:manejar",
        "roles:ver",
        "marcas:ver",
        "contactos:ver",
        "chats:ver",
    ];
    assert_eq!(
        poner_permisos(&app, &como_rosa, &empresa, &gerencia, 1, &nuevos).await,
        StatusCode::OK
    );
    // Pedir lo mismo otra vez sube la versión, pero no cambia ningún permiso: no deja fila.
    assert_eq!(
        poner_permisos(&app, &como_rosa, &empresa, &gerencia, 2, &nuevos).await,
        StatusCode::OK
    );
    // Quitarle personas:manejar: solo se quita, no se agrega nada.
    let sin_manejar = [
        "personas:ver",
        "roles:ver",
        "marcas:ver",
        "contactos:ver",
        "chats:ver",
    ];
    assert_eq!(
        poner_permisos(&app, &como_rosa, &empresa, &gerencia, 3, &sin_manejar).await,
        StatusCode::OK
    );
    // Lo que falla o se niega no deja fila: versión vieja, rol protegido y sin permiso.
    assert_eq!(
        poner_permisos(&app, &como_rosa, &empresa, &gerencia, 1, &[]).await,
        StatusCode::CONFLICT
    );
    assert_eq!(
        poner_permisos(&app, &como_rosa, &empresa, &administrador, 1, &[]).await,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    assert_eq!(
        poner_permisos(&app, &como_juan, &empresa, &gerencia, 4, &[]).await,
        StatusCode::FORBIDDEN
    );

    let hechas: Vec<_> = filas(&pool, "usuarios", &empresa)
        .await
        .into_iter()
        .filter(|f| f.accion == "cambiar_permisos")
        .collect();
    assert_eq!(hechas.len(), 2, "solo los dos cambios reales: {hechas:?}");
    for f in &hechas {
        assert_eq!(
            (
                f.entidad.as_str(),
                f.entidad_id,
                f.actor_tipo.as_str(),
                f.usuario_id
            ),
            ("rol", Some(uuid(&gerencia)), "equipo", Some(uuid(&rosa_id)))
        );
        assert_eq!(f.resultado, "hecho");
        assert!(f.id_pedido.is_some(), "lleva el id del pedido");
    }
    assert_eq!(
        hechas[0].cambios,
        Some(json!({
            "antes": {"permisos_quitados": [
                "anuncios:ver",
                "campanas:ver",
                "documentos:ver",
                "eventos:manejar",
                "eventos:ver",
                "productos:manejar",
                "publicaciones:pedir",
                "publicaciones:programar",
                "publicaciones:ver",
                "reembolsos:aprobar",
                "seguimiento:manejar",
                "seguimiento:ver",
                "seguimiento:ver_todo",
                "studios:aprobar",
                "studios:ver"
            ]},
            "despues": {"permisos_agregados": ["personas:manejar"]}
        }))
    );
    assert_eq!(
        hechas[1].cambios,
        Some(json!({"antes": {"permisos_quitados": ["personas:manejar"]}, "despues": {}}))
    );

    // Y Rosa los ve por la ruta, junto a lo demás de su empresa, del más nuevo al más viejo.
    let (s, pagina) = leer_pagina(&app, &como_rosa, &empresa, "").await;
    assert_eq!(s, StatusCode::OK);
    let acciones: Vec<_> = pagina["datos"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|f| f["accion"] == "cambiar_permisos")
        .map(|f| (f["entidad"].as_str().unwrap(), f["entidad_id"].as_str().unwrap()))
        .collect();
    assert_eq!(acciones, [("rol", gerencia.as_str()), ("rol", gerencia.as_str())]);
}

// Lee el rol antes y después de provocar el fallo de auditoría en reemplazar_permisos.
// Aceptación: 013-R9
#[tokio::test]
async fn si_la_fila_de_auditoria_falla_el_cambio_de_permisos_de_un_rol_no_se_guarda() {
    use usuarios_application::ports::outbound::GuardarPermisosRol;
    let Some((app, pool)) = app_con(comun::keycloak().await).await else {
        return;
    };
    let (empresa, _, rosa, _) = empresa_con_gente(&app).await;
    let gerencia = rol(&app, &empresa, "Gerencia").await;
    let como_rosa = format!("persona:{rosa}");
    let ruta = format!("/v1/empresas/{empresa}/roles/{gerencia}/permisos");
    let leer_rol = || pedir_como(&app, Some(&como_rosa), Method::GET, &ruta, None);
    let (s, antes, _) = leer_rol().await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(antes["version"], 1);
    assert!(
        antes["permisos"].as_array().unwrap().len() > 1,
        "el pedido quitaría permisos"
    );

    let escritura = EscrituraUsuariosPg::nuevo(pool.clone());
    let r = plataforma::auditoria::con_id_de_pedido(
        id_que_rompe_la_auditoria(),
        escritura.reemplazar_permisos(
            &Autor::sistema(),
            EmpresaId::desde(uuid(&empresa)),
            kernel::RolId::desde(uuid(&gerencia)),
            &[Permiso::PersonasVer],
            Version(1),
        ),
    )
    .await;
    assert!(r.is_err(), "si la fila falla, el cambio falla");
    let (s, despues, _) = leer_rol().await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(despues, antes, "el rol conserva la versión y todos sus permisos");
    assert!(
        filas(&pool, "usuarios", &empresa)
            .await
            .iter()
            .all(|f| f.accion != "cambiar_permisos")
    );
}
