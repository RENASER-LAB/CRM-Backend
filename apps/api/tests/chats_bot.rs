//! La API del bot externo de chats (spec 017) contra PostgreSQL de verdad: mensajes entrantes idempotentes, el pase a humano,
//! la calificación, la cola de salida con arriendo y la auditoría como `sistema`. Cada prueba lleva el id de su escenario
//! (`017-A#`).
//!
//! Necesitan la base de prueba; sin ella se saltan, salvo con `EXIGIR_BD=1`.
#![allow(clippy::unwrap_used)]

mod comun;

use axum::http::{Method, StatusCode};
use comun::chats::{Mundo, externo, telefono};
use serde_json::{Value, json};

/// El bot arrienda con ese tope y devuelve los textos que le tocaron, en orden.
async fn arrendar(m: &Mundo, limite: u16) -> Vec<Value> {
    let (s, v) = m
        .del_bot(
            Method::POST,
            &format!("cola-salida/arrendar?limite={limite}"),
            None,
        )
        .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    v["datos"].as_array().unwrap().clone()
}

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
            &format!("id = '{chat}' AND estado = 'bot' AND contacto_telefono = '{tel}'")
        )
        .await,
        1
    );
    let contactos: i64 = m
        .escalar(&format!(
            "SELECT count(*) FROM contactos.contacto_identidades WHERE valor = '{tel}'"
        ))
        .await;
    assert_eq!(contactos, 1);
    // El mismo mensaje otra vez: lo mismo, 200, sin duplicar nada.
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
    // Una cuenta con el rol bot que no es de ningún número no ve nada (404), y sin client_id tampoco es de un número (403).
    let cuerpo = json!({"telefono_contacto": tel, "contenido": "x", "id_externo": externo()});
    let (s, _) = m
        .del_bot_con(
            "bot:desconocida",
            Method::POST,
            "mensajes-entrantes",
            Some(cuerpo.clone()),
        )
        .await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    let (s, _) = m
        .del_bot_con(
            "bot-sin-cliente",
            Method::POST,
            "mensajes-entrantes",
            Some(cuerpo),
        )
        .await;
    assert_eq!(s, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn ocho_pedidos_iguales_a_la_vez_dejan_un_solo_mensaje_chat_y_contacto() {
    // Aceptación: 017-A19
    let Some(m) = Mundo::montar().await else { return };
    let (tel, id) = (telefono(), externo());
    let cuerpo = json!({"telefono_contacto": tel, "contenido": "Hola", "id_externo": id});
    let tareas: Vec<_> = (0..8)
        .map(|_| {
            let token = m.bot.clone();
            let (app, ruta, c) = (m.app.clone(), m.ruta_bot("mensajes-entrantes"), cuerpo.clone());
            tokio::spawn(
                async move { comun::pedir_como(&app, Some(&token), Method::POST, &ruta, Some(c)).await },
            )
        })
        .collect();
    let mut creados = 0;
    for t in tareas {
        let (s, v, _) = t.await.unwrap();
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
            let token = m.bot.clone();
            let c = json!({"telefono_contacto": tel, "contenido": "Hola", "id_externo": externo()});
            let (app, ruta) = (m.app.clone(), m.ruta_bot("mensajes-entrantes"));
            tokio::spawn(
                async move { comun::pedir_como(&app, Some(&token), Method::POST, &ruta, Some(c)).await },
            )
        })
        .collect();
    let mut nuevos = 0;
    for t in tareas {
        let (s, v, _) = t.await.unwrap();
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
async fn un_mensaje_a_un_chat_resuelto_abre_uno_nuevo_y_contratacion_nace_esperando() {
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
            &format!("contacto_telefono = '{tel}' AND estado = 'bot'")
        )
        .await,
        1
    );
    let cuerpo = json!({"telefono_contacto": telefono(), "tema": "contratacion",
                        "contenido": "Quiero postular", "id_externo": externo()});
    let (s, v) = m.del_bot(Method::POST, "mensajes-entrantes", Some(cuerpo)).await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    let (_, d) = m
        .como(
            &m.ana.0,
            Method::GET,
            &format!("conversaciones/{}", v["conversacion_id"].as_str().unwrap()),
            None,
        )
        .await;
    assert_eq!(
        (d["estado"].as_str(), d["tema"].as_str()),
        (Some("esperando"), Some("contratacion"))
    );
}

