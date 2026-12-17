//! Quién da o quita el rol de Administrador (issue #45, 013-R13) con la aplicación completa y PostgreSQL de prueba: agregar una
//! persona y cambiarle el rol, en los dos sentidos. Invitar, la tercera acción, está en `invitaciones.rs`. Las pruebas de
//! seguridad se escriben para que fallen si se rompe la regla. Sin base de prueba se saltan, salvo con `EXIGIR_BD=1`.
#![allow(clippy::unwrap_used)]

mod comun;

use axum::Router;
use axum::http::{Method, StatusCode};
use comun::{agregar, app_con, correo, crear_empresa, pedir, pedir_como, rol};
use kernel::{Actor, Autor, EmpresaId, RolId, UsuarioId, Version};
use plataforma::bd::transaccion_de;
use serde_json::{Value, json};
use sqlx::PgPool;
use usuarios_application::ports::outbound::{ErrorGuardar, GuardarMiembro};
use usuarios_domain::{EstadoMembresia, Facultad};
use usuarios_outbound::EscrituraUsuariosPg;
use uuid::Uuid;

/// Una empresa con Rosa (Administrador), Luis (Gerencia, a quien Rosa le da `personas:manejar`) y Marta (Marketing).
struct Escenario {
    empresa: String,
    rosa: String,
    luis: String,
    /// La sesión de Marta y su id de persona.
    marta: (String, String),
    /// Los ids de los roles que se usan.
    administrador: String,
    marketing: String,
}

impl Escenario {
    fn usuarios(&self) -> String {
        format!("/v1/empresas/{}/usuarios", self.empresa)
    }
    fn persona(&self, id: &str) -> String {
        format!("{}/{id}", self.usuarios())
    }
}

