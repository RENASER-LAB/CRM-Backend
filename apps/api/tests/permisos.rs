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
    dar(&pool, &a, &gerencia, "personas:ver").await;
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
    let (gerencia_a, gerencia_b) = (rol(&app, &a, "Gerencia").await, rol(&app, &b, "Gerencia").await);
    dar(&pool, &a, &gerencia_a, "personas:manejar").await;
    dar(&pool, &b, &gerencia_b, "roles:manejar").await;
    let cuenta = "SELECT count(*) FROM usuarios.rol_permisos WHERE permiso_codigo IN ('personas:manejar', 'roles:manejar')";

    // Con la empresa A fijada se ve solo lo de A.
    let mut tx = plataforma::bd::transaccion_de(&pool, EmpresaId::desde(uuid(&a)))
        .await
        .unwrap();
    let vistos: Vec<(Uuid, String)> =
        sqlx::query_as("SELECT empresa_id, permiso_codigo FROM usuarios.rol_permisos WHERE permiso_codigo IN ('personas:manejar', 'roles:manejar')")
            .fetch_all(&mut *tx)
            .await
            .unwrap();
    assert_eq!(vistos, vec![(uuid(&a), "personas:manejar".to_owned())]);
    // Escribir en nombre de la empresa B desde la A: la política lo rechaza.
    let ajeno = sqlx::query(
        "INSERT INTO usuarios.rol_permisos (empresa_id, rol_id, permiso_codigo) VALUES ($1, $2, 'marcas:ver')",
    )
    .bind(uuid(&b))
    .bind(uuid(&gerencia_b))
    .execute(&mut *tx)
    .await;
    assert_eq!(codigo(ajeno), Some("42501".into()));
    tx.rollback().await.unwrap();

    // Sin empresa fijada, nada.
    let sin_empresa: i64 = sqlx::query_scalar(cuenta).fetch_one(&pool).await.unwrap();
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
