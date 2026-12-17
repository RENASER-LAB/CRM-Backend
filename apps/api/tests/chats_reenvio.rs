//! El reenvío de un mensaje fallido contra PostgreSQL de verdad (spec 017): el orden en que se bloquean la salida y el mensaje (para
//! que quien envíe los mensajes, cuando exista, y el equipo a la vez no se interbloqueen, 40P01) y lo que el reenvío vuelve a
//! comprobar en la base. Todavía nadie envía: el mensaje queda `fallido` por SQL, como lo dejaría quien envía. Cada prueba lleva el id
//! de su escenario (`017-A#`).
//!
//! Necesitan la base de prueba (`TEST_DATABASE_URL` y `TEST_DATABASE_URL_MIGRACIONES`); sin ella se saltan, salvo con
//! `EXIGIR_BD=1` (lo pone `scripts/verificar.sh`).
#![allow(clippy::unwrap_used)]

mod comun;

use axum::http::{Method, StatusCode};
use comun::chats::Mundo;
use conversaciones_application::ports::outbound::{ErrorGuardar, GuardarReenvio};
use conversaciones_outbound::EscrituraChatsPg;
use kernel::{Autor, EmpresaId, MensajeId, UsuarioId};
use serde_json::{Value, json};
use std::time::Duration;
use uuid::Uuid;

/// Cuánto se espera a que un pedido llegue a bloquearse contra el candado que sostiene la prueba.
const ESPERA: Duration = Duration::from_millis(400);

fn empresa(m: &Mundo) -> EmpresaId {
    EmpresaId::desde(Uuid::parse_str(&m.empresa).unwrap())
}

/// Ana responde un texto en un chat suyo y devuelve el id del mensaje.
async fn enviar(m: &Mundo, chat: &str) -> String {
    let (s, v) = m
        .como(
            &m.ana.0,
            Method::POST,
            &format!("conversaciones/{chat}/mensajes"),
            Some(json!({"contenido": "hola"})),
        )
        .await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    v["id"].as_str().unwrap().to_owned()
}

/// Deja el mensaje `fallido` y su salida `terminada`, como lo dejaría quien envía (todavía no existe): lo escribe el dueño de las tablas.
async fn dejar_fallido(m: &Mundo, id: &str) {
    m.sql(&format!(
        "UPDATE conversaciones.mensajes SET estado_entrega = 'fallido' WHERE id = '{id}';
         UPDATE conversaciones.salidas SET estado = 'terminada' WHERE mensaje_id = '{id}'"
    ))
    .await;
}

/// Una transacción del dueño de las tablas fijada a la empresa, que la prueba usa para sostener un candado o para mirar si otro lo
/// tiene.
async fn tx_dueno(m: &Mundo) -> sqlx::Transaction<'static, sqlx::Postgres> {
    plataforma::bd::transaccion_de(&m.dueno, empresa(m))
        .await
        .unwrap()
}

/// Si la fila de esa tabla está bloqueada por otra transacción: intenta bloquearla sin esperar (`NOWAIT`, 55P03 si está tomada).
async fn esta_bloqueada(m: &Mundo, tabla: &str, columna: &str, id: &str) -> bool {
    let mut tx = tx_dueno(m).await;
    let r = sqlx::query(sqlx::AssertSqlSafe(format!(
        "SELECT 1 FROM conversaciones.{tabla} WHERE {columna} = '{id}' FOR UPDATE NOWAIT"
    )))
    .fetch_one(&mut *tx)
    .await;
    tx.rollback().await.unwrap();
    let tomada = matches!(&r, Err(sqlx::Error::Database(d)) if d.code().as_deref() == Some("55P03"));
    // Cualquier otro error (distinto de «candado tomado») es un fallo de la prueba.
    assert!(r.is_ok() || tomada, "error inesperado: {r:?}");
    tomada
}

/// Lanza un pedido en otra tarea (no bloquea a la prueba mientras espera un candado).
fn lanzar(
    m: &Mundo,
    token: &str,
    metodo: Method,
    ruta: String,
    cuerpo: Option<Value>,
) -> tokio::task::JoinHandle<(StatusCode, Value, Option<String>)> {
    let (app, token) = (m.app.clone(), token.to_owned());
    tokio::spawn(async move { comun::pedir_como(&app, Some(&token), metodo, &ruta, cuerpo).await })
}

