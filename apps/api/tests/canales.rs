//! Canales de redes (spec 026) contra PostgreSQL de verdad: el Administrador lista, crea y edita los canales de Facebook,
//! Instagram y TikTok, y la API pública `ConsultaCanales` los lee para otros módulos. Cada prueba lleva el id de su escenario
//! (`026-A#`).
//!
//! Necesitan la base de prueba (`TEST_DATABASE_URL` y `TEST_DATABASE_URL_MIGRACIONES`); sin ella se saltan, salvo con
//! `EXIGIR_BD=1` (lo pone `scripts/verificar.sh`).
#![allow(clippy::unwrap_used)]

mod comun;

use axum::http::{Method, StatusCode};
use comun::chats::{Mundo, telefono};
use serde_json::json;
use uuid::Uuid;

#[tokio::test]
async fn la_marca_de_la_linea_es_la_de_su_canal() {
    // Aceptación: 026-A1
    let Some(m) = Mundo::montar().await else { return };
    let (s, v) = m
        .como(
            &m.admin.0,
            Method::POST,
            "lineas",
            Some(json!({"nombre": "Escuela", "telefono": telefono(), "marca_id": m.marca})),
        )
        .await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    let linea = v["id"].as_str().unwrap().to_owned();
    let marca_del_canal = format!("SELECT marca_id FROM conversaciones.canales WHERE id = '{linea}'");
    assert_eq!(m.escalar::<Option<Uuid>>(&marca_del_canal).await, Some(m.marca));
    // Al quitar la marca de la línea, el canal la pierde en la misma transacción.
    let (s, v) = m
        .como(
            &m.admin.0,
            Method::PATCH,
            &format!("lineas/{linea}"),
            Some(json!({"version": 1, "marca_id": null})),
        )
        .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(m.escalar::<Option<Uuid>>(&marca_del_canal).await, None);
    // Una marca que no es de la empresa no pasa: 422 con su campo, y ni la línea ni el canal cambian.
    let (s, v) = m
        .como(
            &m.admin.0,
            Method::PATCH,
            &format!("lineas/{linea}"),
            Some(json!({"version": 2, "marca_id": Uuid::new_v4()})),
        )
        .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{v}");
    assert_eq!(v["error"]["campo"], "marca_id");
    assert_eq!(m.escalar::<Option<Uuid>>(&marca_del_canal).await, None);
    assert_eq!(
        m.escalar::<i32>(&format!(
            "SELECT version FROM conversaciones.lineas_whatsapp WHERE canal_id = '{linea}'"
        ))
        .await,
        2
    );
}
