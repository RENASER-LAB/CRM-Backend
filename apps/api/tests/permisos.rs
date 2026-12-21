//! Pruebas de integración de la pieza A de la spec 013 (permisos por rol): el catálogo, la tabla `rol_permisos` con su
//! seguridad por fila, los permisos que llegan con la membresía y, más abajo, las rutas de permisos.
//!
//! Necesitan la base de prueba (`TEST_DATABASE_URL` y `TEST_DATABASE_URL_MIGRACIONES`); sin ella se saltan, salvo con
//! `EXIGIR_BD=1` (lo pone `scripts/verificar.sh`).
#![allow(clippy::unwrap_used)]

mod comun;

use axum::Router;
use comun::{agregar, app_con, correo, crear_empresa, rol};
use kernel::{EmpresaId, Permiso};
use sqlx::PgPool;
use std::collections::BTreeMap;
use uuid::Uuid;

/// La aplicación conectada a la base de prueba, ya migrada, con un Keycloak de mentira que responde.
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

/// Le da `permiso` al rol `rol_id` de la empresa como lo hace la app (`crm_app`, con la empresa fijada).
async fn dar(pool: &PgPool, empresa: &str, rol_id: &str, permiso: &str) {
    let mut tx = plataforma::bd::transaccion_de(pool, EmpresaId::desde(uuid(empresa)))
        .await
        .unwrap();
    sqlx::query("INSERT INTO usuarios.rol_permisos (empresa_id, rol_id, permiso_codigo) VALUES ($1, $2, $3)")
        .bind(uuid(empresa))
        .bind(uuid(rol_id))
        .bind(permiso)
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
}

/// Le quita todos sus permisos al rol, como lo hace la app: borrando sus filas.
async fn quitar_todos(pool: &PgPool, empresa: &str, rol_id: &str) {
    let mut tx = plataforma::bd::transaccion_de(pool, EmpresaId::desde(uuid(empresa)))
        .await
        .unwrap();
    sqlx::query("DELETE FROM usuarios.rol_permisos WHERE rol_id = $1")
        .bind(uuid(rol_id))
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
}

#[tokio::test]
async fn el_catalogo_de_la_base_es_igual_al_enum_de_kernel() {
    // Aceptación: 013-R1
    // Aceptación: 015-A14
    let Some((_, pool)) = app().await else { return };
    let en_base: Vec<(String, String)> =
        sqlx::query_as("SELECT codigo, descripcion FROM usuarios.permisos ORDER BY codigo")
            .fetch_all(&pool)
            .await
            .unwrap();
    let mut en_codigo: Vec<(String, String)> = Permiso::TODOS
        .iter()
        .map(|p| (p.codigo().to_owned(), p.descripcion().to_owned()))
        .collect();
    en_codigo.sort();
    assert_eq!(
        en_base, en_codigo,
        "la tabla permisos y kernel::Permiso se separaron"
    );
}

#[tokio::test]
async fn la_app_solo_lee_el_catalogo_y_no_actualiza_rol_permisos() {
    let Some((app, pool)) = app().await else { return };
    let a = crear_empresa(&app).await["id"].as_str().unwrap().to_owned();
    let gerencia = rol(&app, &a, "Gerencia").await;
    dar(&pool, &a, &gerencia, "personas:manejar").await;
    // El catálogo es fijo: crm_app no puede agregar, cambiar ni borrar permisos.
    for sentencia in [
        "INSERT INTO usuarios.permisos (codigo, descripcion) VALUES ('reportes:exportar', 'Exportar reportes')",
        "UPDATE usuarios.permisos SET descripcion = 'otra'",
        "DELETE FROM usuarios.permisos",
    ] {
        assert_eq!(
            codigo(sqlx::query(sentencia).execute(&pool).await),
            Some("42501".into()),
            "{sentencia}"
        );
    }
    // Quitar un permiso es borrar su fila; cambiarla no existe.
    let mut tx = plataforma::bd::transaccion_de(&pool, EmpresaId::desde(uuid(&a)))
        .await
        .unwrap();
    let r = sqlx::query("UPDATE usuarios.rol_permisos SET permiso_codigo = 'roles:ver'")
        .execute(&mut *tx)
        .await;
    assert_eq!(codigo(r), Some("42501".into()));
}

#[tokio::test]
async fn rol_permisos_solo_se_ve_y_se_escribe_en_la_empresa_fijada() {
    let Some((app, pool)) = app().await else { return };
    let a = crear_empresa(&app).await["id"].as_str().unwrap().to_owned();
    let b = crear_empresa(&app).await["id"].as_str().unwrap().to_owned();
    let gerencia_b = rol(&app, &b, "Gerencia").await;

    // Con la empresa A fijada se ven solo filas de A (la B también tiene las suyas, ya con sus permisos iniciales).
    let mut tx = plataforma::bd::transaccion_de(&pool, EmpresaId::desde(uuid(&a)))
        .await
        .unwrap();
    let empresas: Vec<Uuid> = sqlx::query_scalar("SELECT DISTINCT empresa_id FROM usuarios.rol_permisos")
        .fetch_all(&mut *tx)
        .await
        .unwrap();
    assert_eq!(empresas, vec![uuid(&a)]);
    // Escribir en nombre de la empresa B desde la A: la política lo rechaza. (`marcas:manejar` no es inicial de Gerencia.)
    let ajeno = sqlx::query(
        "INSERT INTO usuarios.rol_permisos (empresa_id, rol_id, permiso_codigo) VALUES ($1, $2, 'marcas:manejar')",
    )
    .bind(uuid(&b))
    .bind(uuid(&gerencia_b))
    .execute(&mut *tx)
    .await;
    assert_eq!(codigo(ajeno), Some("42501".into()));
    tx.rollback().await.unwrap();

    // Sin empresa fijada, nada.
    let sin_empresa: i64 = sqlx::query_scalar("SELECT count(*) FROM usuarios.rol_permisos")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(sin_empresa, 0);
}

