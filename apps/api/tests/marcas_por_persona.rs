//! Marcas por persona (spec 019) contra PostgreSQL de verdad y la aplicación completa: asignar y leer por HTTP (403, 404 y
//! 422), la tabla `usuarios.membresia_marcas` con su seguridad por fila, sus claves foráneas y los privilegios de `crm_app`
//! directo en la base, y el filtro de publicaciones. Cada prueba lleva el id de su escenario (`019-R#`); las de seguridad se
//! demostraron rompiendo a propósito lo que protegen (la evidencia está en la entrega de la pieza).
//!
//! Necesitan la base de prueba (`TEST_DATABASE_URL` y `TEST_DATABASE_URL_MIGRACIONES`); sin ella se saltan, salvo con
//! `EXIGIR_BD=1` (lo pone `scripts/verificar.sh`).
#![allow(clippy::unwrap_used)]

mod comun;
mod comun_pub;

use axum::Router;
use axum::http::{Method, StatusCode};
use comun::{agregar, app_con, correo, pedir, pedir_como};
use comun_pub::{Escenario, archivo, escenario, pedir_con_id, publicacion};
use kernel::{EmpresaId, MarcaId, MarcasVisibles, UsuarioId};
use plataforma::bd::transaccion_de;
use publicaciones_application::ports::outbound::{
    DejarPorAprobar, GuardarArchivoDeLamina, GuardarPublicacion,
};
use publicaciones_outbound::EscrituraPublicacionesPg;
use serde_json::{Value, json};
use sqlx::PgPool;
use usuarios_application::ports::outbound::{LeerMarcasDePersona, PersonasGlobales};
use usuarios_outbound::LecturaUsuariosPg;
use uuid::Uuid;

async fn app() -> Option<(Router, PgPool)> {
    app_con(comun::keycloak().await).await
}

/// El código de error de PostgreSQL de una sentencia que falló (`None` si no falló o no fue de la base).
fn codigo<T>(r: Result<T, sqlx::Error>) -> Option<String> {
    match r {
        Err(sqlx::Error::Database(d)) => d.code().map(|c| c.into_owned()),
        _ => None,
    }
}

fn uuid(texto: &str) -> Uuid {
    Uuid::parse_str(texto).unwrap()
}

/// La ruta de las marcas de una persona.
fn ruta(empresa: &str, usuario: &str) -> String {
    format!("/v1/empresas/{empresa}/usuarios/{usuario}/marcas")
}

/// Crea una marca como ese token y devuelve su id.
async fn crear_marca(app: &Router, token: &str, empresa: &str, nombre: &str) -> String {
    let (s, m, _) = pedir_como(
        app,
        Some(token),
        Method::POST,
        &format!("/v1/empresas/{empresa}/marcas"),
        Some(json!({"nombre": format!("{nombre} {}", Uuid::new_v4().simple()), "nombre_corto": "M", "color": "#112233"})),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED, "{m}");
    m["id"].as_str().unwrap().to_owned()
}

/// El escenario de publicaciones (Administrador, Marketing y Atención al cliente, una marca) más una segunda marca, una
/// persona de Gerencia y los ids de Marketing y Gerencia.
struct Equipo {
    e: Escenario,
    marca2: String,
    gerencia: String,
    gerencia_id: String,
}

async fn equipo(app: &Router) -> Equipo {
    let e = escenario(app).await;
    let marca2 = crear_marca(app, &e.admin, &e.empresa, "Kelin").await;
    let c = correo("gerencia");
    let gerencia_id = agregar(app, &e.empresa, &c, "Gerencia").await;
    Equipo {
        e,
        marca2,
        gerencia: format!("persona:{c}"),
        gerencia_id,
    }
}

/// `PUT` de las marcas de una persona como ese token: estado y cuerpo.
async fn asignar(
    app: &Router,
    token: &str,
    empresa: &str,
    usuario: &str,
    marcas: &[&str],
) -> (StatusCode, Value) {
    let (s, c, _) = pedir_como(
        app,
        Some(token),
        Method::PUT,
        &ruta(empresa, usuario),
        Some(json!({"marcas": marcas})),
    )
    .await;
    (s, c)
}

/// `GET` de las marcas de una persona como ese token.
async fn ver(app: &Router, token: &str, empresa: &str, usuario: &str) -> (StatusCode, Value) {
    let (s, c, _) = pedir_como(app, Some(token), Method::GET, &ruta(empresa, usuario), None).await;
    (s, c)
}

