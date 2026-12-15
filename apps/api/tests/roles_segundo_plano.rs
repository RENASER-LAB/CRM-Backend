//! Una empresa sin roles base queda completada por el trabajo en segundo plano, sin reiniciar y con el pool de la app
//! (`crm_app`). Va en su propio archivo (su propio proceso) para que ninguna otra prueba migre a la vez: migrar también
//! completa los roles, y entonces no se sabría quién los completó.
#![allow(clippy::unwrap_used)]

mod comun;

use axum::http::{Method, StatusCode};
use comun::{app_con, pedir, slug};
use std::time::Duration;
use tokio::sync::watch;
use uuid::Uuid;

/// Los nombres de los roles de la empresa, los que devuelve `GET …/roles`.
async fn roles_de(app: &axum::Router, empresa: &str) -> Vec<String> {
    let (estado, roles, _) = pedir(app, Method::GET, &format!("/v1/empresas/{empresa}/roles"), None).await;
    assert_eq!(estado, StatusCode::OK);
    roles
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["nombre"].as_str().unwrap().to_owned())
        .collect()
}

#[tokio::test]
async fn el_trabajo_completa_los_roles_de_una_empresa_sin_reiniciar() {
    let keycloak = comun::keycloak().await;
    let Some((app, pool)) = app_con(keycloak).await else {
        return;
    };
    // Una empresa que se creó y a la que no le llegaron los roles (creada directo, con el dueño de las tablas).
    let dueno = plataforma::bd::conectar(&std::env::var("TEST_DATABASE_URL_MIGRACIONES").unwrap(), 1)
        .await
        .unwrap();
    let sin_roles: Uuid = sqlx::query_scalar(
        "INSERT INTO empresas.empresas (nombre, slug, zona_horaria) VALUES ('Sin roles', $1, 'America/Lima') RETURNING id",
    )
    .bind(slug())
    .fetch_one(&dueno)
    .await
    .unwrap();
    dueno.close().await;
    let sin_roles = sin_roles.to_string();
    assert!(
        roles_de(&app, &sin_roles).await.is_empty(),
        "GET roles solo lee: no los crea"
    );

    // El trabajo, con un intervalo corto, la completa con el pool de la app.
    let (avisar, aviso) = watch::channel(false);
    let tarea = crm_api::completar_roles_cada(pool.clone(), Duration::from_millis(100), aviso);
    let completos = tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            let nombres = roles_de(&app, &sin_roles).await;
            if nombres.len() == 5 {
                break nombres;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .expect("el trabajo no completó los roles a tiempo");
    // Son los mismos que los de una empresa recién creada.
    let nueva = comun::crear_empresa(&app).await["id"]
        .as_str()
        .unwrap()
        .to_owned();
    assert_eq!(completos, roles_de(&app, &nueva).await);

    // Se apaga con el aviso y sin dejar la tarea colgada.
    avisar.send(true).unwrap();
    tokio::time::timeout(Duration::from_secs(5), tarea)
        .await
        .unwrap()
        .unwrap();
    // Repetir nada: sigue habiendo 5, no 10.
    assert_eq!(roles_de(&app, &sin_roles).await.len(), 5);
    la_app_solo_puede_pedir_que_se_completen_los_roles_base_nada_mas(&pool).await;
}

/// La app (`crm_app`) ejecuta la función y no gana ninguna otra puerta a los roles.
async fn la_app_solo_puede_pedir_que_se_completen_los_roles_base_nada_mas(pool: &sqlx::PgPool) {
    // crm_app ejecuta la función y no tiene ninguna otra puerta a los roles de las empresas: sin empresa fijada no ve ni
    // escribe nada en `usuarios.roles` (la seguridad por fila vale para ella).
    assert!(usuarios_outbound::completar_roles_base(pool).await.is_ok());
    let escribir = sqlx::query(
        "INSERT INTO usuarios.roles (empresa_id, nombre, es_sistema) SELECT id, 'Intruso', false FROM empresas.empresas LIMIT 1",
    )
    .execute(pool)
    .await;
    assert!(escribir.is_err() || escribir.unwrap().rows_affected() == 0);
    let intruso: i64 = sqlx::query_scalar("SELECT count(*) FROM usuarios.roles WHERE nombre = 'Intruso'")
        .fetch_one(pool)
        .await
        .unwrap();
    assert_eq!(intruso, 0);
}