#[tokio::test]
async fn el_rol_de_una_empresa_no_puede_tener_filas_de_otra() {
    let Some((app, pool)) = app().await else { return };
    let a = crear_empresa(&app).await["id"].as_str().unwrap().to_owned();
    let b = crear_empresa(&app).await["id"].as_str().unwrap().to_owned();
    let gerencia_b = rol(&app, &b, "Gerencia").await;
    // La empresa A fijada (para pasar la política) con un rol de la B: la clave foránea compuesta lo rechaza.
    let mut tx = plataforma::bd::transaccion_de(&pool, EmpresaId::desde(uuid(&a)))
        .await
        .unwrap();
    let r = sqlx::query(
        "INSERT INTO usuarios.rol_permisos (empresa_id, rol_id, permiso_codigo) VALUES ($1, $2, 'marcas:ver')",
    )
    .bind(uuid(&a))
    .bind(uuid(&gerencia_b))
    .execute(&mut *tx)
    .await;
    assert_eq!(codigo(r), Some("23503".into()));
}

#[tokio::test]
async fn un_permiso_que_no_esta_en_el_catalogo_no_se_puede_dar() {
    let Some((app, pool)) = app().await else { return };
    let a = crear_empresa(&app).await["id"].as_str().unwrap().to_owned();
    let gerencia = rol(&app, &a, "Gerencia").await;
    let mut tx = plataforma::bd::transaccion_de(&pool, EmpresaId::desde(uuid(&a)))
        .await
        .unwrap();
    let r = sqlx::query(
        "INSERT INTO usuarios.rol_permisos (empresa_id, rol_id, permiso_codigo) VALUES ($1, $2, 'reportes:exportar')",
    )
    .bind(uuid(&a))
    .bind(uuid(&gerencia))
    .execute(&mut *tx)
    .await;
    assert_eq!(codigo(r), Some("23503".into()));
}

#[tokio::test]
async fn membresias_de_trae_los_permisos_del_rol_de_cada_empresa_y_solo_los_de_esa_persona() {
    let Some((app, pool)) = app().await else { return };
    let a = crear_empresa(&app).await["id"].as_str().unwrap().to_owned();
    let b = crear_empresa(&app).await["id"].as_str().unwrap().to_owned();
    let rosa = agregar(&app, &a, &correo("rosa"), "Gerencia").await;
    let juan = agregar(&app, &a, &correo("juan"), "Marketing").await;
    // Rosa también está en B, con otro rol.
    let rosa_correo: String = sqlx::query_scalar("SELECT email FROM usuarios.usuarios WHERE id = $1")
        .bind(uuid(&rosa))
        .fetch_one(&pool)
        .await
        .unwrap();
    agregar(&app, &b, &rosa_correo, "Atención al cliente").await;
    // Se parte de roles sin permisos (los iniciales los prueba A3) para que el resultado sea exacto.
    for (e, r) in [(&a, "Gerencia"), (&a, "Marketing"), (&b, "Atención al cliente")] {
        quitar_todos(&pool, e, &rol(&app, e, r).await).await;
    }
    dar(&pool, &a, &rol(&app, &a, "Gerencia").await, "personas:manejar").await;
    dar(&pool, &a, &rol(&app, &a, "Gerencia").await, "personas:ver").await;
    dar(&pool, &a, &rol(&app, &a, "Marketing").await, "marcas:ver").await;
    dar(
        &pool,
        &b,
        &rol(&app, &b, "Atención al cliente").await,
        "roles:ver",
    )
    .await;

    let consulta = "SELECT empresa_id, rol, permisos FROM usuarios.membresias_de($1) ORDER BY rol";
    let de_rosa: Vec<(Uuid, String, Vec<String>)> = sqlx::query_as(consulta)
        .bind(uuid(&rosa))
        .fetch_all(&pool)
        .await
        .unwrap();
    let mut esperado = vec![
        (
            uuid(&a),
            "Gerencia".to_owned(),
            vec!["personas:manejar".to_owned(), "personas:ver".to_owned()],
        ),
        (
            uuid(&b),
            "Atención al cliente".to_owned(),
            vec!["roles:ver".to_owned()],
        ),
    ];
    esperado.sort_by(|x, y| x.1.cmp(&y.1));
    assert_eq!(de_rosa, esperado);
    // Juan solo recibe los de su rol, no los de Rosa.
    let de_juan: Vec<(Uuid, String, Vec<String>)> = sqlx::query_as(consulta)
        .bind(uuid(&juan))
        .fetch_all(&pool)
        .await
        .unwrap();
    assert_eq!(
        de_juan,
        vec![(uuid(&a), "Marketing".to_owned(), vec!["marcas:ver".to_owned()])]
    );
    // Con la función ya corrida, en la misma conexión, la tabla vuelve a no verse sin empresa ni persona fijadas.
    let mut c = pool.acquire().await.unwrap();
    sqlx::query(consulta)
        .bind(uuid(&rosa))
        .fetch_all(&mut *c)
        .await
        .unwrap();
    let visibles: i64 = sqlx::query_scalar("SELECT count(*) FROM usuarios.rol_permisos")
        .fetch_one(&mut *c)
        .await
        .unwrap();
    assert_eq!(visibles, 0);
}