/// Las marcas de un cuerpo `{"marcas": […]}`, ordenadas, para comparar sin depender del orden.
fn marcas_de(cuerpo: &Value) -> Vec<String> {
    let mut m: Vec<String> = cuerpo["marcas"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap().to_owned())
        .collect();
    m.sort();
    m
}

/// Las filas de auditoría `asignar_marcas` de la empresa, de la más vieja a la más nueva: (persona, actor_tipo, cambios).
async fn auditoria(pool: &PgPool, empresa: &str) -> Vec<(Uuid, String, Value)> {
    let mut tx = transaccion_de(pool, EmpresaId::desde(uuid(empresa)))
        .await
        .unwrap();
    let filas = sqlx::query_as(
        "SELECT entidad_id, actor_tipo, cambios FROM usuarios.auditoria
         WHERE accion = 'asignar_marcas' ORDER BY creado_en, id",
    )
    .fetch_all(&mut *tx)
    .await
    .unwrap();
    tx.rollback().await.unwrap();
    filas
}

// Aceptación: 019-R1
#[tokio::test]
async fn el_administrador_asigna_reemplaza_y_quita_marcas_y_queda_en_la_auditoria() {
    let Some((app, pool)) = app().await else { return };
    let q = equipo(&app).await;
    let (e, marta) = (&q.e.empresa, &q.e.marketing_id);
    let (m1, m2) = (&q.e.marca, &q.marca2);
    assert_eq!(ver(&app, &q.e.admin, e, marta).await.1, json!({"marcas": []}));

    let (s, c) = asignar(&app, &q.e.admin, e, marta, &[m1]).await;
    assert_eq!((s, marcas_de(&c)), (StatusCode::OK, vec![m1.clone()]));
    assert_eq!(
        marcas_de(&ver(&app, &q.e.admin, e, marta).await.1),
        vec![m1.clone()]
    );

    // Repetir el mismo conjunto da lo mismo y no anota otra vez.
    asignar(&app, &q.e.admin, e, marta, &[m1, m1]).await;
    assert_eq!(auditoria(&pool, e).await.len(), 1);

    let mut ambas = vec![m1.clone(), m2.clone()];
    ambas.sort();
    let (_, c) = asignar(&app, &q.e.admin, e, marta, &[m2, m1]).await;
    assert_eq!(marcas_de(&c), ambas);
    let (_, c) = asignar(&app, &q.e.admin, e, marta, &[]).await;
    assert_eq!(marcas_de(&c), Vec::<String>::new());

    // Cada cambio quedó en la auditoría, sobre la persona, con las marcas de antes y las de ahora.
    let filas = auditoria(&pool, e).await;
    assert_eq!(filas.len(), 3);
    assert!(
        filas
            .iter()
            .all(|(p, tipo, _)| *p == uuid(marta) && tipo == "equipo")
    );
    assert_eq!(
        filas[0].2,
        json!({"antes": {"marcas": []}, "despues": {"marcas": [m1]}})
    );
    assert_eq!(filas[2].2["despues"], json!({"marcas": []}));
}

// Aceptación: 019-R1
// Seguridad: asignar y ver marcas piden `marcas:manejar`: Marketing y Gerencia, que no lo tienen, reciben 403 y no cambian nada.
#[tokio::test]
async fn sin_marcas_manejar_es_403_y_no_cambia_nada() {
    let Some((app, pool)) = app().await else { return };
    let q = equipo(&app).await;
    let (e, marta) = (&q.e.empresa, &q.e.marketing_id);
    for token in [&q.e.marketing, &q.gerencia, &q.e.atencion] {
        assert_eq!(
            asignar(&app, token, e, marta, &[&q.e.marca]).await.0,
            StatusCode::FORBIDDEN
        );
        assert_eq!(ver(&app, token, e, marta).await.0, StatusCode::FORBIDDEN);
    }
    assert!(auditoria(&pool, e).await.is_empty());
    assert_eq!(ver(&app, &q.e.admin, e, marta).await.1, json!({"marcas": []}));
    // Sin sesión, 401.
    let (s, _, _) = pedir_como(&app, None, Method::GET, &ruta(e, marta), None).await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);
}

