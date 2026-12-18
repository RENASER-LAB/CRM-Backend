//! La cola de salida contra PostgreSQL de verdad (spec 017): arrendar con tope y vencimiento, que dos lectores a la vez no reciban el
//! mismo mensaje, confirmar la entrega (solo hacia adelante) y el orden en que se bloquean la salida y el mensaje (para que quien
//! envíe, el equipo que reenvía y quien confirma a la vez no se interbloqueen, 40P01). La lee [`SalidaDeMensajes`] directo, sin ruta
//! HTTP: quien envíe por WhatsApp (todavía no existe) la usará con su empresa y su número. Cada prueba lleva el id de su escenario.
//!
//! Necesitan la base de prueba (`TEST_DATABASE_URL` y `TEST_DATABASE_URL_MIGRACIONES`); sin ella se saltan, salvo con
//! `EXIGIR_BD=1` (lo pone `scripts/verificar.sh`).
#![allow(clippy::unwrap_used)]

mod comun;

use axum::http::{Method, StatusCode};
use comun::chats::{Mundo, externo};
use conversaciones_api::{ConfirmacionDeEntrega, Entrega, ErrorSalida, MensajeParaEnviar, SalidaDeMensajes};
use kernel::{CanalId, EmpresaId, MensajeId};
use serde_json::{Value, json};
use std::time::Duration;
use uuid::Uuid;

/// Cuánto se espera a que un pedido llegue a bloquearse contra el candado que sostiene la prueba.
const ESPERA: Duration = Duration::from_millis(400);

fn empresa(m: &Mundo) -> EmpresaId {
    EmpresaId::desde(Uuid::parse_str(&m.empresa).unwrap())
}

/// Quien envía arrienda de la línea de la prueba hasta `limite` mensajes.
async fn arrendar(m: &Mundo, limite: u16) -> Vec<MensajeParaEnviar> {
    m.mensajeria
        .arrendar(empresa(m), CanalId::desde(m.linea), limite)
        .await
        .unwrap()
}

/// Quien envía confirma ese mensaje de la línea de la prueba con ese estado y, si lo trae, el id de WhatsApp.
async fn confirmar(
    m: &Mundo,
    id: &str,
    estado: Entrega,
    id_externo: Option<&str>,
) -> Result<Entrega, ErrorSalida> {
    m.mensajeria
        .confirmar(
            empresa(m),
            CanalId::desde(m.linea),
            MensajeId::desde(Uuid::parse_str(id).unwrap()),
            ConfirmacionDeEntrega {
                estado,
                id_externo: id_externo.map(str::to_owned),
            },
        )
        .await
}

