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
        "INSERT INTO usuarios.permisos (codigo, descripcion) VALUES ('chats:ver', 'Ver chats')",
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
        "INSERT INTO usuarios.rol_permisos (empresa_id, rol_id, permiso_codigo) VALUES ($1, $2, 'chats:ver')",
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

/// Lo que debe tener cada rol base al nacer (spec 013, plan de la pieza A y decisión del dueño sobre publicaciones),
/// escrito a mano: no se calcula con el mismo código que se prueba.
fn iniciales() -> BTreeMap<String, Vec<String>> {
    let ver = ["marcas:ver", "personas:ver", "roles:ver"];
    let con_publicaciones = [&ver[..], &["publicaciones:pedir", "publicaciones:ver"]].concat();
    let todos = [
        "auditoria:ver",
        "invitaciones:manejar",
        "marcas:manejar",
        "marcas:ver",
        "personas:manejar",
        "personas:ver",
        "publicaciones:pedir",
        "publicaciones:ver",
        "roles:manejar",
        "roles:ver",
    ];
    let de = |codigos: &[&str]| {
        let mut v: Vec<String> = codigos.iter().map(|c| (*c).to_owned()).collect();
        v.sort();
        v
    };
    BTreeMap::from([
        ("Administrador".to_owned(), de(&todos)),
        ("Atención al cliente".to_owned(), de(&ver)),
        ("Coordinación de marketing".to_owned(), de(&con_publicaciones)),
        ("Gerencia".to_owned(), de(&con_publicaciones)),
        ("Marketing".to_owned(), de(&con_publicaciones)),
    ])
}

#[tokio::test]
async fn una_empresa_nueva_nace_con_sus_5_roles_y_sus_permisos_iniciales() {
    // Aceptación: 013-R2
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