// Aceptación: 019-R3
// Seguridad: lo de otra empresa y la persona que no es de la empresa responden 404.
#[tokio::test]
async fn lo_ajeno_es_404() {
    let Some((app, _)) = app().await else { return };
    let q = equipo(&app).await;
    let otra = equipo(&app).await;
    let (e, marta) = (&q.e.empresa, &q.e.marketing_id);
    // El administrador de otra empresa no ve esta: ni el GET ni el PUT, aunque la persona exista.
    assert_eq!(ver(&app, &otra.e.admin, e, marta).await.0, StatusCode::NOT_FOUND);
    assert_eq!(
        asignar(&app, &otra.e.admin, e, marta, &[&otra.e.marca]).await.0,
        StatusCode::NOT_FOUND
    );
    // Una persona de la otra empresa no es de esta: 404 también para el administrador de esta.
    assert_eq!(
        ver(&app, &q.e.admin, e, &otra.e.marketing_id).await.0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        asignar(&app, &q.e.admin, e, &otra.e.marketing_id, &[&q.e.marca])
            .await
            .0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        asignar(&app, &q.e.admin, e, &Uuid::new_v4().to_string(), &[])
            .await
            .0,
        StatusCode::NOT_FOUND
    );
    // El admin de plataforma sí puede.
    let (s, _) = asignar(&app, comun::ADMIN, e, marta, &[&q.e.marca]).await;
    assert_eq!(s, StatusCode::OK);
}

