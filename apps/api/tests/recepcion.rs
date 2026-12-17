//! La recepción de mensajes de los contactos (spec 017) contra PostgreSQL de verdad. No hay ruta HTTP: la usará la conexión con
//! WhatsApp, y aquí se llama al caso de uso [`RecibirMensajes`] directo. Mensajes idempotentes, un solo chat abierto por contacto y
//! número, todo chat nuevo `esperando` y la auditoría como `sistema`. Cada prueba lleva el id de su escenario (`017-A#`).
//!
//! Necesitan la base de prueba; sin ella se saltan, salvo con `EXIGIR_BD=1`.
#![allow(clippy::unwrap_used)]

mod comun;

use axum::http::{Method, StatusCode};
use comun::chats::{Mundo, externo, telefono};
use conversaciones_application::{ErrorChats, RecibirMensajes};
use serde_json::json;
use uuid::Uuid;

#[tokio::test]
async fn un_mensaje_entrante_crea_el_contacto_el_chat_y_el_mensaje_una_sola_vez() {
    // Aceptación: 017-A19
    let Some(m) = Mundo::montar().await else { return };
    let (tel, id) = (telefono(), externo());
    let (s, v) = m.entrante(&tel, &id, None).await;
    assert_eq!(
        (s, v["chat_nuevo"].as_bool(), v["duplicado"].as_bool()),
        (StatusCode::CREATED, Some(true), Some(false)),
        "{v}"
    );
    let (chat, mensaje) = (
        v["conversacion_id"].as_str().unwrap().to_owned(),
        v["mensaje_id"].as_str().unwrap().to_owned(),
    );
    assert_eq!(
        m.contar(
            "conversaciones",
            &format!("id = '{chat}' AND estado = 'esperando' AND contacto_telefono = '{tel}'")
        )
        .await,
        1,
        "todo chat nuevo nace esperando a una persona"
    );
    let contactos: i64 = m
        .escalar(&format!(
            "SELECT count(*) FROM contactos.contacto_identidades WHERE valor = '{tel}'"
        ))
        .await;
    assert_eq!(contactos, 1);
    // El mismo mensaje otra vez: lo mismo, sin duplicar nada.
    let (s, v) = m.entrante(&tel, &id, None).await;
    assert_eq!((s, v["duplicado"].as_bool()), (StatusCode::OK, Some(true)));
    assert_eq!(
        (v["conversacion_id"].as_str(), v["mensaje_id"].as_str()),
        (Some(chat.as_str()), Some(mensaje.as_str()))
    );
    assert_eq!(
        (
            m.contar("mensajes", "true").await,
            m.contar("conversaciones", "true").await
        ),
        (1, 1)
    );
    // Otro mensaje de la misma persona va al mismo chat.
    let (_, v) = m.entrante(&tel, &externo(), None).await;
    assert_eq!(
        (v["conversacion_id"].as_str(), v["chat_nuevo"].as_bool()),
        (Some(chat.as_str()), Some(false))
    );
    // Seguridad: un número que no existe, uno de OTRA empresa y un canal de otra red (Facebook) no reciben nada, y tampoco se crea el contacto.
    let otra = Mundo::montar().await.unwrap();
    let facebook = Uuid::new_v4();
    m.sql(&format!(
        "INSERT INTO conversaciones.canales (id, empresa_id, plataforma, nombre, id_externo) VALUES ('{facebook}', '{}', 'facebook', 'Página', 'fb-{facebook}')",
        m.empresa
    ))
    .await;
    for (caso, linea) in [
        ("no existe", Uuid::new_v4()),
        ("es de otra empresa", otra.linea),
        ("es de Facebook", facebook),
    ] {
        let nuevo = telefono();
        let e = m.recibir_en(linea, &nuevo, &externo(), None).await.unwrap_err();
        assert_eq!(e, ErrorChats::LineaNoExiste, "{caso}");
        let contactos: i64 = m
            .escalar(&format!(
                "SELECT count(*) FROM contactos.contacto_identidades WHERE valor = '{nuevo}'"
            ))
            .await;
        assert_eq!(contactos, 0, "{caso}: no se creó el contacto");
    }
    assert_eq!(m.contar("mensajes", "true").await, 2, "no se guardó nada más");
}

#[tokio::test]
async fn el_id_externo_es_por_numero_y_el_mismo_contacto_en_dos_numeros_son_dos_chats() {
    // Aceptación: 017-A37
    let Some(m) = Mundo::montar().await else { return };
    let b = m.segundo_numero().await;
    let (tel, id) = (telefono(), externo());
    let en_a = m.recibir_en(m.linea, &tel, &id, None).await.unwrap();
    // El id de WhatsApp es único por número: el mismo id en el B es otro mensaje (y otro chat); en el A, un duplicado.
    let en_b = m.recibir_en(b.linea, &tel, &id, None).await.unwrap();
    assert_eq!((en_b.duplicado, en_b.chat_nuevo), (false, true));
    assert_ne!(
        (en_a.conversacion, en_a.mensaje),
        (en_b.conversacion, en_b.mensaje)
    );
    let otra_vez = m.recibir_en(m.linea, &tel, &id, None).await.unwrap();
    assert_eq!((otra_vez.duplicado, otra_vez.mensaje), (true, en_a.mensaje));
    assert_eq!(
        m.contar("conversaciones", &format!("contacto_telefono = '{tel}'"))
            .await,
        2
    );
}