#[tokio::test]
async fn el_bot_registra_sus_mensajes_sin_duplicar_y_pide_el_pase_solo_desde_bot() {
    // Aceptación: 017-A21
    // Aceptación: 017-A47
    let Some(m) = Mundo::montar().await else { return };
    let chat = m.chat_en_bot().await;
    let ruta = format!("conversaciones/{chat}/mensajes-del-bot");
    let id = externo();
    let (s, v) = m
        .del_bot(
            Method::POST,
            &ruta,
            Some(json!({"contenido": "Soy el asistente", "id_externo": id})),
        )
        .await;
    assert_eq!(
        (s, v["duplicado"].as_bool()),
        (StatusCode::CREATED, Some(false)),
        "{v}"
    );
    let (s, w) = m
        .del_bot(
            Method::POST,
            &ruta,
            Some(json!({"contenido": "Soy el asistente", "id_externo": id})),
        )
        .await;
    assert_eq!(
        (s, w["duplicado"].as_bool(), &w["mensaje_id"]),
        (StatusCode::OK, Some(true), &v["mensaje_id"])
    );
    assert_eq!(
        m.contar(
            "mensajes",
            &format!("conversacion_id = '{chat}' AND autor_tipo = 'ia'")
        )
        .await,
        1
    );
    // Un id que ya es de OTRO chat del mismo número no es un reintento de este: conflicto, y no se guarda nada ni se devuelve el
    // mensaje del otro chat.
    let otro_chat = m.chat_en_bot().await;
    let (s, v) = m
        .del_bot(
            Method::POST,
            &format!("conversaciones/{otro_chat}/mensajes-del-bot"),
            Some(json!({"contenido": "Soy el asistente", "id_externo": id})),
        )
        .await;
    assert_eq!(
        (s, v["error"]["codigo"].as_str(), v["mensaje_id"].is_null()),
        (StatusCode::CONFLICT, Some("id_externo_repetido"), true),
        "{v}"
    );
    assert_eq!(
        m.contar(
            "mensajes",
            &format!("conversacion_id = '{otro_chat}' AND autor_tipo = 'ia'")
        )
        .await,
        0
    );
    let ajeno = uuid::Uuid::new_v4();
    let (s, _) = m
        .del_bot(
            Method::POST,
            &format!("conversaciones/{ajeno}/mensajes-del-bot"),
            Some(json!({"contenido": "x", "id_externo": externo()})),
        )
        .await;
    assert_eq!(s, StatusCode::NOT_FOUND);

    let pase = format!("conversaciones/{chat}/pase");
    let (s, v) = m.del_bot(Method::POST, &pase, Some(json!({"motivo": ""}))).await;
    assert_eq!(
        (s, v["error"]["campo"].as_str()),
        (StatusCode::UNPROCESSABLE_ENTITY, Some("motivo"))
    );
    let (s, v) = m
        .del_bot(
            Method::POST,
            &pase,
            Some(json!({"motivo": "Pide cuotas", "resumen": "Quiere pagar en dos partes"})),
        )
        .await;
    assert_eq!(
        (s, v["estado"].as_str()),
        (StatusCode::OK, Some("esperando")),
        "{v}"
    );
    assert_eq!(
        m.contar(
            "conversacion_pases",
            &format!("conversacion_id = '{chat}' AND destino = 'cola' AND de_id IS NULL")
        )
        .await,
        1
    );
    // Ya espera a una persona, o ya la tiene: no se vuelve a pedir.
    for _ in 0..2 {
        let (s, v) = m
            .del_bot(Method::POST, &pase, Some(json!({"motivo": "otra vez"})))
            .await;
        assert_eq!(
            (s, v["error"]["codigo"].as_str()),
            (StatusCode::CONFLICT, Some("estado_invalido")),
            "{v}"
        );
        m.como(
            &m.ana.0,
            Method::POST,
            &format!("conversaciones/{chat}/tomar"),
            None,
        )
        .await;
    }
}

#[tokio::test]
async fn la_calificacion_se_guarda_y_valida_su_temperatura() {
    // Aceptación: 017-A22
    let Some(m) = Mundo::montar().await else { return };
    let chat = m.chat_en_bot().await;
    let ruta = format!("conversaciones/{chat}/calificacion");
    let (s, _) = m
        .del_bot(
            Method::POST,
            &ruta,
            Some(json!({"temperatura": "caliente", "razon": "Pidió el enlace de pago"})),
        )
        .await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    for malo in [
        json!({"temperatura": "hirviendo", "razon": "x"}),
        json!({"temperatura": "tibio", "razon": ""}),
    ] {
        let (s, _) = m.del_bot(Method::POST, &ruta, Some(malo)).await;
        assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    }
    let (s, _) = m
        .del_bot(
            Method::POST,
            &format!("conversaciones/{}/calificacion", uuid::Uuid::new_v4()),
            Some(json!({"temperatura": "frio", "razon": "x"})),
        )
        .await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    assert_eq!(m.contar("calificaciones", "true").await, 1);
}