// Aceptación: 019-R1
#[tokio::test]
async fn una_marca_de_otra_empresa_archivada_o_de_mas_es_422_y_no_deja_nada() {
    let Some((app, pool)) = app().await else { return };
    let q = equipo(&app).await;
    let otra = equipo(&app).await;
    let (e, marta) = (&q.e.empresa, &q.e.marketing_id);
    let archivada = crear_marca(&app, &q.e.admin, e, "Vieja").await;
    let (s, _, _) = pedir_como(
        &app,
        Some(&q.e.admin),
        Method::POST,
        &format!("/v1/empresas/{e}/marcas/{archivada}/archivar"),
        None,
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let inexistente = Uuid::new_v4().to_string();
    let de_mas: Vec<String> = (0..51).map(|_| Uuid::new_v4().to_string()).collect();
    let de_mas: Vec<&str> = de_mas.iter().map(String::as_str).collect();
    let casos: [(&str, Vec<&str>); 4] = [
        ("de otra empresa", vec![&q.e.marca, &otra.e.marca]),
        ("archivada", vec![&archivada]),
        ("inexistente", vec![&inexistente]),
        ("51 marcas", de_mas),
    ];
    for (que, marcas) in casos {
        let (s, c) = asignar(&app, &q.e.admin, e, marta, &marcas).await;
        assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{que}: {c}");
        assert_eq!(c["error"]["campo"], "marcas", "{que}");
    }
    // Un cuerpo que no es un arreglo de ids no entra.
    let (s, _, _) = pedir_como(
        &app,
        Some(&q.e.admin),
        Method::PUT,
        &ruta(e, marta),
        Some(json!({"marcas": ["no-es-un-id"]})),
    )
    .await;
    assert!(s.is_client_error(), "{s}");
    assert_eq!(ver(&app, &q.e.admin, e, marta).await.1, json!({"marcas": []}));
    assert!(auditoria(&pool, e).await.is_empty());
}

/// Con `empresa` fijada, el id de la membresía de esa persona.
async fn membresia(pool: &PgPool, empresa: &str, usuario: &str) -> Uuid {
    let mut tx = transaccion_de(pool, EmpresaId::desde(uuid(empresa)))
        .await
        .unwrap();
    let id =
        sqlx::query_scalar("SELECT id FROM usuarios.membresias WHERE empresa_id = $1 AND usuario_id = $2")
            .bind(uuid(empresa))
            .bind(uuid(usuario))
            .fetch_one(&mut *tx)
            .await
            .unwrap();
    tx.rollback().await.unwrap();
    id
}

// Aceptación: 019-R3
// Seguridad: la base impide mezclar empresas en una asignación, por clave foránea y por seguridad por fila.
#[tokio::test]
async fn la_base_no_deja_mezclar_empresas() {
    let Some((app, pool)) = app().await else { return };
    let a = equipo(&app).await;
    let b = equipo(&app).await;
    let (ea, eb) = (
        EmpresaId::desde(uuid(&a.e.empresa)),
        EmpresaId::desde(uuid(&b.e.empresa)),
    );
    let membresia_a = membresia(&pool, &a.e.empresa, &a.e.marketing_id).await;
    let membresia_b = membresia(&pool, &b.e.empresa, &b.e.marketing_id).await;
    let insertar =
        "INSERT INTO usuarios.membresia_marcas (empresa_id, membresia_id, marca_id) VALUES ($1, $2, $3)";
    // Con la empresa A fijada: una marca de B → clave foránea (23503); una membresía de B → clave foránea (23503); filas
    // de la empresa B → la política por_empresa (42501).
    for (empresa, membresia, marca, esperado) in [
        (&a.e.empresa, membresia_a, &b.e.marca, "23503"),
        (&a.e.empresa, membresia_b, &a.e.marca, "23503"),
        (&b.e.empresa, membresia_b, &b.e.marca, "42501"),
    ] {
        let mut tx = transaccion_de(&pool, ea).await.unwrap();
        let r = sqlx::query(insertar)
            .bind(uuid(empresa))
            .bind(membresia)
            .bind(uuid(marca))
            .execute(&mut *tx)
            .await;
        assert_eq!(codigo(r).as_deref(), Some(esperado), "{empresa} {marca}");
    }
    // Cada empresa ve solo lo suyo, y sin empresa fijada no se ve nada.
    asignar(&app, &a.e.admin, &a.e.empresa, &a.e.marketing_id, &[&a.e.marca]).await;
    asignar(&app, &b.e.admin, &b.e.empresa, &b.e.marketing_id, &[&b.e.marca]).await;
    for (fijada, propia) in [(ea, &a.e.empresa), (eb, &b.e.empresa)] {
        let mut tx = transaccion_de(&pool, fijada).await.unwrap();
        let empresas: Vec<Uuid> =
            sqlx::query_scalar("SELECT DISTINCT empresa_id FROM usuarios.membresia_marcas")
                .fetch_all(&mut *tx)
                .await
                .unwrap();
        assert_eq!(empresas, vec![uuid(propia)]);
    }
    let sin_empresa: i64 = sqlx::query_scalar("SELECT count(*) FROM usuarios.membresia_marcas")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(sin_empresa, 0);
}

// Seguridad: la política «propias» (0022) solo deja leer las marcas asignadas a la propia persona, y no deja escribir.
#[tokio::test]
async fn la_politica_propias_solo_deja_leer_las_marcas_de_la_persona() {
    let Some((app, pool)) = app().await else { return };
    let a = equipo(&app).await;
    let otra = agregar(&app, &a.e.empresa, &correo("beto"), "Atención al cliente").await;
    for (persona, marca) in [(&a.e.marketing_id, &a.e.marca), (&otra, &a.marca2)] {
        let (s, c) = asignar(&app, &a.e.admin, &a.e.empresa, persona, &[marca]).await;
        assert_eq!(s, StatusCode::OK, "{c}");
    }
    let mut tx = pool.begin().await.unwrap();
    sqlx::query("SELECT set_config('app.usuario_id', $1, true)")
        .bind(&a.e.marketing_id)
        .execute(&mut *tx)
        .await
        .unwrap();
    // Con la persona de Marketing fijada y sin empresa: solo su marca, aunque otra persona tenga una asignada.
    let vistas: Vec<Uuid> = sqlx::query_scalar("SELECT marca_id FROM usuarios.membresia_marcas")
        .fetch_all(&mut *tx)
        .await
        .unwrap();
    assert_eq!(vistas, vec![uuid(&a.e.marca)]);
    let borradas = sqlx::query("DELETE FROM usuarios.membresia_marcas")
        .execute(&mut *tx)
        .await
        .unwrap()
        .rows_affected();
    assert_eq!(borradas, 0, "es solo de lectura");
    tx.rollback().await.unwrap();
}

// Seguridad: `crm_app` solo lee, asigna y quita una marca; no cambia filas, no vacía la tabla ni apaga la seguridad por fila.
#[tokio::test]
async fn crm_app_solo_lee_asigna_y_quita() {
    let Some((app, pool)) = app().await else { return };
    let q = equipo(&app).await;
    asignar(&app, &q.e.admin, &q.e.empresa, &q.e.marketing_id, &[&q.e.marca]).await;
    for (privilegio, esperado) in [
        ("SELECT", true),
        ("INSERT", true),
        ("DELETE", true),
        ("UPDATE", false),
        ("TRUNCATE", false),
    ] {
        let tiene: bool =
            sqlx::query_scalar("SELECT has_table_privilege('crm_app', 'usuarios.membresia_marcas', $1)")
                .bind(privilegio)
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(tiene, esperado, "{privilegio}");
    }
    let mut tx = transaccion_de(&pool, EmpresaId::desde(uuid(&q.e.empresa)))
        .await
        .unwrap();
    let r = sqlx::query("UPDATE usuarios.membresia_marcas SET asignada_en = now()")
        .execute(&mut *tx)
        .await;
    assert_eq!(codigo(r).as_deref(), Some("42501"));
    for sql in [
        "ALTER TABLE usuarios.membresia_marcas DISABLE ROW LEVEL SECURITY",
        "ALTER TABLE usuarios.membresia_marcas NO FORCE ROW LEVEL SECURITY",
        "DROP POLICY por_empresa ON usuarios.membresia_marcas",
    ] {
        let r = sqlx::query(sqlx::AssertSqlSafe(sql.to_owned()))
            .execute(&pool)
            .await;
        assert_eq!(codigo(r).as_deref(), Some("42501"), "{sql}");
    }
    let forzada: bool =
        sqlx::query_scalar("SELECT relforcerowsecurity AND relrowsecurity FROM pg_class WHERE oid = 'usuarios.membresia_marcas'::regclass")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert!(forzada, "la seguridad por fila debe estar activa y forzada");
}

/// Guarda una publicación por aprobar de esa marca, por el puerto de escritura, y devuelve su id.
async fn por_aprobar(pool: &PgPool, empresa: EmpresaId, marca: MarcaId) -> String {
    let nueva = publicacion(pool, empresa, marca, 1, vec![]).await;
    let escritura = EscrituraPublicacionesPg::nuevo(pool.clone());
    assert!(escritura.guardar(&nueva).await.unwrap());
    let archivo = archivo(pool, empresa).await;
    escritura
        .asignar(empresa, nueva.id, 1, archivo, None)
        .await
        .unwrap();
    escritura
        .dejar_por_aprobar(empresa, nueva.id, None)
        .await
        .unwrap();
    nueva.id.to_string()
}

/// Los ids de marca de las publicaciones que lista ese token.
async fn marcas_listadas(app: &Router, e: &Equipo, token: &str) -> Vec<String> {
    let (s, c, _) = pedir_como(app, Some(token), Method::GET, &e.e.ruta("?limite=50"), None).await;
    assert_eq!(s, StatusCode::OK, "{c}");
    let mut m: Vec<String> = c["datos"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["marca"].as_str().unwrap().to_owned())
        .collect();
    m.sort();
    m
}

/// El estado de pedir una imagen para esa marca como ese token.
async fn pedir_imagen(app: &Router, token: &str, e: &Equipo, marca: &str) -> StatusCode {
    pedir_con_id(
        app,
        Some(token),
        Method::POST,
        &e.e.ruta("/pedidos"),
        Some(json!({"marca": marca, "formato": "imagen", "tema": "Cómo fijar tu precio"})),
        Some(&format!("marcas-{}", &Uuid::new_v4().simple().to_string()[..12])),
    )
    .await
    .0
}

// Aceptación: 019-R2
// Seguridad: quien tiene marcas asignadas solo lista, ve y pide las suyas; lo de otra marca es 404; Gerencia y el
// Administrador ven todas aunque les asignen; quitar las marcas devuelve la vista completa.
#[tokio::test]
async fn publicaciones_solo_de_las_marcas_que_la_persona_ve() {
    let Some((app, pool)) = app().await else { return };
    let q = equipo(&app).await;
    let empresa = q.e.empresa_id();
    let (m1, m2) = (q.e.marca_id(), MarcaId::desde(uuid(&q.marca2)));
    let (p1, p2) = (
        por_aprobar(&pool, empresa, m1).await,
        por_aprobar(&pool, empresa, m2).await,
    );
    let mut ambas = vec![q.e.marca.clone(), q.marca2.clone()];
    ambas.sort();
    let ver_pub = |token: String, id: String| {
        let (app, ruta) = (app.clone(), q.e.ruta(&format!("/{id}")));
        async move { pedir_como(&app, Some(&token), Method::GET, &ruta, None).await.0 }
    };

    // Sin marcas asignadas, Marketing ve todo y nada cambia para las empresas que no usan esto.
    assert_eq!(marcas_listadas(&app, &q, &q.e.marketing).await, ambas);
    assert_eq!(ver_pub(q.e.marketing.clone(), p2.clone()).await, StatusCode::OK);

    // El Administrador le asigna solo la marca 1.
    let (s, _) = asignar(&app, &q.e.admin, &q.e.empresa, &q.e.marketing_id, &[&q.e.marca]).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(
        marcas_listadas(&app, &q, &q.e.marketing).await,
        vec![q.e.marca.clone()]
    );
    assert_eq!(ver_pub(q.e.marketing.clone(), p1.clone()).await, StatusCode::OK);
    assert_eq!(
        ver_pub(q.e.marketing.clone(), p2.clone()).await,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        pedir_imagen(&app, &q.e.marketing, &q, &q.marca2).await,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        pedir_imagen(&app, &q.e.marketing, &q, &q.e.marca).await,
        StatusCode::ACCEPTED
    );

    // Gerencia y el Administrador ven todas aunque tengan marcas asignadas.
    asignar(&app, &q.e.admin, &q.e.empresa, &q.gerencia_id, &[&q.e.marca]).await;
    assert_eq!(marcas_listadas(&app, &q, &q.gerencia).await, ambas);
    assert_eq!(ver_pub(q.gerencia.clone(), p2.clone()).await, StatusCode::OK);
    assert_eq!(marcas_listadas(&app, &q, &q.e.admin).await, ambas);
    // El admin de plataforma ve todo.
    assert_eq!(marcas_listadas(&app, &q, comun::ADMIN).await, ambas);

    // Sin ninguna marca asignada, otra vez todas.
    asignar(&app, &q.e.admin, &q.e.empresa, &q.e.marketing_id, &[]).await;
    assert_eq!(marcas_listadas(&app, &q, &q.e.marketing).await, ambas);
    assert_eq!(
        pedir_imagen(&app, &q.e.marketing, &q, &q.marca2).await,
        StatusCode::ACCEPTED
    );
}

// Aceptación: 019-R3
#[tokio::test]
async fn las_marcas_de_una_persona_en_una_empresa_no_cambian_lo_que_ve_en_otra() {
    let Some((app, _)) = app().await else { return };
    let a = equipo(&app).await;
    let correo_ana = correo("ana");
    // La misma persona trabaja en las dos empresas como Marketing.
    let b = equipo(&app).await;
    let ana_a = agregar(&app, &a.e.empresa, &correo_ana, "Marketing").await;
    let ana_b = agregar(&app, &b.e.empresa, &correo_ana, "Marketing").await;
    assert_eq!(ana_a, ana_b);
    asignar(&app, &a.e.admin, &a.e.empresa, &ana_a, &[&a.e.marca]).await;
    assert_eq!(
        marcas_de(&ver(&app, &a.e.admin, &a.e.empresa, &ana_a).await.1),
        vec![a.e.marca.clone()]
    );
    assert_eq!(
        marcas_de(&ver(&app, &b.e.admin, &b.e.empresa, &ana_b).await.1),
        Vec::<String>::new()
    );
    let (s, _, _) = pedir(
        &app,
        Method::GET,
        &format!("/v1/empresas/{}/publicaciones", b.e.empresa),
        None,
    )
    .await;
    assert_eq!(s, StatusCode::OK);
}

// Aceptación: 019-R2
// Seguridad: cómo va un pedido sigue la regla de las marcas (el de una marca que no se ve es 404) y su respuesta nunca trae la
// entrada del trabajo ni la marca.
#[tokio::test]
async fn el_pedido_de_otra_marca_es_404_y_la_respuesta_no_trae_la_entrada() {
    let Some((app, _)) = app().await else { return };
    let q = equipo(&app).await;
    // El Administrador pide para la marca 2 (con la 1 sería lo mismo al revés).
    let (s, aceptado) = pedir_con_id(
        &app,
        Some(&q.e.admin),
        Method::POST,
        &q.e.ruta("/pedidos"),
        Some(json!({"marca": q.marca2, "formato": "imagen", "tema": "Cómo fijar tu precio"})),
        Some(&format!(
            "pedido-b-{}",
            &Uuid::new_v4().simple().to_string()[..10]
        )),
    )
    .await;
    assert_eq!(s, StatusCode::ACCEPTED, "{aceptado}");
    let ruta_pedido =
        q.e.ruta(&format!("/pedidos/{}", aceptado["trabajo"].as_str().unwrap()));
    let estado_de = |token: String| {
        let (app, ruta) = (app.clone(), ruta_pedido.clone());
        async move { pedir_como(&app, Some(&token), Method::GET, &ruta, None).await }
    };

    // Sin restricción, Marketing lo ve; la respuesta lleva solo lo del pedido.
    let (s, cuerpo, _) = estado_de(q.e.marketing.clone()).await;
    assert_eq!(s, StatusCode::OK);
    let mut claves: Vec<&str> = cuerpo.as_object().unwrap().keys().map(String::as_str).collect();
    claves.sort_unstable();
    assert_eq!(
        claves,
        [
            "creado_en",
            "estado",
            "motivo",
            "publicacion",
            "trabajo",
            "vuelve_en"
        ]
    );
    assert!(
        !cuerpo.to_string().contains(&q.marca2),
        "la marca no sale en la respuesta"
    );

    // Con solo la marca 1, el pedido de la marca 2 no existe; Gerencia, el Administrador y el admin de plataforma lo ven.
    asignar(&app, &q.e.admin, &q.e.empresa, &q.e.marketing_id, &[&q.e.marca]).await;
    assert_eq!(estado_de(q.e.marketing.clone()).await.0, StatusCode::NOT_FOUND);
    asignar(&app, &q.e.admin, &q.e.empresa, &q.gerencia_id, &[&q.e.marca]).await;
    for token in [&q.gerencia, &q.e.admin, &comun::ADMIN.to_owned()] {
        assert_eq!(estado_de(token.clone()).await.0, StatusCode::OK, "{token}");
    }
    // Asignarle la marca 2 se lo devuelve.
    asignar(&app, &q.e.admin, &q.e.empresa, &q.e.marketing_id, &[&q.marca2]).await;
    assert_eq!(estado_de(q.e.marketing.clone()).await.0, StatusCode::OK);
}

// Aceptación: 019-R2
// Las marcas archivadas se ignoran: con una asignada archivada y otra activa solo cuenta la activa, y si todas están archivadas la
// persona no ve ninguna publicación (no vuelve a ver todas) hasta que le asignen otra.
#[tokio::test]
async fn las_marcas_archivadas_se_ignoran_al_filtrar_las_publicaciones() {
    let Some((app, pool)) = app().await else { return };
    let q = equipo(&app).await;
    let empresa = q.e.empresa_id();
    let (m1, m2) = (q.e.marca_id(), MarcaId::desde(uuid(&q.marca2)));
    por_aprobar(&pool, empresa, m1).await;
    por_aprobar(&pool, empresa, m2).await;
    let archivar = |marca: String| {
        let (app, ruta, token) = (
            app.clone(),
            format!("/v1/empresas/{}/marcas/{marca}/archivar", q.e.empresa),
            q.e.admin.clone(),
        );
        async move { pedir_como(&app, Some(&token), Method::POST, &ruta, None).await.0 }
    };
    asignar(
        &app,
        &q.e.admin,
        &q.e.empresa,
        &q.e.marketing_id,
        &[&q.e.marca, &q.marca2],
    )
    .await;
    let mut ambas = vec![q.e.marca.clone(), q.marca2.clone()];
    ambas.sort();
    assert_eq!(marcas_listadas(&app, &q, &q.e.marketing).await, ambas);

    assert_eq!(archivar(q.marca2.clone()).await, StatusCode::OK);
    assert_eq!(
        marcas_listadas(&app, &q, &q.e.marketing).await,
        vec![q.e.marca.clone()]
    );
    assert_eq!(archivar(q.e.marca.clone()).await, StatusCode::OK);
    assert_eq!(
        marcas_listadas(&app, &q, &q.e.marketing).await,
        Vec::<String>::new()
    );
    // El Administrador sigue viendo todo, y lo asignado se sigue leyendo para poder quitarlo.
    assert_eq!(marcas_listadas(&app, &q, &q.e.admin).await, ambas);
    assert_eq!(
        marcas_de(&ver(&app, &q.e.admin, &q.e.empresa, &q.e.marketing_id).await.1),
        ambas
    );
    // Quitar las marcas devuelve la vista completa.
    asignar(&app, &q.e.admin, &q.e.empresa, &q.e.marketing_id, &[]).await;
    assert_eq!(marcas_listadas(&app, &q, &q.e.marketing).await, ambas);
}

/// El id de una persona o de una marca que llegó como texto de la API.
fn usuario(texto: &str) -> UsuarioId {
    UsuarioId::desde(uuid(texto))
}

fn marca(texto: &str) -> MarcaId {
    MarcaId::desde(uuid(texto))
}

// Aceptación: 019-R2, 019-R3 (issue #49, punto 3)
// La sesión ya trae las marcas con cada membresía: pedir las marcas de quien hace el pedido no cuesta otro viaje (lo mide
// `sentencias.rs`). Aquí se prueba que lo que trae es lo correcto, por empresa y con la regla del rol.
#[tokio::test]
async fn la_sesion_trae_las_marcas_de_cada_membresia_con_la_regla_del_rol() {
    let Some((app, pool)) = app().await else { return };
    let a = equipo(&app).await;
    let b = equipo(&app).await;
    let correo_ana = correo("ana");
    let ana = agregar(&app, &a.e.empresa, &correo_ana, "Marketing").await;
    assert_eq!(agregar(&app, &b.e.empresa, &correo_ana, "Marketing").await, ana);
    assert_eq!(
        asignar(&app, &a.e.admin, &a.e.empresa, &ana, &[&a.e.marca])
            .await
            .0,
        StatusCode::OK
    );
    // Gerencia ve todas aunque tenga marcas asignadas.
    assert_eq!(
        asignar(&app, &a.e.admin, &a.e.empresa, &a.gerencia_id, &[&a.marca2])
            .await
            .0,
        StatusCode::OK
    );
    let lectura = LecturaUsuariosPg::nuevo(pool.clone());
    let de = |membresias: &[kernel::Membresia], empresa: &str| {
        membresias
            .iter()
            .find(|m| m.empresa == EmpresaId::desde(uuid(empresa)))
            .and_then(|m| m.marcas.clone())
    };

    let de_ana = lectura.membresias_de(usuario(&ana)).await.unwrap();
    // En A tiene la marca asignada (todavía sin quitar las archivadas: eso lo sabe empresas); en B, ninguna asignada, ve todas.
    assert_eq!(
        de(&de_ana, &a.e.empresa),
        Some(MarcasVisibles::Solo(vec![marca(&a.e.marca)]))
    );
    assert_eq!(de(&de_ana, &b.e.empresa), Some(MarcasVisibles::Todas));
    let de_gerencia = lectura.membresias_de(usuario(&a.gerencia_id)).await.unwrap();
    assert_eq!(de(&de_gerencia, &a.e.empresa), Some(MarcasVisibles::Todas));
    // Quitar las marcas se nota en la lectura siguiente.
    asignar(&app, &a.e.admin, &a.e.empresa, &ana, &[]).await;
    let de_ana = lectura.membresias_de(usuario(&ana)).await.unwrap();
    assert_eq!(de(&de_ana, &a.e.empresa), Some(MarcasVisibles::Todas));
}

// Aceptación: 019-R3, 028-R7 (issue #49, punto 3)
// Seguridad: la lectura por lote de las marcas de varias personas solo ve a las de la empresa pedida, aunque se le pida por
// alguien de otra.
#[tokio::test]
async fn las_marcas_de_varias_personas_salen_de_una_lectura_y_solo_de_esa_empresa() {
    let Some((app, pool)) = app().await else { return };
    let a = equipo(&app).await;
    let b = equipo(&app).await;
    let ana = agregar(&app, &a.e.empresa, &correo("ana"), "Marketing").await;
    let solo_en_b = agregar(&app, &b.e.empresa, &correo("beto"), "Marketing").await;
    assert_eq!(
        asignar(&app, &a.e.admin, &a.e.empresa, &ana, &[&a.e.marca, &a.marca2])
            .await
            .0,
        StatusCode::OK
    );
    assert_eq!(
        asignar(&app, &b.e.admin, &b.e.empresa, &solo_en_b, &[&b.e.marca])
            .await
            .0,
        StatusCode::OK
    );
    let lectura = LecturaUsuariosPg::nuevo(pool);
    let pedidas = [usuario(&ana), usuario(&a.gerencia_id), usuario(&solo_en_b)];

    let mut leidas = lectura
        .marcas_de_varias(EmpresaId::desde(uuid(&a.e.empresa)), &pedidas)
        .await
        .unwrap();
    leidas.sort_by_key(|(u, _)| *u);
    let mut esperadas = vec![
        (
            usuario(&ana),
            ("Marketing", vec![marca(&a.e.marca), marca(&a.marca2)]),
        ),
        (usuario(&a.gerencia_id), ("Gerencia", vec![])),
    ];
    esperadas.sort_by_key(|(u, _)| *u);
    let leidas: Vec<_> = leidas.into_iter().map(|(u, p)| (u, (p.rol, p.marcas))).collect();
    let esperadas: Vec<_> = esperadas
        .into_iter()
        .map(|(u, (rol, marcas))| (u, (rol.to_owned(), marcas)))
        .collect();
    // Beto es de B: en A no sale. Una lista vacía no devuelve nada.
    assert_eq!(leidas, esperadas);
    assert!(
        lectura
            .marcas_de_varias(EmpresaId::desde(uuid(&a.e.empresa)), &[])
            .await
            .unwrap()
            .is_empty()
    );
}