/// Ana responde un texto en un chat suyo y devuelve el id del mensaje.
async fn enviar(m: &Mundo, chat: &str, texto: &str) -> String {
    let (s, v) = m
        .como(
            &m.ana.0,
            Method::POST,
            &format!("conversaciones/{chat}/mensajes"),
            Some(json!({"contenido": texto})),
        )
        .await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    v["id"].as_str().unwrap().to_owned()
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

#[tokio::test]
async fn la_cola_arrienda_con_tope_no_repite_antes_de_vencer_y_agota_los_arriendos() {
    // Aceptación: 017-A23
    let Some(m) = Mundo::montar().await else { return };
    let chat = m.chat_de(&m.ana.0).await;
    for t in ["uno", "dos"] {
        enviar(&m, &chat, t).await;
    }
    let primero = arrendar(&m, 1).await;
    assert_eq!(primero.len(), 1);
    assert_eq!((primero[0].contenido.as_str(), primero[0].tipo), ("uno", "texto"));
    assert_eq!(primero[0].desde_linea, m.telefono_linea);
    let segundo = arrendar(&m, 10).await;
    assert_eq!(
        segundo.iter().map(|x| x.contenido.as_str()).collect::<Vec<_>>(),
        ["dos"]
    );
    assert!(
        arrendar(&m, 10).await.is_empty(),
        "arrendados: nadie más los recibe"
    );
    // Vence el arriendo: vuelven, el más antiguo primero.
    let vencer = "UPDATE conversaciones.salidas SET arrendada_hasta = now() - interval '1 second' WHERE estado = 'arrendada'";
    m.sql(vencer).await;
    let otra_vez = arrendar(&m, 10).await;
    assert_eq!(
        otra_vez.iter().map(|x| x.contenido.as_str()).collect::<Vec<_>>(),
        ["uno", "dos"]
    );
    // Tras cinco arriendos sin confirmar, queda fallido y ya no sale.
    for _ in 0..3 {
        m.sql(vencer).await;
        assert_eq!(arrendar(&m, 10).await.len(), 2);
    }
    m.sql(vencer).await;
    assert!(arrendar(&m, 10).await.is_empty());
    assert_eq!(
        m.contar("mensajes", "autor_tipo = 'equipo' AND estado_entrega = 'fallido'")
            .await,
        2
    );
    assert_eq!(m.contar("salidas", "estado = 'terminada'").await, 2);
    // Lo que trae un mensaje con plantilla y el lote que se acota.
    assert_eq!(
        arrendar(&m, 0).await.len(),
        0,
        "cero se lleva a uno, y no queda nada"
    );
}

#[tokio::test]
async fn cada_numero_lee_solo_su_cola() {
    // Aceptación: 017-A23
    let Some(m) = Mundo::montar().await else { return };
    let b = m.segundo_numero().await;
    let chat = m.chat_de(&m.ana.0).await;
    enviar(&m, &chat, "de A").await;
    let de_b = m
        .mensajeria
        .arrendar(empresa(&m), CanalId::desde(b.linea), 10)
        .await
        .unwrap();
    assert!(de_b.is_empty(), "el número B no ve lo del A");
    assert_eq!(arrendar(&m, 10).await.len(), 1);
    let otra = Mundo::montar().await.unwrap();
    let ajena = otra
        .mensajeria
        .arrendar(empresa(&otra), CanalId::desde(m.linea), 10)
        .await
        .unwrap();
    assert!(ajena.is_empty(), "una empresa no lee la cola de otra");
}

#[tokio::test]
async fn dos_lectores_a_la_vez_no_reciben_el_mismo_mensaje() {
    // Aceptación: 017-A23
    let Some(m) = Mundo::montar().await else { return };
    let chat = m.chat_de(&m.ana.0).await;
    for i in 0..10 {
        enviar(&m, &chat, &format!("m{i}")).await;
    }
    let lectores: Vec<_> = (0..4)
        .map(|_| {
            let (servicio, e, l) = (m.mensajeria.clone(), empresa(&m), CanalId::desde(m.linea));
            tokio::spawn(async move { servicio.arrendar(e, l, 10).await.unwrap() })
        })
        .collect();
    let mut todos = Vec::new();
    for l in lectores {
        todos.extend(l.await.unwrap().into_iter().map(|x| x.id.valor()));
    }
    let total = todos.len();
    todos.sort();
    todos.dedup();
    assert_eq!((total, todos.len()), (10, 10), "cada mensaje, a un solo lector");
}

#[tokio::test]
async fn confirmar_la_entrega_avanza_nunca_retrocede_y_cierra_la_salida() {
    // Aceptación: 017-A24
    let Some(m) = Mundo::montar().await else { return };
    let chat = m.chat_de(&m.ana.0).await;
    let id = enviar(&m, &chat, "hola").await;
    arrendar(&m, 5).await;
    let wamid = externo();
    assert_eq!(
        confirmar(&m, &id, Entrega::Enviado, Some(&wamid)).await,
        Ok(Entrega::Enviado)
    );
    assert_eq!(
        m.contar(
            "salidas",
            &format!("mensaje_id = '{id}' AND estado = 'terminada'")
        )
        .await,
        1
    );
    assert!(arrendar(&m, 5).await.is_empty(), "confirmado: fuera de la cola");
    for (envia, queda) in [
        (Entrega::Leido, Entrega::Leido),
        (Entrega::Entregado, Entrega::Leido),
        (Entrega::Fallido, Entrega::Leido),
        (Entrega::Enviado, Entrega::Leido),
    ] {
        assert_eq!(confirmar(&m, &id, envia, None).await, Ok(queda), "{envia:?}");
    }
    assert_eq!(
        m.contar(
            "mensajes",
            &format!("id = '{id}' AND estado_entrega = 'leido' AND id_externo = '{wamid}'")
        )
        .await,
        1
    );
    // Un mensaje fallido sale de la cola y queda fallido.
    let otro = enviar(&m, &chat, "chao").await;
    assert_eq!(
        confirmar(&m, &otro, Entrega::Fallido, None).await,
        Ok(Entrega::Fallido)
    );
    assert_eq!(
        m.contar(
            "mensajes",
            &format!("id = '{otro}' AND estado_entrega = 'fallido'")
        )
        .await,
        1
    );
    // Si no avanza, no se toca el id externo; uno repetido en otro mensaje es un conflicto; y lo que no es de la cola no existe.
    assert_eq!(
        confirmar(&m, &otro, Entrega::Fallido, Some(&wamid)).await,
        Ok(Entrega::Fallido)
    );
    let tercero = enviar(&m, &chat, "tres").await;
    assert_eq!(
        confirmar(&m, &tercero, Entrega::Enviado, Some(&wamid)).await,
        Err(ErrorSalida::IdExternoRepetido)
    );
    let (_, v) = m.entrante(&comun::chats::telefono(), &externo(), None).await;
    assert_eq!(
        confirmar(&m, v["mensaje_id"].as_str().unwrap(), Entrega::Enviado, None).await,
        Err(ErrorSalida::MensajeNoExiste),
        "un mensaje del contacto no es de la cola"
    );
    assert_eq!(
        confirmar(&m, &Uuid::new_v4().to_string(), Entrega::Enviado, None).await,
        Err(ErrorSalida::MensajeNoExiste)
    );
    // El id externo roto es un dato inválido.
    assert!(matches!(
        confirmar(&m, &tercero, Entrega::Enviado, Some("con espacio")).await,
        Err(ErrorSalida::DatoInvalido {
            campo: "id_externo",
            ..
        })
    ));
}

#[tokio::test]
async fn una_empresa_suspendida_o_inexistente_no_entrega() {
    // Aceptación: 017-A11
    let Some(m) = Mundo::montar().await else { return };
    let chat = m.chat_de(&m.ana.0).await;
    enviar(&m, &chat, "hola").await;
    let (s, _, _) = comun::pedir(
        &m.app,
        Method::POST,
        &format!("/v1/empresas/{}/suspender", m.empresa),
        None,
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(
        m.mensajeria
            .arrendar(empresa(&m), CanalId::desde(m.linea), 10)
            .await
            .unwrap_err(),
        ErrorSalida::EmpresaSuspendida
    );
    assert_eq!(
        m.mensajeria
            .arrendar(EmpresaId::desde(Uuid::new_v4()), CanalId::desde(m.linea), 10)
            .await
            .unwrap_err(),
        ErrorSalida::EmpresaNoExiste
    );
}

#[tokio::test]
async fn confirmar_bloquea_primero_la_salida_y_despues_el_mensaje() {
    // Aceptación: 017-A48
    let Some(m) = Mundo::montar().await else { return };
    let chat = m.chat_de(&m.ana.0).await;
    let id = enviar(&m, &chat, "hola").await;
    arrendar(&m, 5).await;
    // Alguien tiene la salida de ese mensaje. La confirmación se queda esperándola...
    let mut tx = tx_dueno(&m).await;
    sqlx::query("SELECT 1 FROM conversaciones.salidas WHERE mensaje_id = $1 FOR UPDATE")
        .bind(Uuid::parse_str(&id).unwrap())
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    let (servicio, e, l, mensaje) = (
        m.mensajeria.clone(),
        empresa(&m),
        CanalId::desde(m.linea),
        MensajeId::desde(Uuid::parse_str(&id).unwrap()),
    );
    let tarea = tokio::spawn(async move {
        servicio
            .confirmar(
                e,
                l,
                mensaje,
                ConfirmacionDeEntrega {
                    estado: Entrega::Enviado,
                    id_externo: None,
                },
            )
            .await
    });
    tokio::time::sleep(ESPERA).await;
    assert!(!tarea.is_finished(), "la confirmación espera la salida");
    // ...y mientras espera NO tiene el mensaje: si lo tuviera, quien tiene la salida y quiere el mensaje se interbloquearía con ella.
    assert!(
        !esta_bloqueada(&m, "mensajes", "id", &id).await,
        "confirmar bloqueó el mensaje antes que la salida"
    );
    tx.rollback().await.unwrap();
    assert_eq!(tarea.await.unwrap(), Ok(Entrega::Enviado));
}

#[tokio::test]
async fn arrendar_tiene_la_salida_cuando_espera_el_mensaje() {
    // Aceptación: 017-A48
    let Some(m) = Mundo::montar().await else { return };
    let chat = m.chat_de(&m.ana.0).await;
    let id = enviar(&m, &chat, "hola").await;
    // Un arriendo vencido que agotó sus intentos: arrendar lo da por fallido (toca la salida y después el mensaje).
    agotar(&m, &id).await;
    let mut tx = tx_dueno(&m).await;
    sqlx::query("SELECT 1 FROM conversaciones.mensajes WHERE id = $1 FOR UPDATE")
        .bind(Uuid::parse_str(&id).unwrap())
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    let (servicio, e, l) = (m.mensajeria.clone(), empresa(&m), CanalId::desde(m.linea));
    let tarea = tokio::spawn(async move { servicio.arrendar(e, l, 20).await });
    tokio::time::sleep(ESPERA).await;
    assert!(!tarea.is_finished(), "arrendar espera el mensaje");
    // Quien la espera ya tiene la salida: el orden es salida y después mensaje, el mismo de confirmar y reenviar.
    assert!(
        esta_bloqueada(&m, "salidas", "mensaje_id", &id).await,
        "arrendar no había bloqueado la salida antes de esperar el mensaje"
    );
    tx.rollback().await.unwrap();
    assert!(tarea.await.unwrap().is_ok());
    assert_eq!(
        m.contar("mensajes", &format!("id = '{id}' AND estado_entrega = 'fallido'"))
            .await,
        1
    );
}

/// Simula el vencimiento del último intento de un mensaje de la cola de esta empresa.
async fn agotar(m: &Mundo, id: &str) {
    m.sql(&format!(
        "UPDATE conversaciones.salidas SET estado = 'arrendada', intentos = 5, arrendada_hasta = now() - interval '1 minute' WHERE mensaje_id = '{id}'"
    ))
    .await;
}

/// Mientras otro lector retiene una salida agotada, se cierran las libres y se entrega el siguiente mensaje.
#[tokio::test]
async fn arrendar_salta_la_agotada_bloqueada_y_la_cierra_al_liberarse() {
    // Aceptación: 017-A48
    let Some(m) = Mundo::montar().await else { return };
    let chat = m.chat_de(&m.ana.0).await;
    let ocupada = enviar(&m, &chat, "ocupada").await;
    let libre = enviar(&m, &chat, "libre").await;
    agotar(&m, &ocupada).await;
    agotar(&m, &libre).await;
    let pendiente = enviar(&m, &chat, "pendiente").await;

    let mut tx = tx_dueno(&m).await;
    sqlx::query("SELECT 1 FROM conversaciones.salidas WHERE mensaje_id = $1 FOR UPDATE")
        .bind(Uuid::parse_str(&ocupada).unwrap())
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    let lote = arrendar(&m, 1).await;
    assert_eq!(lote.len(), 1);
    assert_eq!(lote[0].id.valor().to_string(), pendiente);
    assert_eq!(m.contar("salidas", "estado = 'terminada'").await, 1);
    assert_eq!(
        m.contar(
            "mensajes",
            &format!("id = '{libre}' AND estado_entrega = 'fallido'")
        )
        .await,
        1
    );
    tx.rollback().await.unwrap();

    assert!(arrendar(&m, 1).await.is_empty());
    assert_eq!(m.contar("salidas", "estado = 'terminada'").await, 2);
    assert_eq!(
        m.contar(
            "mensajes",
            &format!("id = '{ocupada}' AND estado_entrega = 'fallido'")
        )
        .await,
        1
    );
}

/// Lanza los tres tipos de operación juntos y conserva cuál falló y su error original.
#[tokio::test]
async fn arrendar_confirmar_y_reenviar_a_la_vez_no_se_interbloquean() {
    // Aceptación: 017-A48
    let Some(m) = Mundo::montar().await else { return };
    let chat = m.chat_de(&m.ana.0).await;
    let mut ids = Vec::new();
    for _ in 0..6 {
        let id = enviar(&m, &chat, "hola").await;
        agotar(&m, &id).await;
        ids.push(id);
    }
    for _ in 0..4 {
        let mut tareas = Vec::new();
        for id in &ids {
            let (servicio, e, l) = (m.mensajeria.clone(), empresa(&m), CanalId::desde(m.linea));
            tareas.push(tokio::spawn(async move {
                servicio
                    .arrendar(e, l, 20)
                    .await
                    .map(|_| ())
                    .map_err(|e| ("arrendar", e))
            }));
            let (servicio, e, l, mensaje) = (
                m.mensajeria.clone(),
                empresa(&m),
                CanalId::desde(m.linea),
                MensajeId::desde(Uuid::parse_str(id).unwrap()),
            );
            tareas.push(tokio::spawn(async move {
                servicio
                    .confirmar(
                        e,
                        l,
                        mensaje,
                        ConfirmacionDeEntrega {
                            estado: Entrega::Fallido,
                            id_externo: None,
                        },
                    )
                    .await
                    .map(|_| ())
                    .map_err(|e| ("confirmar", e))
            }));
            let (app, token, ruta) = (
                m.app.clone(),
                m.ana.0.clone(),
                m.ruta(&format!("mensajes/{id}/reenviar")),
            );
            tareas.push(tokio::spawn(async move {
                let (s, _, _) =
                    comun::pedir_como(&app, Some(&token), Method::POST, &ruta, None::<Value>).await;
                assert!(
                    s == StatusCode::OK || s == StatusCode::CONFLICT,
                    "reenviar devolvió {s}"
                );
                Ok(())
            }));
        }
        for t in tareas {
            t.await.unwrap().unwrap();
        }
        for id in &ids {
            agotar(&m, id).await;
        }
    }
}