#[tokio::test]
async fn la_cola_arrienda_con_tope_no_repite_antes_de_vencer_y_agota_los_arriendos() {
    // Aceptación: 017-A42
    // Aceptación: 017-A23
    let Some(m) = Mundo::montar().await else { return };
    let chat = m.chat_de(&m.ana.0).await;
    for t in ["uno", "dos"] {
        let (s, _) = m
            .como(
                &m.ana.0,
                Method::POST,
                &format!("conversaciones/{chat}/mensajes"),
                Some(json!({"contenido": t})),
            )
            .await;
        assert_eq!(s, StatusCode::CREATED);
    }
    let primero = arrendar(&m, 1).await;
    assert_eq!(primero.len(), 1);
    assert_eq!(
        (primero[0]["contenido"].as_str(), primero[0]["tipo"].as_str()),
        (Some("uno"), Some("texto"))
    );
    assert_eq!(primero[0]["desde_linea"], m.telefono_linea.as_str());
    let segundo = arrendar(&m, 10).await;
    assert_eq!(
        segundo
            .iter()
            .map(|x| x["contenido"].as_str().unwrap())
            .collect::<Vec<_>>(),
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
        otra_vez
            .iter()
            .map(|x| x["contenido"].as_str().unwrap())
            .collect::<Vec<_>>(),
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
    let (s, _) = m
        .del_bot(Method::POST, "cola-salida/arrendar?limite=x", None)
        .await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn dos_lectores_a_la_vez_no_reciben_el_mismo_mensaje() {
    // Aceptación: 017-A23
    let Some(m) = Mundo::montar().await else { return };
    let chat = m.chat_de(&m.ana.0).await;
    for i in 0..10 {
        m.como(
            &m.ana.0,
            Method::POST,
            &format!("conversaciones/{chat}/mensajes"),
            Some(json!({"contenido": format!("m{i}")})),
        )
        .await;
    }
    let lectores: Vec<_> = (0..4)
        .map(|_| {
            let token = m.bot.clone();
            let (app, ruta) = (m.app.clone(), m.ruta_bot("cola-salida/arrendar?limite=10"));
            tokio::spawn(
                async move { comun::pedir_como(&app, Some(&token), Method::POST, &ruta, None).await },
            )
        })
        .collect();
    let mut todos = Vec::new();
    for l in lectores {
        let (s, v, _) = l.await.unwrap();
        assert_eq!(s, StatusCode::OK);
        todos.extend(
            v["datos"]
                .as_array()
                .unwrap()
                .iter()
                .map(|x| x["mensaje_id"].as_str().unwrap().to_owned()),
        );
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
    let (_, enviado) = m
        .como(
            &m.ana.0,
            Method::POST,
            &format!("conversaciones/{chat}/mensajes"),
            Some(json!({"contenido": "hola"})),
        )
        .await;
    let id = enviado["id"].as_str().unwrap().to_owned();
    arrendar(&m, 5).await;
    let ruta = format!("cola-salida/{id}/confirmacion");
    let wamid = externo();
    let (s, v) = m
        .del_bot(
            Method::POST,
            &ruta,
            Some(json!({"estado": "enviado", "id_externo": wamid})),
        )
        .await;
    assert_eq!(
        (s, v["estado"].as_str()),
        (StatusCode::OK, Some("enviado")),
        "{v}"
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
        ("leido", "leido"),
        ("entregado", "leido"),
        ("fallido", "leido"),
        ("enviado", "leido"),
    ] {
        let (s, v) = m
            .del_bot(Method::POST, &ruta, Some(json!({"estado": envia})))
            .await;
        assert_eq!(
            (s, v["estado"].as_str()),
            (StatusCode::OK, Some(queda)),
            "{envia}"
        );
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
    let (_, otro) = m
        .como(
            &m.ana.0,
            Method::POST,
            &format!("conversaciones/{chat}/mensajes"),
            Some(json!({"contenido": "chao"})),
        )
        .await;
    let otro = otro["id"].as_str().unwrap().to_owned();
    let (_, v) = m
        .del_bot(
            Method::POST,
            &format!("cola-salida/{otro}/confirmacion"),
            Some(json!({"estado": "fallido"})),
        )
        .await;
    assert_eq!(v["estado"], "fallido");
    assert_eq!(
        m.contar(
            "mensajes",
            &format!("id = '{otro}' AND estado_entrega = 'fallido'")
        )
        .await,
        1
    );
    // Estado inválido, id externo repetido y mensajes que no son del equipo o no existen.
    let (s, v) = m
        .del_bot(Method::POST, &ruta, Some(json!({"estado": "visto"})))
        .await;
    assert_eq!(
        (s, v["error"]["campo"].as_str()),
        (StatusCode::UNPROCESSABLE_ENTITY, Some("estado"))
    );
    let (s, v) = m
        .del_bot(
            Method::POST,
            &format!("cola-salida/{otro}/confirmacion"),
            Some(json!({"estado": "fallido", "id_externo": wamid})),
        )
        .await;
    assert_eq!(s, StatusCode::OK, "no avanza: no se toca el id externo ({v})");
    let (_, tercero) = m
        .como(
            &m.ana.0,
            Method::POST,
            &format!("conversaciones/{chat}/mensajes"),
            Some(json!({"contenido": "tres"})),
        )
        .await;
    let (s, v) = m
        .del_bot(
            Method::POST,
            &format!("cola-salida/{}/confirmacion", tercero["id"].as_str().unwrap()),
            Some(json!({"estado": "enviado", "id_externo": wamid})),
        )
        .await;
    assert_eq!(
        (s, v["error"]["codigo"].as_str()),
        (StatusCode::CONFLICT, Some("id_externo_repetido")),
        "{v}"
    );
    let (_, v) = m.entrante(&telefono(), &externo(), None).await;
    let (s, _) = m
        .del_bot(
            Method::POST,
            &format!("cola-salida/{}/confirmacion", v["mensaje_id"].as_str().unwrap()),
            Some(json!({"estado": "enviado"})),
        )
        .await;
    assert_eq!(
        s,
        StatusCode::NOT_FOUND,
        "un mensaje del contacto no es de la cola"
    );
    let (s, _) = m
        .del_bot(
            Method::POST,
            &format!("cola-salida/{}/confirmacion", uuid::Uuid::new_v4()),
            Some(json!({"estado": "enviado"})),
        )
        .await;
    assert_eq!(s, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn cada_cambio_deja_su_fila_con_quien_y_que_y_nunca_el_texto() {
    // Aceptación: 017-A26
    let Some(m) = Mundo::montar().await else { return };
    let (tel, secreto) = (telefono(), "mi tarjeta termina en 4242");
    let cuerpo = json!({"telefono_contacto": tel, "contenido": secreto, "id_externo": externo()});
    let (_, v) = m.del_bot(Method::POST, "mensajes-entrantes", Some(cuerpo)).await;
    let chat = v["conversacion_id"].as_str().unwrap().to_owned();
    m.del_bot(
        Method::POST,
        &format!("conversaciones/{chat}/pase"),
        Some(json!({"motivo": "x"})),
    )
    .await;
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
    // Lo que NO cambió nada no deja fila: un texto con la ventana cerrada, un permiso negado.
    m.como(
        &m.gerencia.0,
        Method::POST,
        &format!("conversaciones/{chat}/tomar"),
        None,
    )
    .await;
    arrendar(&m, 5).await;
    let (s, v, _) = comun::pedir(&m.app, Method::GET, &m.ruta("auditoria?limite=100"), None).await;
    assert_eq!(s, StatusCode::OK);
    let filas: Vec<(String, String)> = v["datos"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|f| ["conversacion", "mensaje", "nota", "salida"].contains(&f["entidad"].as_str().unwrap()))
        .map(|f| {
            (
                f["actor_tipo"].as_str().unwrap().to_owned(),
                f["accion"].as_str().unwrap().to_owned(),
            )
        })
        .collect();
    let mut acciones: Vec<String> = filas.iter().map(|(a, x)| format!("{a}:{x}")).collect();
    acciones.sort();
    assert_eq!(
        acciones,
        [
            "equipo:anotar",
            "equipo:resolver",
            "equipo:responder",
            "equipo:tomar",
            "sistema:arrendar",
            "sistema:pedir_pase",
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
    assert_eq!(m.contar("auditoria", "id_pedido IS NULL").await, 0);
    assert_eq!(m.contar("auditoria", &format!("cambios::text LIKE '%{secreto}%' OR cambios::text LIKE '%{tel}%' OR cambios::text LIKE '%Hola%'")).await, 0);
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
                &format!("id = '{chat}' AND estado = 'esperando' AND asesor_id IS NULL AND version = 2")
            )
            .await,
            1
        );
        let (s, _) = m.entrante(&telefono(), &externo(), None).await;
        assert_eq!(s, StatusCode::INTERNAL_SERVER_ERROR);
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