/// Los permisos de cada rol de la empresa, leídos como la app (`crm_app` con la empresa fijada): rol → códigos
/// ordenados.
async fn permisos_por_rol(pool: &PgPool, empresa: &str) -> BTreeMap<String, Vec<String>> {
    let mut tx = plataforma::bd::transaccion_de(pool, EmpresaId::desde(uuid(empresa)))
        .await
        .unwrap();
    let filas: Vec<(String, Option<String>)> = sqlx::query_as(
        "SELECT r.nombre, rp.permiso_codigo FROM usuarios.roles r
         LEFT JOIN usuarios.rol_permisos rp ON rp.empresa_id = r.empresa_id AND rp.rol_id = r.id
         ORDER BY r.nombre, rp.permiso_codigo",
    )
    .fetch_all(&mut *tx)
    .await
    .unwrap();
    tx.rollback().await.unwrap();
    let mut por_rol: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (rol, permiso) in filas {
        por_rol.entry(rol).or_default().extend(permiso);
    }
    por_rol
}

/// Lo que debe tener cada rol base al nacer (spec 013, plan de la pieza A, decisión del dueño sobre publicaciones y spec 015
/// sobre contactos, spec 017 sobre chats y spec 018 sobre seguimiento),
/// escrito a mano: no se calcula con el mismo código que se prueba.
fn iniciales() -> BTreeMap<String, Vec<String>> {
    let ver = [
        "chats:ver",
        "contactos:ver",
        "eventos:ver",
        "marcas:ver",
        "personas:ver",
        "roles:ver",
    ];
    let con_publicaciones = [
        &ver[..],
        &[
            "publicaciones:pedir",
            "publicaciones:ver",
            "publicaciones:programar",
        ],
    ]
    .concat();
    // Coordinación de marketing y Atención al cliente también manejan contactos (015-R2).
    // y atienden chats (017-R2); Gerencia y Marketing solo los ven.
    // Coordinación de marketing además aprueba y fija las reglas; todos los que piden, programan (023-R8, P4-A).
    let coordinacion = [
        &con_publicaciones[..],
        &[
            "contactos:manejar",
            "chats:atender",
            "publicaciones:aprobar",
            "publicaciones:reglas",
        ],
    ]
    .concat();
    let atencion = [&ver[..], &["contactos:manejar", "chats:atender"]].concat();
    // Todos ven y manejan el seguimiento; Gerencia y Coordinación de marketing lo ven de toda la empresa (018-R2).
    let en_seguimiento = ["seguimiento:ver", "seguimiento:manejar"];
    let con_todo_el_seguimiento = ["seguimiento:ver", "seguimiento:manejar", "seguimiento:ver_todo"];
    // Todos ven los eventos; Gerencia maneja productos y eventos y aprueba reembolsos; Atención al cliente inscribe, valida
    // pagos, hace check-in y registra reembolsos (spec 020, plan §5).
    let de_gerencia_en_ventas = ["productos:manejar", "eventos:manejar", "reembolsos:aprobar"];
    let de_atencion_en_ventas = [
        "inscripciones:manejar",
        "pagos:validar",
        "checkin:registrar",
        "reembolsos:registrar",
    ];
    // Campañas (spec 024, plan §12): Gerencia, Marketing y Coordinación las ven; Coordinación las arma, publica y pide landings
    // con IA; Gerencia y Coordinación ven las cuentas que anuncian.
    let de_gerencia_en_campanas = ["campanas:ver", "anuncios:ver"];
    let de_coordinacion_en_campanas = [
        "campanas:ver",
        "campanas:manejar",
        "campanas:publicar",
        "landings:generar",
        "anuncios:ver",
    ];
    // Gerencia ve los documentos de la IA; Coordinación de marketing también los maneja (025, Q7).
    let ve_documentos = ["documentos:ver"];
    let maneja_documentos = ["documentos:ver", "documentos:manejar"];
    // Studios (spec 041): Marketing ve y pide, Coordinación los tres, Gerencia ve y aprueba, Atención ninguno.
    let studios_ver_pedir = ["studios:ver", "studios:pedir"];
    let studios_los_tres = ["studios:ver", "studios:pedir", "studios:aprobar"];
    let studios_ver_aprobar = ["studios:ver", "studios:aprobar"];
    fn con<'a>(base: &[&'a str], mas: &[&'a str]) -> Vec<&'a str> {
        [base, mas].concat()
    }
    let todos = [
        "anuncios:manejar",
        "anuncios:ver",
        "auditoria:ver",
        "campanas:manejar",
        "campanas:publicar",
        "campanas:ver",
        "chats:administrar",
        "chats:atender",
        "chats:ver",
        "checkin:registrar",
        "contactos:manejar",
        "contactos:ver",
        "documentos:manejar",
        "documentos:ver",
        "eventos:manejar",
        "eventos:ver",
        "inscripciones:manejar",
        "invitaciones:manejar",
        "landings:generar",
        "marcas:manejar",
        "marcas:ver",
        "pagos:validar",
        "personas:manejar",
        "personas:ver",
        "productos:manejar",
        "publicaciones:aprobar",
        "publicaciones:pedir",
        "publicaciones:programar",
        "publicaciones:reglas",
        "publicaciones:ver",
        "reembolsos:aprobar",
        "reembolsos:registrar",
        "roles:manejar",
        "roles:ver",
        "seguimiento:manejar",
        "seguimiento:ver",
        "seguimiento:ver_todo",
        "studios:aprobar",
        "studios:pedir",
        "studios:ver",
    ];
    let de = |codigos: &[&str]| {
        let mut v: Vec<String> = codigos.iter().map(|c| (*c).to_owned()).collect();
        v.sort();
        v
    };
    BTreeMap::from([
        ("Administrador".to_owned(), de(&todos)),
        (
            "Atención al cliente".to_owned(),
            de(&con(&con(&atencion, &en_seguimiento), &de_atencion_en_ventas)),
        ),
        (
            "Coordinación de marketing".to_owned(),
            de(&con(
                &con(
                    &con(
                        &con(&coordinacion, &con_todo_el_seguimiento),
                        &de_coordinacion_en_campanas,
                    ),
                    &maneja_documentos,
                ),
                &studios_los_tres,
            )),
        ),
        (
            "Gerencia".to_owned(),
            de(&con(
                &con(
                    &con(
                        &con(
                            &con(&con_publicaciones, &con_todo_el_seguimiento),
                            &de_gerencia_en_ventas,
                        ),
                        &de_gerencia_en_campanas,
                    ),
                    &ve_documentos,
                ),
                &studios_ver_aprobar,
            )),
        ),
        (
            "Marketing".to_owned(),
            de(&con(
                &con(&con(&con_publicaciones, &en_seguimiento), &["campanas:ver"]),
                &studios_ver_pedir,
            )),
        ),
    ])
}