#[tokio::test]
async fn ocho_pedidos_iguales_a_la_vez_dejan_un_solo_mensaje_chat_y_contacto() {
    // Aceptación: 017-A19
    let Some(m) = Mundo::montar().await else { return };
    let (tel, id) = (telefono(), externo());
    let m = std::sync::Arc::new(m);
    let tareas: Vec<_> = (0..8)
        .map(|_| {
            let (m, tel, id) = (m.clone(), tel.clone(), id.clone());
            tokio::spawn(async move { m.entrante(&tel, &id, None).await })
        })
        .collect();
    let mut creados = 0;
    for t in tareas {
        let (s, v) = t.await.unwrap();
        assert!(s == StatusCode::CREATED || s == StatusCode::OK, "{s} {v}");
        creados += usize::from(s == StatusCode::CREATED);
    }
    assert_eq!(creados, 1, "uno solo lo creó");
    assert_eq!(
        (
            m.contar("mensajes", "true").await,
            m.contar("conversaciones", "true").await
        ),
        (1, 1)
    );
    let contactos: i64 = m
        .escalar(&format!(
            "SELECT count(*) FROM contactos.contacto_identidades WHERE valor = '{tel}'"
        ))
        .await;
    assert_eq!(contactos, 1);
    // Ocho mensajes DISTINTOS de la misma persona a la vez: un solo chat abierto.
    let tel = telefono();
    let tareas: Vec<_> = (0..8)
        .map(|_| {
            let (m, tel) = (m.clone(), tel.clone());
            tokio::spawn(async move { m.entrante(&tel, &externo(), None).await })
        })
        .collect();
    let mut nuevos = 0;
    for t in tareas {
        let (s, v) = t.await.unwrap();
        assert_eq!(s, StatusCode::CREATED, "{v}");
        nuevos += usize::from(v["chat_nuevo"] == true);
    }
    assert_eq!(nuevos, 1);
    assert_eq!(
        m.contar("conversaciones", &format!("contacto_telefono = '{tel}'"))
            .await,
        1
    );
    assert_eq!(m.contar("mensajes", "autor_tipo = 'contacto'").await, 9);
}

#[tokio::test]
async fn un_mensaje_a_un_chat_resuelto_abre_uno_nuevo_y_contratacion_tambien_espera() {
    // Aceptación: 017-A20
    let Some(m) = Mundo::montar().await else { return };
    let chat = m.chat_de(&m.ana.0).await;
    let tel: String = m
        .escalar(&format!(
            "SELECT contacto_telefono FROM conversaciones.conversaciones WHERE id = '{chat}'"
        ))
        .await;
    m.como(
        &m.ana.0,
        Method::POST,
        &format!("conversaciones/{chat}/resolver"),
        Some(json!({"motivo": "inscrito"})),
    )
    .await;
    let (_, v) = m.entrante(&tel, &externo(), None).await;
    assert_eq!(v["chat_nuevo"], true);
    assert_ne!(v["conversacion_id"].as_str(), Some(chat.as_str()));
    assert_eq!(
        m.contar("conversaciones", &format!("id = '{chat}' AND estado = 'cerrada'"))
            .await,
        1,
        "el cerrado no cambia"
    );
    assert_eq!(
        m.contar(
            "conversaciones",
            &format!("contacto_telefono = '{tel}' AND estado = 'esperando'")
        )
        .await,
        1
    );
    let r = m
        .mensajeria
        .recibir_mensaje(
            kernel::EmpresaId::desde(Uuid::parse_str(&m.empresa).unwrap()),
            kernel::CanalId::desde(m.linea),
            conversaciones_application::EntranteDeContacto {
                telefono_contacto: telefono(),
                tema: Some("contratacion".into()),
                tipo: "texto".into(),
                contenido: Some("Quiero postular".into()),
                id_externo: externo(),
                enviado_en: None,
            },
        )
        .await
        .unwrap();
    let (_, d) = m
        .como(
            &m.ana.0,
            Method::GET,
            &format!("conversaciones/{}", r.conversacion.valor()),
            None,
        )
        .await;
    assert_eq!(
        (d["estado"].as_str(), d["tema"].as_str()),
        (Some("esperando"), Some("contratacion"))
    );
}

