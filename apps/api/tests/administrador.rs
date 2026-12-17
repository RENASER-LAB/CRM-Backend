//! Quién maneja al Administrador (issue #45, 013-R13, R15 y R16) con la aplicación completa y PostgreSQL de prueba: agregar una
//! persona, cambiarle el rol (en los dos sentidos), suspenderla y reactivarla; que nadie actúe sobre sí mismo, que la empresa no
//! se quede sin un Administrador activo (también con dos suspensiones a la vez) y que al dejar de serlo se anulen sus
//! invitaciones de Administrador. Invitar y reenviar están en `invitaciones.rs`. Las pruebas de seguridad se escriben para que
//! fallen si se rompe la regla. Sin base de prueba se saltan, salvo con `EXIGIR_BD=1`.
#![allow(clippy::unwrap_used)]

mod comun;

use axum::Router;
use axum::http::{Method, StatusCode};
use comun::{agregar, app_con, correo, crear_empresa, pedir, pedir_como, rol};
use kernel::{Actor, Autor, EmpresaId, RolId, UsuarioId, Version};
use plataforma::bd::transaccion_de;
use serde_json::{Value, json};
use sqlx::PgPool;
use time::OffsetDateTime;
use usuarios_application::ports::outbound::{
    AltaInvitacion, ErrorGuardar, GuardarInvitacion, GuardarMiembro,
};
use usuarios_domain::{EstadoMembresia, Facultad, NuevaInvitacion};
use usuarios_outbound::{EscrituraInvitacionesPg, EscrituraUsuariosPg};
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

    // Ascender a otra persona y ascenderse a sí mismo: 403 (a sí mismo, ya por 013-R15), y nada cambia (ni rol, ni versión).
    for (objetivo, codigo) in [
        (marta_id, "solo_administrador"),
        (luis_id.as_str(), "no_sobre_si_mismo"),
    ] {
        let (rol_antes, version) = rol_y_version(&app, &e, objetivo).await;
        let (s, v, _) = pedir_como(
            &app,
            Some(&e.luis),
            Method::PATCH,
            &e.persona(objetivo),
            cambio(version, &e.administrador),
        )
        .await;
        assert_eq!(
            (s, v["error"]["codigo"].as_str()),
            (StatusCode::FORBIDDEN, Some(codigo)),
            "{v}"
        );
        assert_eq!(rol_y_version(&app, &e, objetivo).await, (rol_antes, version));
    }
    // Los demás roles sí los cambia: Marta, de Marketing a Gerencia.
    let gerencia = rol(&app, &e.empresa, "Gerencia").await;
    let (_, version) = rol_y_version(&app, &e, marta_id).await;
    let (s, v, _) = pedir_como(
        &app,
        Some(&e.luis),
        Method::PATCH,
        &e.persona(marta_id),
        cambio(version, &gerencia),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "los demás roles sí: {v}");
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
    // Solo quedaron las filas de los cambios buenos: la de Luis (Marta a Gerencia) y las tres del Administrador y plataforma.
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
    // Con otro Administrador activo (013-R15: la empresa no se queda sin ninguno), admin-plataforma suspende a Rosa; Luis tampoco la reactiva (de Administrador suspendido a activo): 403 y sigue suspendida.
    agregar(&app, &e.empresa, &correo("otra-jefa"), "Administrador").await;
    let (s, v, _) = pedir_como(
        &app,
        Some(comun::ADMIN),
        Method::POST,
        &accion(&rosa_id, "suspender"),
        None,
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{v}");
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

/// El estado de la membresía de esa persona, leído con `GET …/usuarios/{id}`.
async fn estado_de(app: &Router, e: &Escenario, id: &str) -> String {
    let (s, v, _) = pedir(app, Method::GET, &e.persona(id), None).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    v["estado"].as_str().unwrap().to_owned()
}

/// Rosa, que puede, asciende a Marta a Administrador: así la empresa tiene dos.
async fn marta_tambien_administra(app: &Router, e: &Escenario) {
    let (_, version) = rol_y_version(app, e, &e.marta.1).await;
    let (s, v, _) = pedir_como(
        app,
        Some(&e.rosa),
        Method::PATCH,
        &e.persona(&e.marta.1),
        cambio(version, &e.administrador),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{v}");
}

/// Un pedido de cambio de rol o de estado sobre esa persona, con esa sesión: (estado HTTP, código de error).
async fn intentar(
    app: &Router,
    e: &Escenario,
    sesion: &str,
    id: &str,
    que: &str,
) -> (StatusCode, Option<String>) {
    let (metodo, ruta, cuerpo) = if que == "suspender" {
        (Method::POST, format!("{}/suspender", e.persona(id)), None)
    } else {
        let (_, version) = rol_y_version(app, e, id).await;
        (Method::PATCH, e.persona(id), cambio(version, que))
    };
    let (s, v, _) = pedir_como(app, Some(sesion), metodo, &ruta, cuerpo).await;
    (s, v["error"]["codigo"].as_str().map(str::to_owned))
}

// Aceptación: 013-R15
// Seguridad: nadie se cambia el rol ni se suspende a sí mismo, ni el Administrador ni quien solo maneja personas.
#[tokio::test]
async fn nadie_se_cambia_el_rol_ni_se_suspende_a_si_mismo() {
    let Some((app, pool)) = app_con(comun::keycloak().await).await else {
        return;
    };
    let e = escenario(&app).await;
    let (rosa_id, luis_id) = (id_de(&app, &e, &e.rosa).await, id_de(&app, &e, &e.luis).await);
    let antes = (
        auditorias(&pool, &e.empresa, "cambiar_rol").await,
        auditorias(&pool, &e.empresa, "suspender").await,
    );
    // Los caminos que fallan: 403 `no_sobre_si_mismo`, y nada cambia (ni rol, ni versión, ni estado).
    for (sesion, id) in [(&e.rosa, &rosa_id), (&e.luis, &luis_id)] {
        let antes_de_intentar = rol_y_version(&app, &e, id).await;
        for que in [e.marketing.as_str(), "suspender"] {
            assert_eq!(
                intentar(&app, &e, sesion, id, que).await,
                (StatusCode::FORBIDDEN, Some("no_sobre_si_mismo".into())),
                "{sesion} sobre sí mismo: {que}"
            );
        }
        assert_eq!(rol_y_version(&app, &e, id).await, antes_de_intentar);
        assert_eq!(estado_de(&app, &e, id).await, "activa");
    }
    assert_eq!(
        (
            auditorias(&pool, &e.empresa, "cambiar_rol").await,
            auditorias(&pool, &e.empresa, "suspender").await
        ),
        antes,
        "no quedó ninguna fila"
    );
    // Sobre otra persona, sí: Rosa le cambia el rol a Luis y lo suspende.
    for que in [e.marketing.as_str(), "suspender"] {
        assert_eq!(
            intentar(&app, &e, &e.rosa, &luis_id, que).await,
            (StatusCode::OK, None)
        );
    }
}

// Aceptación: 013-R15
// Seguridad: la empresa no se queda sin un Administrador activo: degradar o suspender al último da 409 y no cambia nada.
#[tokio::test]
async fn la_empresa_no_se_queda_sin_un_administrador_activo() {
    let Some((app, pool)) = app_con(comun::keycloak().await).await else {
        return;
    };
    let e = escenario(&app).await;
    let rosa_id = id_de(&app, &e, &e.rosa).await;
    let antes = (
        auditorias(&pool, &e.empresa, "cambiar_rol").await,
        auditorias(&pool, &e.empresa, "suspender").await,
    );
    // Rosa es la única: ni admin-plataforma la degrada ni la suspende.
    let rol_antes = rol_y_version(&app, &e, &rosa_id).await;
    for que in [e.marketing.as_str(), "suspender"] {
        assert_eq!(
            intentar(&app, &e, comun::ADMIN, &rosa_id, que).await,
            (StatusCode::CONFLICT, Some("ultimo_administrador".into())),
            "{que}"
        );
    }
    assert_eq!(rol_y_version(&app, &e, &rosa_id).await, rol_antes);
    assert_eq!(estado_de(&app, &e, &rosa_id).await, "activa");
    assert_eq!(
        (
            auditorias(&pool, &e.empresa, "cambiar_rol").await,
            auditorias(&pool, &e.empresa, "suspender").await
        ),
        antes,
        "no quedó ninguna fila"
    );
    // Con Marta también de Administrador, a Rosa sí se la suspende; y entonces Marta es la última.
    marta_tambien_administra(&app, &e).await;
    assert_eq!(
        intentar(&app, &e, comun::ADMIN, &rosa_id, "suspender").await,
        (StatusCode::OK, None)
    );
    assert_eq!(
        intentar(&app, &e, comun::ADMIN, &e.marta.1, &e.marketing).await,
        (StatusCode::CONFLICT, Some("ultimo_administrador".into()))
    );
    assert_eq!(rol_y_version(&app, &e, &e.marta.1).await.0, "Administrador");
}

/// Cuántos Administradores activos tiene la empresa, contados en la base.
async fn administradores_activos(pool: &PgPool, empresa: EmpresaId) -> i64 {
    let mut tx = transaccion_de(pool, empresa).await.unwrap();
    sqlx::query_scalar(
        "SELECT count(*) FROM usuarios.membresias m JOIN usuarios.roles r ON r.empresa_id = m.empresa_id AND r.id = m.rol_id
         WHERE m.empresa_id = $1 AND m.estado = 'activa' AND r.es_sistema AND r.nombre = 'Administrador'",
    )
    .bind(empresa.valor())
    .fetch_one(&mut *tx)
    .await
    .unwrap()
}

// Aceptación: 013-R15
// Seguridad: dos Administradores que se suspenden entre ellos a la vez no dejan la empresa sin ninguno: sin el candado por
// empresa, cada uno contaría al otro todavía activo y los dos pasarían.
#[tokio::test]
async fn dos_suspensiones_a_la_vez_no_dejan_la_empresa_sin_administrador() {
    let Some((app, pool)) = app_con(comun::keycloak().await).await else {
        return;
    };
    let e = escenario(&app).await;
    marta_tambien_administra(&app, &e).await;
    let escritura = EscrituraUsuariosPg::nuevo(pool.clone());
    let eid = EmpresaId::desde(Uuid::parse_str(&e.empresa).unwrap());
    let autor = Autor::equipo(&Actor {
        usuario: None,
        admin_plataforma: true,
        membresias: vec![],
    });
    let id = |t: &str| UsuarioId::desde(Uuid::parse_str(t).unwrap());
    let (rosa, marta) = (id(&id_de(&app, &e, &e.rosa).await), id(&e.marta.1));
    let suspender = |u: UsuarioId| {
        escritura.cambiar_estado(
            &autor,
            eid,
            u,
            EstadoMembresia::Suspendida,
            Facultad::ConAdministrador,
        )
    };
    // Varias vueltas para que la carrera de verdad ocurra: en cada una, una sola suspensión pasa y la otra es la última.
    for vuelta in 0..10 {
        let (a, b) = tokio::join!(suspender(rosa), suspender(marta));
        let errores: Vec<_> = [&a, &b]
            .iter()
            .filter_map(|r| r.as_ref().err().cloned())
            .collect();
        assert_eq!(
            errores,
            vec![ErrorGuardar::UltimoAdministrador],
            "vuelta {vuelta}: {a:?} {b:?}"
        );
        assert_eq!(administradores_activos(&pool, eid).await, 1, "vuelta {vuelta}");
        let suspendida = if a.is_ok() { rosa } else { marta };
        escritura
            .cambiar_estado(
                &autor,
                eid,
                suspendida,
                EstadoMembresia::Activa,
                Facultad::ConAdministrador,
            )
            .await
            .unwrap();
    }
}

/// Guarda una invitación pendiente de `invito` con ese rol, directo con el adaptador (Google: sin Keycloak ni correo).
async fn invitacion_de(pool: &PgPool, empresa: EmpresaId, invito: UsuarioId, rol_id: &str) -> String {
    let nueva = NuevaInvitacion::validar(&correo("invitada"), "Persona Invitada", "google").unwrap();
    let token = format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple());
    let alta = AltaInvitacion {
        nueva: &nueva,
        rol: RolId::desde(Uuid::parse_str(rol_id).unwrap()),
        invitado_por: Some(invito),
        token: &token,
        expira_en: OffsetDateTime::now_utc() + time::Duration::days(7),
        ahora: OffsetDateTime::now_utc(),
        facultad: Facultad::ConAdministrador,
    };
    let autor = Autor::equipo(&Actor {
        usuario: Some(invito),
        admin_plataforma: false,
        membresias: vec![],
    });
    let g = EscrituraInvitacionesPg::nuevo(pool.clone())
        .crear(&autor, empresa, &alta)
        .await
        .unwrap();
    g.invitacion.id.to_string()
}

/// El estado de esas invitaciones, en el mismo orden.
async fn estados_de(pool: &PgPool, empresa: EmpresaId, ids: &[&str]) -> Vec<String> {
    let mut tx = transaccion_de(pool, empresa).await.unwrap();
    let mut estados = Vec::new();
    for id in ids {
        let estado: String =
            sqlx::query_scalar("SELECT estado FROM usuarios.invitaciones WHERE empresa_id = $1 AND id = $2")
                .bind(empresa.valor())
                .bind(Uuid::parse_str(id).unwrap())
                .fetch_one(&mut *tx)
                .await
                .unwrap();
        estados.push(estado);
    }
    estados
}

// Aceptación: 013-R16
// Seguridad: al degradar o suspender a un Administrador se anulan, con su auditoría, sus invitaciones pendientes con rol de
// Administrador (no podrá seguir nombrando Administradores por ellas); las demás siguen, y las de otro Administrador también.
#[tokio::test]
async fn al_dejar_de_ser_administrador_se_anulan_sus_invitaciones_de_administrador() {
    let Some((app, pool)) = app_con(comun::keycloak().await).await else {
        return;
    };
    let e = escenario(&app).await;
    marta_tambien_administra(&app, &e).await;
    let eid = EmpresaId::desde(Uuid::parse_str(&e.empresa).unwrap());
    let id = |t: &str| UsuarioId::desde(Uuid::parse_str(t).unwrap());
    let (rosa, marta) = (id(&id_de(&app, &e, &e.rosa).await), id(&e.marta.1));
    let de_marta = invitacion_de(&pool, eid, marta, &e.administrador).await;
    let de_marta_marketing = invitacion_de(&pool, eid, marta, &e.marketing).await;
    let de_rosa = invitacion_de(&pool, eid, rosa, &e.administrador).await;
    let anuladas = auditorias(&pool, &e.empresa, "anular").await;
    // Rosa degrada a Marta: solo la invitación de Administrador de Marta queda anulada, con su fila de auditoría.
    assert_eq!(
        intentar(&app, &e, &e.rosa, &e.marta.1, &e.marketing).await,
        (StatusCode::OK, None)
    );
    assert_eq!(
        estados_de(&pool, eid, &[&de_marta, &de_marta_marketing, &de_rosa]).await,
        ["anulada", "pendiente", "pendiente"]
    );
    assert_eq!(auditorias(&pool, &e.empresa, "anular").await, anuladas + 1);
    // Lo mismo al suspenderla: vuelve a ser Administrador, deja otra pendiente y Rosa la suspende.
    marta_tambien_administra(&app, &e).await;
    let otra_de_marta = invitacion_de(&pool, eid, marta, &e.administrador).await;
    assert_eq!(
        intentar(&app, &e, &e.rosa, &e.marta.1, "suspender").await,
        (StatusCode::OK, None)
    );
    assert_eq!(
        estados_de(&pool, eid, &[&otra_de_marta, &de_marta_marketing, &de_rosa]).await,
        ["anulada", "pendiente", "pendiente"]
    );
    assert_eq!(auditorias(&pool, &e.empresa, "anular").await, anuladas + 2);
}