#[tokio::test]
async fn una_empresa_nueva_nace_con_sus_5_roles_y_sus_permisos_iniciales() {
    // Aceptación: 013-R2
    // Aceptación: 015-A14
    let Some((app, pool)) = app().await else { return };
    let a = crear_empresa(&app).await["id"].as_str().unwrap().to_owned();
    assert_eq!(permisos_por_rol(&pool, &a).await, iniciales());
}

#[tokio::test]
async fn pedir_otra_vez_los_roles_base_no_devuelve_un_permiso_quitado_ni_duplica() {
    // Aceptación: 013-R2
    let Some((app, pool)) = app().await else { return };
    let a = crear_empresa(&app).await["id"].as_str().unwrap().to_owned();
    // El Administrador le quitó «marcas:ver» a Gerencia (quitar es borrar su fila).
    let mut tx = plataforma::bd::transaccion_de(&pool, EmpresaId::desde(uuid(&a)))
        .await
        .unwrap();
    sqlx::query("DELETE FROM usuarios.rol_permisos WHERE permiso_codigo = 'marcas:ver' AND rol_id = $1")
        .bind(uuid(&rol(&app, &a, "Gerencia").await))
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let mut esperado = iniciales();
    esperado
        .get_mut("Gerencia")
        .unwrap()
        .retain(|c| c != "marcas:ver");
    // La vuelta de segundo plano pide los roles base de todas las empresas, una y otra vez.
    for _ in 0..2 {
        crm_api::completar_roles_ahora(&pool).await.unwrap();
        assert_eq!(permisos_por_rol(&pool, &a).await, esperado);
    }
}

#[tokio::test]
async fn un_rol_base_que_falta_se_recrea_con_sus_permisos_y_no_se_toca_a_los_demas() {
    // Aceptación: 013-R2
    let Some((app, pool)) = app().await else { return };
    let a = crear_empresa(&app).await["id"].as_str().unwrap().to_owned();
    // Solo el dueño de las tablas puede borrar un rol (crm_app no borra): se simula una empresa a la que le falta uno.
    let dueno = plataforma::bd::conectar(&std::env::var("TEST_DATABASE_URL_MIGRACIONES").unwrap(), 1)
        .await
        .unwrap();
    let mut tx = plataforma::bd::transaccion_de(&dueno, EmpresaId::desde(uuid(&a)))
        .await
        .unwrap();
    for sql in [
        "DELETE FROM usuarios.rol_permisos WHERE rol_id = (SELECT id FROM usuarios.roles WHERE nombre = 'Marketing')",
        "DELETE FROM usuarios.roles WHERE nombre = 'Marketing'",
        "DELETE FROM usuarios.rol_permisos WHERE permiso_codigo = 'roles:ver' AND rol_id = (SELECT id FROM usuarios.roles WHERE nombre = 'Gerencia')",
    ] {
        sqlx::query(sql).execute(&mut *tx).await.unwrap();
    }
    tx.commit().await.unwrap();
    dueno.close().await;
    crm_api::completar_roles_ahora(&pool).await.unwrap();
    let mut esperado = iniciales();
    // Marketing volvió con los suyos; a Gerencia no se le devolvió lo que le faltaba (es lo que el Administrador dejó).
    esperado.get_mut("Gerencia").unwrap().retain(|c| c != "roles:ver");
    assert_eq!(permisos_por_rol(&pool, &a).await, esperado);
}