#[tokio::test]
async fn cada_cambio_deja_su_fila_con_quien_y_que_y_nunca_el_texto() {
    // Aceptación: 017-A26
    let Some(m) = Mundo::montar().await else { return };
    let (tel, secreto) = (telefono(), "mi tarjeta termina en 4242");
    let (_, v) = m.entrante(&tel, &externo(), None).await;
    let chat = v["conversacion_id"].as_str().unwrap().to_owned();
    m.como(
        &m.ana.0,
        Method::POST,
        &format!("conversaciones/{chat}/tomar"),
        None,
    )
    .await;
    m.como(
        &m.ana.0,
        Method::POST,
        &format!("conversaciones/{chat}/mensajes"),
        Some(json!({"contenido": secreto})),
    )
    .await;
    m.como(
        &m.luis.0,
        Method::POST,
        &format!("conversaciones/{chat}/notas"),
        Some(json!({"texto": secreto})),
    )
    .await;
    let (_, p) = m
        .como(
            &m.ana.0,
            Method::POST,
            &format!("conversaciones/{chat}/resolver"),
            Some(json!({"motivo": "inscrito"})),
        )
        .await;
    assert_eq!(p["estado"], "cerrada");
    // Lo que NO cambió nada no deja fila: un permiso negado.
    m.como(
        &m.gerencia.0,
        Method::POST,
        &format!("conversaciones/{chat}/tomar"),
        None,
    )
    .await;
    let (s, v, _) = comun::pedir(&m.app, Method::GET, &m.ruta("auditoria?limite=100"), None).await;
    assert_eq!(s, StatusCode::OK);
    let mut acciones: Vec<String> = v["datos"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|f| ["conversacion", "mensaje", "nota"].contains(&f["entidad"].as_str().unwrap()))
        .map(|f| {
            format!(
                "{}:{}",
                f["actor_tipo"].as_str().unwrap(),
                f["accion"].as_str().unwrap()
            )
        })
        .collect();
    acciones.sort();
    assert_eq!(
        acciones,
        [
            "equipo:anotar",
            "equipo:resolver",
            "equipo:responder",
            "equipo:tomar",
            "sistema:recibir_mensaje"
        ]
    );
    // Quién y el id del pedido; y ni el texto ni el teléfono en lo que cambió.
    assert_eq!(
        m.contar("auditoria", "actor_tipo = 'equipo' AND usuario_id IS NULL")
            .await,
        0
    );
    assert_eq!(
        m.contar("auditoria", "actor_tipo = 'sistema' AND usuario_id IS NOT NULL")
            .await,
        0
    );
    assert_eq!(
        m.contar("auditoria", "actor_tipo = 'equipo' AND id_pedido IS NULL")
            .await,
        0
    );
    assert_eq!(
        m.contar(
            "auditoria",
            &format!("cambios::text LIKE '%{secreto}%' OR cambios::text LIKE '%{tel}%' OR cambios::text LIKE '%Hola%'")
        )
        .await,
        0
    );
    assert_eq!(
        m.contar("auditoria", "accion = 'tomar'").await,
        1,
        "el tomar negado a Gerencia no dejó fila"
    );
}

#[tokio::test]
async fn si_la_fila_de_auditoria_falla_el_cambio_no_se_guarda() {
    // Aceptación: 017-A26
    let Some(m) = Mundo::montar().await else { return };
    let chat = m.chat_esperando().await;
    // El disparador solo vale para la empresa de esta prueba: la tabla es compartida con las otras pruebas en paralelo.
    let nombre = format!("falla_{}", m.empresa.replace('-', ""));
    m.sql_una(&format!("CREATE FUNCTION conversaciones.{nombre}() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN RAISE EXCEPTION 'auditoria rota'; END $$")).await;
    m.sql_una(&format!(
        "CREATE TRIGGER {nombre} BEFORE INSERT ON conversaciones.auditoria FOR EACH ROW
         WHEN (NEW.empresa_id = '{}') EXECUTE FUNCTION conversaciones.{nombre}()",
        m.empresa
    ))
    .await;
    async {
        let (s, _) = m
            .como(
                &m.ana.0,
                Method::POST,
                &format!("conversaciones/{chat}/tomar"),
                None,
            )
            .await;
        assert_eq!(s, StatusCode::INTERNAL_SERVER_ERROR);
        assert_eq!(
            m.contar(
                "conversaciones",
                &format!("id = '{chat}' AND estado = 'esperando' AND asesor_id IS NULL AND version = 1")
            )
            .await,
            1
        );
        let e = m
            .recibir_en(m.linea, &telefono(), &externo(), None)
            .await
            .unwrap_err();
        assert!(matches!(e, ErrorChats::Almacen(_)), "{e:?}");
        assert_eq!(
            m.contar("conversaciones", "true").await,
            1,
            "ni el chat ni el mensaje nuevos se guardaron"
        );
        assert_eq!(m.contar("mensajes", "autor_tipo = 'contacto'").await, 1);
    }
    .await;
    // Se restaura (el trigger es de esta empresa de prueba pero la tabla es compartida: no puede quedar).
    m.sql_una(&format!("DROP TRIGGER {nombre} ON conversaciones.auditoria"))
        .await;
    m.sql_una(&format!("DROP FUNCTION conversaciones.{nombre}()"))
        .await;
}
