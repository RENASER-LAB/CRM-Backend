//! Un binario nuevo no debe borrar ni mostrar los permisos de una fase más nueva (spec 013, pieza A): si la base ya tiene
//! un permiso que este código no conoce (`reportes:exportar`), el PUT de un rol no lo quita y las lecturas lo ignoran.
//!
//! Va en su propio binario porque agrega una fila al catálogo global `usuarios.permisos`, y la prueba que compara el
//! catálogo con el enum (`permisos.rs`) no debe verla; cargo corre un binario de pruebas a la vez.
//!
//! Necesita la base de prueba (`TEST_DATABASE_URL` y `TEST_DATABASE_URL_MIGRACIONES`); sin ella se salta, salvo con
//! `EXIGIR_BD=1`.
#![allow(clippy::unwrap_used)]

mod comun;

use axum::http::{Method, StatusCode};
use comun::{agregar, app_con, correo, crear_empresa, pedir_como, rol};
use kernel::EmpresaId;
use serde_json::json;
use sqlx::PgPool;
use uuid::Uuid;

/// El permiso «de una fase más nueva», que este código no conoce.
const FUTURO: &str = "reportes:exportar";

/// Agrega el permiso futuro al catálogo, como lo haría la migración de esa fase (el dueño de las tablas). Si una corrida
/// anterior lo dejó, no pasa nada.
async fn poner_en_el_catalogo(dueno: &PgPool) {
    sqlx::query(
        "INSERT INTO usuarios.permisos (codigo, descripcion) VALUES ($1, 'Exportar reportes') ON CONFLICT DO NOTHING",
    )
    .bind(FUTURO)
    .execute(dueno)
    .await
    .unwrap();
}

/// Lo deja todo como estaba: quita el permiso futuro de la empresa (con su seguridad por fila fijada) y del catálogo.
async fn quitar_del_catalogo(dueno: &PgPool, empresa: Uuid) {
    let mut tx = plataforma::bd::transaccion_de(dueno, EmpresaId::desde(empresa))
        .await
        .unwrap();
    sqlx::query("DELETE FROM usuarios.rol_permisos WHERE permiso_codigo = $1")
        .bind(FUTURO)
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    sqlx::query("DELETE FROM usuarios.permisos WHERE codigo = $1")
        .bind(FUTURO)
        .execute(dueno)
        .await
        .unwrap();
}

#[tokio::test]
async fn un_put_no_borra_un_permiso_de_una_fase_mas_nueva_y_las_lecturas_lo_ignoran() {
    let Some((app, pool)) = app_con(comun::keycloak().await).await else {
        return;
    };
    let dueno = plataforma::bd::conectar(&std::env::var("TEST_DATABASE_URL_MIGRACIONES").unwrap(), 1)
        .await
        .unwrap();
    poner_en_el_catalogo(&dueno).await;

    let a = crear_empresa(&app).await["id"].as_str().unwrap().to_owned();
    let (rosa, juan) = (correo("rosa"), correo("juan"));
    agregar(&app, &a, &rosa, "Administrador").await;
    agregar(&app, &a, &juan, "Gerencia").await;
    let (rosa, juan) = (format!("persona:{rosa}"), format!("persona:{juan}"));
    let gerencia = rol(&app, &a, "Gerencia").await;
    let ruta = format!("/v1/empresas/{a}/roles/{gerencia}/permisos");
    // La fase nueva le dio `reportes:exportar` a Gerencia.
    let mut tx = plataforma::bd::transaccion_de(&dueno, EmpresaId::desde(Uuid::parse_str(&a).unwrap()))
        .await
        .unwrap();
    sqlx::query("INSERT INTO usuarios.rol_permisos (empresa_id, rol_id, permiso_codigo) VALUES ($1, $2, $3)")
        .bind(Uuid::parse_str(&a).unwrap())
        .bind(Uuid::parse_str(&gerencia).unwrap())
        .bind(FUTURO)
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();

    // Lo lee: el código desconocido no sale, y no tumba la lectura ni el inicio de sesión de Juan.
    let (s, leido, _) = pedir_como(&app, Some(&rosa), Method::GET, &ruta, None).await;
    assert_eq!(s, StatusCode::OK);
    assert!(!leido["permisos"].to_string().contains(FUTURO), "{leido}");
    let (s, _, _) = pedir_como(
        &app,
        Some(&juan),
        Method::GET,
        &format!("/v1/empresas/{a}/usuarios"),
        None,
    )
    .await;
    assert_eq!(s, StatusCode::OK);

    // Rosa deja a Gerencia sin permisos conocidos: el PUT no se lleva `reportes:exportar`.
    let (s, r, _) = pedir_como(
        &app,
        Some(&rosa),
        Method::PUT,
        &ruta,
        Some(json!({"version": 1, "permisos": []})),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{r}");
    assert_eq!(r["permisos"], json!([]));
    let mut tx = plataforma::bd::transaccion_de(&dueno, EmpresaId::desde(Uuid::parse_str(&a).unwrap()))
        .await
        .unwrap();
    let quedan: Vec<String> = sqlx::query_scalar(
        "SELECT permiso_codigo FROM usuarios.rol_permisos WHERE rol_id = $1 ORDER BY permiso_codigo",
    )
    .bind(Uuid::parse_str(&gerencia).unwrap())
    .fetch_all(&mut *tx)
    .await
    .unwrap();
    tx.rollback().await.unwrap();

    // Se deja todo como estaba antes de comprobar, para que un fallo no deje el permiso futuro en el catálogo.
    quitar_del_catalogo(&dueno, Uuid::parse_str(&a).unwrap()).await;
    dueno.close().await;
    drop(pool);
    assert_eq!(quedan, vec![FUTURO.to_owned()]);
}