// ---------------------------------------------------------------------------------------------------------------------
// Rutas de permisos (A5) y reglas de acceso por permiso (A4), con la aplicación completa y tokens de Keycloak de mentira.

use axum::http::{Method, StatusCode};
use comun::pedir_como;
use serde_json::{Value, json};

/// Una empresa con Rosa (Administrador) y Juan (Gerencia). Devuelve el id de la empresa y los tokens de los dos.
async fn empresa_con_rosa_y_juan(app: &Router) -> (String, String, String) {
    let a = crear_empresa(app).await["id"].as_str().unwrap().to_owned();
    let (rosa, juan) = (correo("rosa"), correo("juan"));
    agregar(app, &a, &rosa, "Administrador").await;
    agregar(app, &a, &juan, "Gerencia").await;
    (a, format!("persona:{rosa}"), format!("persona:{juan}"))
}

fn ruta_permisos(empresa: &str, rol_id: &str) -> String {
    format!("/v1/empresas/{empresa}/roles/{rol_id}/permisos")
}

/// El cuerpo de `PUT …/permisos`.
fn cambio(version: i64, permisos: &[&str]) -> Option<Value> {
    Some(json!({"version": version, "permisos": permisos}))
}

/// Juan intenta agregar a una persona nueva: el estado de la respuesta dice si puede manejar personas.
async fn juan_agrega(app: &Router, t: &str, empresa: &str, rol_id: &str) -> StatusCode {
    let alta = json!({"correo": correo("nueva"), "nombre": "Nueva Persona", "rol_id": rol_id});
    let (s, _, _) = pedir_como(
        app,
        Some(t),
        Method::POST,
        &format!("/v1/empresas/{empresa}/usuarios"),
        Some(alta),
    )
    .await;
    s
}

