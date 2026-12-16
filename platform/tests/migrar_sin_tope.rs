//! La conexión de migrar no lleva el tope de 5 s por sentencia que sí lleva la de la app (issue #18). Necesita la base de
//! prueba (`TEST_DATABASE_URL` y `TEST_DATABASE_URL_MIGRACIONES`); sin ella se salta, salvo con `EXIGIR_BD=1`.
#![allow(clippy::unwrap_used)]

use plataforma::bd;

/// Segundos que duerme la sentencia de prueba: más que el tope de la app (5 s) y mucho menos que el de migrar (5 min).
const SENTENCIA_LENTA: &str = "SELECT pg_sleep(6)";

/// Las dos URL de la base de prueba (app y dueño); `None` si no hay base y no se exige (`EXIGIR_BD=1`).
fn urls() -> Option<(String, String)> {
    let (Ok(app), Ok(dueno)) = (
        std::env::var("TEST_DATABASE_URL"),
        std::env::var("TEST_DATABASE_URL_MIGRACIONES"),
    ) else {
        assert!(
            std::env::var("EXIGIR_BD").is_err(),
            "faltan las URL de la base de prueba y EXIGIR_BD=1 las exige"
        );
        eprintln!("sin la base de prueba: se salta la prueba de integración");
        return None;
    };
    Some((app, dueno))
}

// Seguridad: la app sigue con su tope por sentencia, así una consulta lenta no deja conexiones tomadas.
#[tokio::test]
async fn una_sentencia_de_mas_de_5_s_con_la_conexion_de_la_app_se_corta() {
    let Some((app, _)) = urls() else { return };
    let pool = bd::conectar(&app, 1).await.unwrap();
    let error = sqlx::query(SENTENCIA_LENTA).execute(&pool).await.unwrap_err();
    let codigo = error
        .as_database_error()
        .and_then(|e| e.code().map(|c| c.into_owned()));
    assert_eq!(codigo.as_deref(), Some("57014"), "{error}");
}

#[tokio::test]
async fn una_sentencia_de_mas_de_5_s_con_la_conexion_de_migrar_no_se_corta() {
    let Some((_, dueno)) = urls() else { return };
    let pool = bd::conectar_para_migrar(&dueno).await.unwrap();
    sqlx::query(SENTENCIA_LENTA).execute(&pool).await.unwrap();
}