#[tokio::test]
async fn reenviar_bloquea_primero_la_salida_y_despues_el_mensaje() {
    // Aceptación: 017-A48
    let Some(m) = Mundo::montar().await else { return };
    let chat = m.chat_de(&m.ana.0).await;
    let id = enviar(&m, &chat).await;
    dejar_fallido(&m, &id).await;
    let mut tx = tx_dueno(&m).await;
    sqlx::query("SELECT 1 FROM conversaciones.salidas WHERE mensaje_id = $1 FOR UPDATE")
        .bind(Uuid::parse_str(&id).unwrap())
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    let tarea = lanzar(
        &m,
        &m.ana.0,
        Method::POST,
        m.ruta(&format!("mensajes/{id}/reenviar")),
        None,
    );
    tokio::time::sleep(ESPERA).await;
    assert!(!tarea.is_finished(), "el reenvío espera la salida");
    assert!(
        !esta_bloqueada(&m, "mensajes", "id", &id).await,
        "reenviar bloqueó el mensaje antes que la salida"
    );
    tx.rollback().await.unwrap();
    let (s, v, _) = tarea.await.unwrap();
    assert_eq!(s, StatusCode::OK, "{v}");
}

#[tokio::test]
async fn reenviar_vuelve_a_comprobar_en_la_base_el_chat_y_la_plantilla() {
    // Aceptación: 017-A41, 017-A45, 017-A49
    let Some(m) = Mundo::montar().await else { return };
    let almacen = EscrituraChatsPg::nuevo(m.pool.clone());
    let reenviar = |persona: Uuid, mensaje: &str| {
        let (almacen, mensaje, e) = (almacen.clone(), Uuid::parse_str(mensaje).unwrap(), empresa(&m));
        async move {
            almacen
                .guardar_reenvio(
                    &Autor::sistema(),
                    e,
                    UsuarioId::desde(persona),
                    MensajeId::desde(mensaje),
                )
                .await
        }
    };
    let estado = |id: String| {
        let m = &m;
        async move {
            m.contar("mensajes", &format!("id = '{id}' AND estado_entrega = 'fallido'"))
                .await
        }
    };
    // Un texto fallido de Ana: Luis no lo reenvía aunque el pedido llegue a la base.
    let chat = m.chat_de(&m.ana.0).await;
    let texto = enviar(&m, &chat).await;
    dejar_fallido(&m, &texto).await;
    assert_eq!(
        reenviar(m.luis.1, &texto).await,
        Err(ErrorGuardar::ConflictoVersion)
    );
    assert_eq!(estado(texto.clone()).await, 1, "sigue fallido: nadie lo reenvió");
    // El chat dejó de ser de Ana (se lo pasó a Luis entre la lectura y el guardado): ella tampoco.
    let (s, v) = m
        .como(
            &m.ana.0,
            Method::POST,
            &format!("conversaciones/{chat}/pasar"),
            Some(json!({"a": m.luis.1, "nota": "te lo paso"})),
        )
        .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(
        reenviar(m.ana.1, &texto).await,
        Err(ErrorGuardar::ConflictoVersion)
    );
    assert_eq!(estado(texto.clone()).await, 1);
    // Una plantilla fallida en otro chat de Ana: si la editan (vuelve a pendiente), ya no se reenvía, ni por la API (422) ni en la base.
    let chat = m.chat_de(&m.ana.0).await;
    let (s, v) = m
        .como(
            &m.ana.0,
            Method::POST,
            &format!("conversaciones/{chat}/mensajes"),
            Some(json!({"plantilla_id": m.plantilla})),
        )
        .await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    let con_plantilla = v["id"].as_str().unwrap().to_owned();
    dejar_fallido(&m, &con_plantilla).await;
    m.sql(&format!(
        "UPDATE conversaciones.plantillas SET estado_meta = 'pendiente' WHERE id = '{}'",
        m.plantilla
    ))
    .await;
    let ruta = format!("mensajes/{con_plantilla}/reenviar");
    let (s, v) = m.como(&m.ana.0, Method::POST, &ruta, None).await;
    assert_eq!(
        (s, v["error"]["codigo"].as_str()),
        (StatusCode::UNPROCESSABLE_ENTITY, Some("plantilla_no_disponible")),
        "{v}"
    );
    assert_eq!(
        reenviar(m.ana.1, &con_plantilla).await,
        Err(ErrorGuardar::ConflictoVersion)
    );
    assert_eq!(estado(con_plantilla.clone()).await, 1, "sigue fallido");
    // Aprobada otra vez, se reenvía.
    m.sql(&format!(
        "UPDATE conversaciones.plantillas SET estado_meta = 'aprobada' WHERE id = '{}'",
        m.plantilla
    ))
    .await;
    let (s, v) = m.como(&m.ana.0, Method::POST, &ruta, None).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(estado(con_plantilla).await, 0);
}