#[tokio::test]
async fn el_catalogo_lo_lee_cualquier_sesion_y_sin_sesion_es_401() {
    // Aceptación: 013-R1
    let Some((app, _)) = app().await else { return };
    let (_, rosa, _) = empresa_con_rosa_y_juan(&app).await;
    let esperados: Vec<&str> = Permiso::TODOS.iter().map(|p| p.codigo()).collect();
    for token in [Some(comun::ADMIN), Some(rosa.as_str())] {
        let (s, cuerpo, _) = pedir_como(&app, token, Method::GET, "/v1/permisos", None).await;
        assert_eq!(s, StatusCode::OK);
        let codigos: Vec<&str> = cuerpo
            .as_array()
            .unwrap()
            .iter()
            .map(|p| p["codigo"].as_str().unwrap())
            .collect();
        assert_eq!(codigos, esperados);
        assert!(
            cuerpo
                .as_array()
                .unwrap()
                .iter()
                .all(|p| !p["descripcion"].as_str().unwrap().is_empty())
        );
    }
    let (s, e, _) = pedir_como(&app, None, Method::GET, "/v1/permisos", None).await;
    assert_eq!(
        (s, e["error"]["codigo"].as_str()),
        (StatusCode::UNAUTHORIZED, Some("no_autenticado"))
    );
    let (s, _, _) = pedir_como(&app, Some("token-falso"), Method::GET, "/v1/permisos", None).await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn el_administrador_le_da_y_le_quita_personas_manejar_a_gerencia_y_juan_lo_nota_al_instante() {
    // Aceptación: 013-R3
    // Aceptación: 013-R4
    let Some((app, _)) = app().await else { return };
    let (a, rosa, juan) = empresa_con_rosa_y_juan(&app).await;
    let gerencia = rol(&app, &a, "Gerencia").await;
    let marketing = rol(&app, &a, "Marketing").await;
    let ruta = ruta_permisos(&a, &gerencia);

    // Gerencia nace solo viendo: Juan no puede agregar personas (403).
    assert_eq!(
        juan_agrega(&app, &juan, &a, &marketing).await,
        StatusCode::FORBIDDEN
    );
    let (s, leido, _) = pedir_como(&app, Some(&rosa), Method::GET, &ruta, None).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(leido["version"], 1);
    assert_eq!(leido["editable"], true);
    assert_eq!(leido["rol"]["nombre"], "Gerencia");

    // Rosa le da personas:manejar (y conserva los de ver, más uno repetido y desordenado): vale en el siguiente pedido.
    let nuevo = [
        "personas:manejar",
        "roles:ver",
        "personas:ver",
        "marcas:ver",
        "personas:manejar",
    ];
    let (s, r, _) = pedir_como(&app, Some(&rosa), Method::PUT, &ruta, cambio(1, &nuevo)).await;
    assert_eq!(s, StatusCode::OK, "{r}");
    assert_eq!(r["version"], 2);
    assert_eq!(
        r["permisos"],
        json!(["personas:ver", "personas:manejar", "roles:ver", "marcas:ver"])
    );
    assert_eq!(
        juan_agrega(&app, &juan, &a, &marketing).await,
        StatusCode::CREATED
    );

    // Se lo quita: Juan vuelve al 403 en el siguiente pedido, sin reiniciar nada ni esperar.
    let (s, r, _) = pedir_como(
        &app,
        Some(&rosa),
        Method::PUT,
        &ruta,
        cambio(2, &["personas:ver", "roles:ver", "marcas:ver"]),
    )
    .await;
    assert_eq!((s, &r["version"]), (StatusCode::OK, &json!(3)));
    assert_eq!(
        juan_agrega(&app, &juan, &a, &marketing).await,
        StatusCode::FORBIDDEN
    );
    // Lo demás de Juan sigue igual: ve las personas.
    let (s, _, _) = pedir_como(
        &app,
        Some(&juan),
        Method::GET,
        &format!("/v1/empresas/{a}/usuarios"),
        None,
    )
    .await;
    assert_eq!(s, StatusCode::OK);
}

#[tokio::test]
async fn quitar_personas_ver_o_roles_ver_corta_esa_lectura_pero_no_el_resto() {
    // Aceptación: 013-R4
    let Some((app, _)) = app().await else { return };
    let (a, rosa, juan) = empresa_con_rosa_y_juan(&app).await;
    let gerencia = rol(&app, &a, "Gerencia").await;
    // Gerencia queda sin permisos.
    let (s, _, _) = pedir_como(
        &app,
        Some(&rosa),
        Method::PUT,
        &ruta_permisos(&a, &gerencia),
        cambio(1, &[]),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    for ruta in [
        format!("/v1/empresas/{a}/usuarios"),
        format!("/v1/empresas/{a}/roles"),
        ruta_permisos(&a, &gerencia),
    ] {
        let (s, e, _) = pedir_como(&app, Some(&juan), Method::GET, &ruta, None).await;
        assert_eq!(
            (s, e["error"]["codigo"].as_str()),
            (StatusCode::FORBIDDEN, Some("sin_permiso")),
            "{ruta}"
        );
    }
    // Sigue siendo miembro activo: su empresa la ve (403 solo en lo que pide un permiso), y el catálogo también.
    let (s, _, _) = pedir_como(&app, Some(&juan), Method::GET, &format!("/v1/empresas/{a}"), None).await;
    assert_eq!(s, StatusCode::OK);
    let (s, _, _) = pedir_como(&app, Some(&juan), Method::GET, "/v1/permisos", None).await;
    assert_eq!(s, StatusCode::OK);
}

#[tokio::test]
async fn los_permisos_del_administrador_no_se_cambian_ni_por_el_ni_por_admin_plataforma() {
    // Aceptación: 013-R3
    let Some((app, pool)) = app().await else { return };
    let (a, rosa, _) = empresa_con_rosa_y_juan(&app).await;
    let administrador = rol(&app, &a, "Administrador").await;
    let ruta = ruta_permisos(&a, &administrador);
    for token in [rosa.as_str(), comun::ADMIN] {
        let (s, e, _) = pedir_como(&app, Some(token), Method::PUT, &ruta, cambio(1, &[])).await;
        assert_eq!(
            (s, e["error"]["codigo"].as_str()),
            (StatusCode::UNPROCESSABLE_ENTITY, Some("rol_protegido"))
        );
    }
    let (s, leido, _) = pedir_como(&app, Some(&rosa), Method::GET, &ruta, None).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(
        (leido["editable"].clone(), leido["version"].clone()),
        (json!(false), json!(1))
    );
    assert_eq!(leido["permisos"].as_array().unwrap().len(), Permiso::TODOS.len());
    // Y en la base no se tocó nada: el Administrador sigue con todos y en la versión 1.
    assert_eq!(
        permisos_por_rol(&pool, &a).await["Administrador"].len(),
        Permiso::TODOS.len()
    );
}

#[tokio::test]
async fn cambiar_permisos_dice_por_que_no_se_pudo() {
    // Aceptación: 013-R3
    let Some((app, _)) = app().await else { return };
    let (a, rosa, juan) = empresa_con_rosa_y_juan(&app).await;
    let otra = crear_empresa(&app).await["id"].as_str().unwrap().to_owned();
    let gerencia = rol(&app, &a, "Gerencia").await;
    let ruta = ruta_permisos(&a, &gerencia);
    let codigo = |v: &Value| v["error"]["codigo"].as_str().map(str::to_owned);

    // Gerencia no maneja roles: 403 (aunque el cuerpo traiga un código inventado).
    let (s, e, _) = pedir_como(&app, Some(&juan), Method::PUT, &ruta, cambio(1, &["inventado:x"])).await;
    assert_eq!(
        (s, codigo(&e)),
        (StatusCode::FORBIDDEN, Some("sin_permiso".into()))
    );
    // Un código fuera del catálogo: 422 en el campo permisos.
    let (s, e, _) = pedir_como(&app, Some(&rosa), Method::PUT, &ruta, cambio(1, &["inventado:x"])).await;
    assert_eq!(
        (s, codigo(&e), e["error"]["campo"].as_str()),
        (
            StatusCode::UNPROCESSABLE_ENTITY,
            Some("dato_invalido".into()),
            Some("permisos")
        )
    );
    // Un campo que no existe, o sin versión: pedido mal formado y no se toca nada.
    let (s, _, _) = pedir_como(
        &app,
        Some(&rosa),
        Method::PUT,
        &ruta,
        Some(json!({"version": 1, "permisos": [], "rol": "x"})),
    )
    .await;
    assert!(
        s.is_client_error() && s != StatusCode::FORBIDDEN && s != StatusCode::NOT_FOUND,
        "{s}"
    );
    let (s, _, _) = pedir_como(
        &app,
        Some(&rosa),
        Method::PUT,
        &ruta,
        Some(json!({"permisos": []})),
    )
    .await;
    assert!(
        s.is_client_error() && s != StatusCode::FORBIDDEN && s != StatusCode::NOT_FOUND,
        "{s}"
    );
    // Versión vieja: 409 conflicto_version.
    let (s, _, _) = pedir_como(&app, Some(&rosa), Method::PUT, &ruta, cambio(1, &["roles:ver"])).await;
    assert_eq!(s, StatusCode::OK);
    let (s, e, _) = pedir_como(&app, Some(&rosa), Method::PUT, &ruta, cambio(1, &["roles:ver"])).await;
    assert_eq!(
        (s, codigo(&e)),
        (StatusCode::CONFLICT, Some("conflicto_version".into()))
    );
    // Un rol que no existe, o de otra empresa: 404.
    let (s, _, _) = pedir_como(
        &app,
        Some(&rosa),
        Method::PUT,
        &ruta_permisos(&a, &Uuid::new_v4().to_string()),
        cambio(1, &[]),
    )
    .await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    let rol_ajeno = rol(&app, &otra, "Gerencia").await;
    let (s, _, _) = pedir_como(
        &app,
        Some(&rosa),
        Method::PUT,
        &ruta_permisos(&a, &rol_ajeno),
        cambio(1, &[]),
    )
    .await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    // Y Rosa no puede tocar los roles de la otra empresa: 404, y el rol de esa empresa no cambió.
    let (s, _, _) = pedir_como(
        &app,
        Some(&rosa),
        Method::PUT,
        &ruta_permisos(&otra, &rol_ajeno),
        cambio(1, &[]),
    )
    .await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    let (_, ajeno, _) = pedir_como(
        &app,
        Some(comun::ADMIN),
        Method::GET,
        &ruta_permisos(&otra, &rol_ajeno),
        None,
    )
    .await;
    assert_eq!(ajeno["version"], 1);
}

#[tokio::test]
async fn dos_cambios_a_la_vez_con_la_misma_version_uno_gana_y_el_otro_es_conflicto() {
    let Some((app, _)) = app().await else { return };
    let (a, rosa, _) = empresa_con_rosa_y_juan(&app).await;
    let gerencia = rol(&app, &a, "Gerencia").await;
    let ruta = ruta_permisos(&a, &gerencia);
    let pedidos = ["marcas:ver", "personas:manejar"].map(|permiso| {
        let (app, rosa, ruta) = (app.clone(), rosa.clone(), ruta.clone());
        tokio::spawn(
            async move { pedir_como(&app, Some(&rosa), Method::PUT, &ruta, cambio(1, &[permiso])).await },
        )
    });
    let mut estados = Vec::new();
    for p in pedidos {
        estados.push(p.await.unwrap().0);
    }
    estados.sort();
    assert_eq!(estados, vec![StatusCode::OK, StatusCode::CONFLICT]);
    // Quedó la versión 2, con los permisos de uno solo de los dos (no una mezcla).
    let (_, leido, _) = pedir_como(&app, Some(&rosa), Method::GET, &ruta, None).await;
    assert_eq!(leido["version"], 2);
    assert_eq!(leido["permisos"].as_array().unwrap().len(), 1);
}

// ---------------------------------------------------------------------------------------------------------------------
// La migración 0005 sobre empresas que ya existían.

/// Una base aparte (creada y borrada por la prueba), migrada hasta la 0004 de usuarios, con dos empresas «viejas» que
/// tienen sus 5 roles base y un rol propio, todos sin permisos. Devuelve, después de aplicar la 0005, los permisos por
/// rol de cada empresa y si la seguridad por fila quedó forzada en las tres tablas.
async fn aplicar_la_0005_a_empresas_viejas(url_dueno: &str) -> (Vec<BTreeMap<String, Vec<String>>>, bool) {
    use sqlx::postgres::{PgConnectOptions, PgPoolOptions};
    use std::str::FromStr;
    let nombre = format!("crm_mig0005_{}", &Uuid::new_v4().simple().to_string()[..12]);
    let general = plataforma::bd::conectar_para_migrar(url_dueno).await.unwrap();
    // El dueño de las tablas puede crear bases (scripts/bd-prueba.sh); sigue sin ser superusuario.
    // El nombre lo genera la prueba (letras y dígitos), no viene de fuera.
    sqlx::query(sqlx::AssertSqlSafe(format!("CREATE DATABASE {nombre}")))
        .execute(&general)
        .await
        .unwrap();
    let opciones = PgConnectOptions::from_str(url_dueno).unwrap().database(&nombre);
    let pool = PgPoolOptions::new()
        .max_connections(2)
        .connect_with(opciones)
        .await
        .unwrap();

    let resultado = async {
        plataforma::bd::migrar(&pool, empresas_outbound::migraciones(), empresas_outbound::ESQUEMA)
            .await
            .unwrap();
        let mut hasta_la_0004 = usuarios_outbound::migraciones();
        hasta_la_0004.create_schema(usuarios_outbound::ESQUEMA);
        hasta_la_0004.dangerous_set_table_name(format!("{}._sqlx_migrations", usuarios_outbound::ESQUEMA));
        hasta_la_0004.run_to(4, &pool).await.unwrap();

        let mut empresas = Vec::new();
        for slug in ["vieja-uno", "vieja-dos"] {
            let id: Uuid = sqlx::query_scalar("INSERT INTO empresas.empresas (nombre, slug) VALUES ($1, $2) RETURNING id")
                .bind("Empresa vieja")
                .bind(slug)
                .fetch_one(&pool)
                .await
                .unwrap();
            let mut tx = plataforma::bd::transaccion_de(&pool, EmpresaId::desde(id)).await.unwrap();
            let base: Vec<String> = iniciales().into_keys().collect();
            sqlx::query("INSERT INTO usuarios.roles (empresa_id, nombre, es_sistema) SELECT $1, n, true FROM unnest($2::text[]) AS n")
                .bind(id)
                .bind(base)
                .execute(&mut *tx)
                .await
                .unwrap();
            sqlx::query("INSERT INTO usuarios.roles (empresa_id, nombre, es_sistema) VALUES ($1, 'Propio', false)")
                .bind(id)
                .execute(&mut *tx)
                .await
                .unwrap();
            tx.commit().await.unwrap();
            empresas.push(id.to_string());
        }
        // Ahora sí, la 0005: la que se prueba.
        plataforma::bd::migrar(&pool, usuarios_outbound::migraciones(), usuarios_outbound::ESQUEMA)
            .await
            .unwrap();
        let mut por_empresa = Vec::new();
        for e in &empresas {
            por_empresa.push(permisos_por_rol(&pool, e).await);
        }
        let forzadas: bool = sqlx::query_scalar(
            "SELECT bool_and(relforcerowsecurity) FROM pg_class
             WHERE oid IN ('usuarios.roles'::regclass, 'usuarios.membresias'::regclass, 'usuarios.rol_permisos'::regclass)",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        (por_empresa, forzadas)
    }
    .await;

    pool.close().await;
    sqlx::query(sqlx::AssertSqlSafe(format!(
        "DROP DATABASE {nombre} WITH (FORCE)"
    )))
    .execute(&general)
    .await
    .unwrap();
    general.close().await;
    resultado
}

#[tokio::test]
async fn la_migracion_0005_da_sus_permisos_iniciales_a_las_empresas_que_ya_existian() {
    // Aceptación: 013-R2
    let Ok(url_dueno) = std::env::var("TEST_DATABASE_URL_MIGRACIONES") else {
        assert!(
            std::env::var("EXIGIR_BD").is_err(),
            "EXIGIR_BD=1 exige la base de prueba"
        );
        return;
    };
    let (por_empresa, forzadas) = aplicar_la_0005_a_empresas_viejas(&url_dueno).await;
    // Los 5 roles base con sus permisos iniciales (escritos a mano en `iniciales`) y el rol propio, sin nada.
    let mut esperado = iniciales();
    esperado.insert("Propio".to_owned(), vec![]);
    assert_eq!(por_empresa, vec![esperado.clone(), esperado]);
    assert!(
        forzadas,
        "la 0005 dejó sin FORCE la seguridad por fila de alguna tabla"
    );
}

#[tokio::test]
async fn un_administrador_sin_permisos_recibe_todos_pero_a_ningun_otro_rol_vacio_se_le_devuelve_nada() {
    // Aceptación: 013-R2
    let Some((app, pool)) = app().await else { return };
    let a = crear_empresa(&app).await["id"].as_str().unwrap().to_owned();
    // Gerencia quedó vacía porque el Administrador así lo quiso; el Administrador quedó vacío como lo dejaría un binario
    // anterior a la 0005 que creó el rol y no los permisos.
    quitar_todos(&pool, &a, &rol(&app, &a, "Gerencia").await).await;
    quitar_todos(&pool, &a, &rol(&app, &a, "Administrador").await).await;
    let mut esperado = iniciales();
    esperado.insert("Gerencia".to_owned(), vec![]);
    // La vuelta de segundo plano repara al Administrador, y repetirla no cambia nada más.
    for _ in 0..2 {
        crm_api::completar_roles_ahora(&pool).await.unwrap();
        assert_eq!(permisos_por_rol(&pool, &a).await, esperado);
    }
}