/// Arma el escenario: Rosa le da a Gerencia `personas:manejar` con el `PUT …/permisos` que conserva los que ya tenía.
async fn escenario(app: &Router) -> Escenario {
    let empresa = crear_empresa(app).await["id"].as_str().unwrap().to_owned();
    let (rosa, luis, marta) = (correo("rosa"), correo("luis"), correo("marta"));
    agregar(app, &empresa, &rosa, "Administrador").await;
    agregar(app, &empresa, &luis, "Gerencia").await;
    let marta_id = agregar(app, &empresa, &marta, "Marketing").await;
    let gerencia = rol(app, &empresa, "Gerencia").await;
    let ruta = format!("/v1/empresas/{empresa}/roles/{gerencia}/permisos");
    let (_, actual, _) = pedir(app, Method::GET, &ruta, None).await;
    let mut permisos: Vec<Value> = actual["permisos"].as_array().unwrap().clone();
    permisos.push(json!("personas:manejar"));
    let (s, r, _) = pedir_como(
        app,
        Some(&format!("persona:{rosa}")),
        Method::PUT,
        &ruta,
        Some(json!({"version": actual["version"], "permisos": permisos})),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{r}");
    Escenario {
        administrador: rol(app, &empresa, "Administrador").await,
        marketing: rol(app, &empresa, "Marketing").await,
        empresa,
        rosa: format!("persona:{rosa}"),
        luis: format!("persona:{luis}"),
        marta: (format!("persona:{marta}"), marta_id),
    }
}

/// El rol de la persona y su versión, leídos con `GET …/usuarios/{id}`.
async fn rol_y_version(app: &Router, e: &Escenario, id: &str) -> (String, i64) {
    let (s, v, _) = pedir(app, Method::GET, &e.persona(id), None).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    (
        v["rol"]["nombre"].as_str().unwrap().to_owned(),
        v["version"].as_i64().unwrap(),
    )
}

/// Cuántas filas de auditoría de usuarios tiene la empresa con esa acción.
async fn auditorias(pool: &PgPool, empresa: &str, accion: &str) -> i64 {
    let e = EmpresaId::desde(Uuid::parse_str(empresa).unwrap());
    let mut tx = transaccion_de(pool, e).await.unwrap();
    sqlx::query_scalar("SELECT count(*) FROM usuarios.auditoria WHERE empresa_id = $1 AND accion = $2")
        .bind(e.valor())
        .bind(accion)
        .fetch_one(&mut *tx)
        .await
        .unwrap()
}

/// Cuántas personas lista la empresa.
async fn cuantas_personas(app: &Router, e: &Escenario) -> usize {
    let (_, v, _) = pedir(app, Method::GET, &format!("{}?limite=100", e.usuarios()), None).await;
    v["datos"].as_array().unwrap().len()
}

fn alta(correo: &str, rol_id: &str) -> Option<Value> {
    Some(json!({"correo": correo, "nombre": "Persona Nueva", "rol_id": rol_id}))
}

fn cambio(version: i64, rol_id: &str) -> Option<Value> {
    Some(json!({"version": version, "rol_id": rol_id}))
}

// Aceptación: 013-R13
// Seguridad: quien solo tiene personas:manejar no puede agregar a nadie como Administrador (issue #45).
#[tokio::test]
async fn quien_solo_maneja_personas_no_agrega_administradores_pero_si_los_demas_roles() {
    let Some((app, pool)) = app_con(comun::keycloak().await).await else {
        return;
    };
    let e = escenario(&app).await;
    let antes = (
        cuantas_personas(&app, &e).await,
        auditorias(&pool, &e.empresa, "agregar").await,
    );
    // El camino que falla: 403 `solo_administrador`, y no queda ni la persona ni su fila de auditoría.
    let nueva = correo("nueva");
    let (s, v, _) = pedir_como(
        &app,
        Some(&e.luis),
        Method::POST,
        &e.usuarios(),
        alta(&nueva, &e.administrador),
    )
    .await;
    assert_eq!(
        (s, v["error"]["codigo"].as_str()),
        (StatusCode::FORBIDDEN, Some("solo_administrador")),
        "{v}"
    );
    assert_eq!(
        (
            cuantas_personas(&app, &e).await,
            auditorias(&pool, &e.empresa, "agregar").await
        ),
        antes
    );
    // Los demás roles sí los maneja.
    let (s, v, _) = pedir_como(
        &app,
        Some(&e.luis),
        Method::POST,
        &e.usuarios(),
        alta(&nueva, &e.marketing),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    // El Administrador de la empresa y admin-plataforma sí pueden dar el Administrador.
    for (token, quien) in [(e.rosa.as_str(), "rosa-da"), (comun::ADMIN, "plataforma-da")] {
        let (s, v, _) = pedir_como(
            &app,
            Some(token),
            Method::POST,
            &e.usuarios(),
            alta(&correo(quien), &e.administrador),
        )
        .await;
        assert_eq!(s, StatusCode::CREATED, "{v}");
        assert_eq!(v["rol"]["nombre"], "Administrador");
    }
}

// Aceptación: 013-R13
// Seguridad: quien solo tiene personas:manejar no se asciende ni ascende a otro a Administrador, ni degrada a uno (issue #45).
#[tokio::test]
async fn quien_solo_maneja_personas_no_da_ni_quita_el_rol_de_administrador_al_cambiar_de_rol() {
    let Some((app, pool)) = app_con(comun::keycloak().await).await else {
        return;
    };
    let e = escenario(&app).await;
    let marta_id = e.marta.1.as_str();
    let luis_id = {
        let (_, lista, _) = pedir(&app, Method::GET, &format!("{}?limite=100", e.usuarios()), None).await;
        let luis = e.luis.trim_start_matches("persona:");
        lista["datos"]
            .as_array()
            .unwrap()
            .iter()
            .find(|p| p["correo"] == luis)
            .unwrap()["usuario_id"]
            .as_str()
            .unwrap()
            .to_owned()
    };
    let cambios_antes = auditorias(&pool, &e.empresa, "cambiar_rol").await;

    // Ascender a otra persona y ascenderse a sí mismo: 403, y nada cambia (ni rol, ni versión).
    for (objetivo, token) in [(marta_id, e.luis.as_str()), (luis_id.as_str(), e.luis.as_str())] {
        let (rol_antes, version) = rol_y_version(&app, &e, objetivo).await;
        let (s, v, _) = pedir_como(
            &app,
            Some(token),
            Method::PATCH,
            &e.persona(objetivo),
            cambio(version, &e.administrador),
        )
        .await;
        assert_eq!(
            (s, v["error"]["codigo"].as_str()),
            (StatusCode::FORBIDDEN, Some("solo_administrador")),
            "{v}"
        );
        assert_eq!(rol_y_version(&app, &e, objetivo).await, (rol_antes, version));
    }
    // El Administrador de la empresa asciende a Marta, y ahora Luis no puede degradarla (quitar el rol).
    let (_, version) = rol_y_version(&app, &e, marta_id).await;
    let (s, v, _) = pedir_como(
        &app,
        Some(&e.rosa),
        Method::PATCH,
        &e.persona(marta_id),
        cambio(version, &e.administrador),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    let (_, version) = rol_y_version(&app, &e, marta_id).await;
    let (s, v, _) = pedir_como(
        &app,
        Some(&e.luis),
        Method::PATCH,
        &e.persona(marta_id),
        cambio(version, &e.marketing),
    )
    .await;
    assert_eq!(
        (s, v["error"]["codigo"].as_str()),
        (StatusCode::FORBIDDEN, Some("solo_administrador")),
        "{v}"
    );
    assert_eq!(
        rol_y_version(&app, &e, marta_id).await,
        ("Administrador".into(), version)
    );
    // Los demás roles sí los cambia (Luis a sí mismo, de Gerencia a Marketing).
    let (_, version_luis) = rol_y_version(&app, &e, &luis_id).await;
    let (s, v, _) = pedir_como(
        &app,
        Some(&e.luis),
        Method::PATCH,
        &e.persona(&luis_id),
        cambio(version_luis, &e.marketing),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "los demás roles sí: {v}");
    // Rosa y admin-plataforma sí degradan.
    let (s, v, _) = pedir_como(
        &app,
        Some(&e.rosa),
        Method::PATCH,
        &e.persona(marta_id),
        cambio(version, &e.marketing),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    let (_, version) = rol_y_version(&app, &e, marta_id).await;
    let (s, v, _) = pedir_como(
        &app,
        Some(comun::ADMIN),
        Method::PATCH,
        &e.persona(marta_id),
        cambio(version, &e.administrador),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    // Solo quedaron las filas de los cambios buenos: la de Luis y las tres del Administrador y plataforma.
    assert_eq!(
        auditorias(&pool, &e.empresa, "cambiar_rol").await,
        cambios_antes + 4
    );
}

// Aceptación: 013-R13
// Seguridad: el almacén aplica la regla con el rol vigente de su propia transacción, aunque el caso de uso no la aplicara.
#[tokio::test]
async fn el_almacen_niega_el_administrador_a_quien_no_administra_y_no_deja_rastro() {
    let Some((app, pool)) = app_con(comun::keycloak().await).await else {
        return;
    };
    let e = escenario(&app).await;
    let escritura = EscrituraUsuariosPg::nuevo(pool.clone());
    let eid = EmpresaId::desde(Uuid::parse_str(&e.empresa).unwrap());
    let autor = Autor::equipo(&Actor {
        usuario: None,
        admin_plataforma: false,
        membresias: vec![],
    });
    let rol_de = |t: &str| RolId::desde(Uuid::parse_str(t).unwrap());
    let marta = UsuarioId::desde(Uuid::parse_str(&e.marta.1).unwrap());
    let (_, version) = rol_y_version(&app, &e, &e.marta.1).await;
    let antes = auditorias(&pool, &e.empresa, "cambiar_rol").await;
    // Sin facultad: ascender a Marta se niega y se deshace (ni rol, ni versión, ni auditoría).
    let r = escritura
        .cambiar_rol(
            &autor,
            eid,
            marta,
            rol_de(&e.administrador),
            Version(i32::try_from(version).unwrap()),
            Facultad::SinAdministrador,
        )
        .await;
    assert_eq!(r.unwrap_err(), ErrorGuardar::SoloAdministrador);
    assert_eq!(
        rol_y_version(&app, &e, &e.marta.1).await,
        ("Marketing".into(), version)
    );
    assert_eq!(auditorias(&pool, &e.empresa, "cambiar_rol").await, antes);
    // Con facultad, el mismo cambio entra; y ahora, quitárselo sin facultad también se niega, con el rol que la base tiene ya.
    escritura
        .cambiar_rol(
            &autor,
            eid,
            marta,
            rol_de(&e.administrador),
            Version(i32::try_from(version).unwrap()),
            Facultad::ConAdministrador,
        )
        .await
        .unwrap();
    let (_, version) = rol_y_version(&app, &e, &e.marta.1).await;
    let r = escritura
        .cambiar_rol(
            &autor,
            eid,
            marta,
            rol_de(&e.marketing),
            Version(i32::try_from(version).unwrap()),
            Facultad::SinAdministrador,
        )
        .await;
    assert_eq!(r.unwrap_err(), ErrorGuardar::SoloAdministrador);
    assert_eq!(
        rol_y_version(&app, &e, &e.marta.1).await,
        ("Administrador".into(), version)
    );
    // Suspender y reactivar: lo mismo, con el rol vigente de la fila que escribe el estado.
    for estado in [EstadoMembresia::Suspendida, EstadoMembresia::Activa] {
        let r = escritura
            .cambiar_estado(&autor, eid, marta, estado, Facultad::SinAdministrador)
            .await;
        assert_eq!(r.unwrap_err(), ErrorGuardar::SoloAdministrador);
    }
    assert_eq!(
        rol_y_version(&app, &e, &e.marta.1).await,
        ("Administrador".into(), version)
    );
    // Agregar: lo mismo.
    let nuevo = usuarios_domain::NuevoMiembro::validar(&correo("fantasma"), "Fantasma").unwrap();
    let r = escritura
        .agregar(
            &autor,
            eid,
            &nuevo,
            rol_de(&e.administrador),
            Facultad::SinAdministrador,
        )
        .await;
    assert_eq!(r.unwrap_err(), ErrorGuardar::SoloAdministrador);
    assert_eq!(
        cuantas_personas(&app, &e).await,
        3,
        "la persona fantasma no quedó"
    );
}

/// El id de la persona con esa sesión (`persona:<correo>`), buscada en la lista de la empresa.
async fn id_de(app: &Router, e: &Escenario, sesion: &str) -> String {
    let (_, lista, _) = pedir(app, Method::GET, &format!("{}?limite=100", e.usuarios()), None).await;
    let correo = sesion.trim_start_matches("persona:");
    lista["datos"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["correo"] == correo)
        .unwrap()["usuario_id"]
        .as_str()
        .unwrap()
        .to_owned()
}

// Aceptación: 013-R13
// Seguridad: quien solo tiene personas:manejar no suspende ni reactiva a un Administrador (decisión del dueño, 2026-12-17).
#[tokio::test]
async fn quien_solo_maneja_personas_no_suspende_ni_reactiva_administradores_pero_si_a_los_demas() {
    let Some((app, pool)) = app_con(comun::keycloak().await).await else {
        return;
    };
    let e = escenario(&app).await;
    let rosa_id = id_de(&app, &e, &e.rosa).await;
    let marta_id = e.marta.1.clone();
    let accion = |id: &str, verbo: &str| format!("{}/{verbo}", e.persona(id));
    let estado_de = |id: String| {
        let (app, ruta) = (app.clone(), e.persona(&id));
        async move {
            pedir(&app, Method::GET, &ruta, None).await.1["estado"]
                .as_str()
                .unwrap()
                .to_owned()
        }
    };
    let antes = (
        auditorias(&pool, &e.empresa, "suspender").await,
        auditorias(&pool, &e.empresa, "activar").await,
    );
    // El camino que falla: Luis no suspende a Rosa (Administrador): 403 `solo_administrador`, sigue activa y no se anota nada.
    let (s, v, _) = pedir_como(
        &app,
        Some(&e.luis),
        Method::POST,
        &accion(&rosa_id, "suspender"),
        None,
    )
    .await;
    assert_eq!(
        (s, v["error"]["codigo"].as_str()),
        (StatusCode::FORBIDDEN, Some("solo_administrador")),
        "{v}"
    );
    assert_eq!(estado_de(rosa_id.clone()).await, "activa");
    // A Marta (Marketing) sí la suspende y la reactiva.
    for verbo in ["suspender", "activar"] {
        let (s, v, _) = pedir_como(&app, Some(&e.luis), Method::POST, &accion(&marta_id, verbo), None).await;
        assert_eq!(s, StatusCode::OK, "{v}");
    }
    // Admin-plataforma suspende a Rosa; Luis tampoco la reactiva (de Administrador suspendido a activo): 403 y sigue suspendida.
    let (s, _, _) = pedir_como(
        &app,
        Some(comun::ADMIN),
        Method::POST,
        &accion(&rosa_id, "suspender"),
        None,
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let (s, v, _) = pedir_como(
        &app,
        Some(&e.luis),
        Method::POST,
        &accion(&rosa_id, "activar"),
        None,
    )
    .await;
    assert_eq!(
        (s, v["error"]["codigo"].as_str()),
        (StatusCode::FORBIDDEN, Some("solo_administrador")),
        "{v}"
    );
    assert_eq!(estado_de(rosa_id.clone()).await, "suspendida");
    let (s, _, _) = pedir_como(
        &app,
        Some(comun::ADMIN),
        Method::POST,
        &accion(&rosa_id, "activar"),
        None,
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    // Solo quedaron las filas buenas: suspender y activar a Marta y a Rosa, hechas por quien podía.
    assert_eq!(
        (
            auditorias(&pool, &e.empresa, "suspender").await,
            auditorias(&pool, &e.empresa, "activar").await
        ),
        (antes.0 + 2, antes.1 + 2)
    );
}
