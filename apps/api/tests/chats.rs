//! Chats (spec 017) contra PostgreSQL de verdad: las rutas del equipo y del bot con la app completa, la cola de salida y la
//! auditoría. Cada prueba lleva el id de su escenario (`017-A#`). Las de seguridad (RLS, privilegios, la cuenta de servicio
//! cruzada, entradas hostiles y la migración 0008) están en `chats_seguridad.rs`.
//!
//! Necesitan la base de prueba (`TEST_DATABASE_URL` y `TEST_DATABASE_URL_MIGRACIONES`); sin ella se saltan, salvo con
//! `EXIGIR_BD=1` (lo pone `scripts/verificar.sh`).
#![allow(clippy::unwrap_used)]

mod comun;

use axum::http::{Method, StatusCode};
use comun::chats::{Mundo, externo, telefono};
use serde_json::{Value, json};
use uuid::Uuid;

/// Los estados (`estado`) de una lista de chats, en el orden en que llegaron.
fn estados(lista: &Value) -> Vec<&str> {
    lista["datos"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["estado"].as_str().unwrap())
        .collect()
}

#[tokio::test]
async fn solo_el_responsable_toma_los_chats_de_su_numero() {
    // Aceptación: 017-A1
    let Some(m) = Mundo::montar().await else { return };
    m.sql(&format!(
        "UPDATE conversaciones.lineas_whatsapp SET responsable_id = '{}' WHERE canal_id = '{}'",
        m.ana.1, m.linea
    ))
    .await;
    let chat = m.chat_esperando().await;
    let ruta = format!("conversaciones/{chat}/tomar");
    // Luis atiende chats, pero el número es de Ana.
    let (s, v) = m.como(&m.luis.0, Method::POST, &ruta, None).await;
    assert_eq!(
        (s, v["error"]["codigo"].as_str()),
        (StatusCode::FORBIDDEN, Some("no_es_el_responsable")),
        "{v}"
    );
    assert_eq!(
        m.contar(
            "conversaciones",
            &format!("id = '{chat}' AND estado = 'esperando' AND asesor_id IS NULL")
        )
        .await,
        1
    );
    let (s, v) = m.como(&m.ana.0, Method::POST, &ruta, None).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(
        (v["estado"].as_str(), v["asesor_id"].as_str()),
        (Some("equipo"), Some(m.ana.1.to_string().as_str()))
    );
}

#[tokio::test]
async fn en_un_numero_sin_responsable_cualquiera_que_atienda_toma_y_dos_a_la_vez_dejan_una_ganadora() {
    // Aceptación: 017-A2
    let Some(m) = Mundo::montar().await else { return };
    let bot = m.chat_en_bot().await;
    let (s, v) = m
        .como(
            &m.luis.0,
            Method::POST,
            &format!("conversaciones/{bot}/tomar"),
            None,
        )
        .await;
    assert_eq!((s, v["estado"].as_str()), (StatusCode::OK, Some("equipo")), "{v}");

    let chat = m.chat_esperando().await;
    let ruta = m.ruta(&format!("conversaciones/{chat}/tomar"));
    let pedidos = [&m.ana.0, &m.luis.0].map(|t| {
        let app = m.app.clone();
        let (t, ruta) = (t.clone(), ruta.clone());
        tokio::spawn(async move { comun::pedir_como(&app, Some(&t), Method::POST, &ruta, None).await })
    });
    let mut estados = Vec::new();
    for p in pedidos {
        estados.push(p.await.unwrap().0);
    }
    estados.sort();
    assert_eq!(estados, vec![StatusCode::OK, StatusCode::CONFLICT]);
    assert_eq!(
        m.contar(
            "conversaciones",
            &format!("id = '{chat}' AND estado = 'equipo' AND version = 3")
        )
        .await,
        1
    );
}

#[tokio::test]
async fn responder_deja_el_mensaje_y_su_fila_pendiente_en_la_cola_de_salida() {
    // Aceptación: 017-A3
    let Some(m) = Mundo::montar().await else { return };
    let chat = m.chat_de(&m.ana.0).await;
    let ruta = format!("conversaciones/{chat}/mensajes");
    let (s, v) = m
        .como(
            &m.ana.0,
            Method::POST,
            &ruta,
            Some(json!({"contenido": "  Hola, ¿en qué te ayudo?  "})),
        )
        .await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    assert_eq!(
        (v["autor"].as_str(), v["desde"].as_str(), v["contenido"].as_str()),
        (Some("equipo"), Some("crm"), Some("Hola, ¿en qué te ayudo?"))
    );
    assert_eq!(
        m.contar(
            "salidas",
            &format!(
                "mensaje_id = '{}' AND estado = 'pendiente'",
                v["id"].as_str().unwrap()
            )
        )
        .await,
        1
    );
    // Otra persona, aunque atienda, no responde un chat ajeno.
    let (s, v) = m
        .como(&m.luis.0, Method::POST, &ruta, Some(json!({"contenido": "Hola"})))
        .await;
    assert_eq!(
        (s, v["error"]["codigo"].as_str()),
        (StatusCode::FORBIDDEN, Some("no_es_suyo"))
    );
    assert_eq!(m.contar("salidas", "true").await, 1, "no quedó otra salida");
}

#[tokio::test]
async fn con_la_ventana_cerrada_el_texto_se_rechaza_sin_dejar_nada_y_la_plantilla_aprobada_pasa() {
    // Aceptación: 017-A4
    let Some(m) = Mundo::montar().await else { return };
    let chat = m.chat_de(&m.ana.0).await;
    m.sql(&format!(
        "UPDATE conversaciones.conversaciones SET ultimo_mensaje_contacto_en = now() - interval '25 hours' WHERE id = '{chat}'"
    ))
    .await;
    let ruta = format!("conversaciones/{chat}/mensajes");
    let (s, v) = m
        .como(&m.ana.0, Method::POST, &ruta, Some(json!({"contenido": "Hola"})))
        .await;
    assert_eq!(
        (s, v["error"]["codigo"].as_str()),
        (StatusCode::UNPROCESSABLE_ENTITY, Some("ventana_cerrada")),
        "{v}"
    );
    assert_eq!(m.contar("mensajes", "autor_tipo = 'equipo'").await, 0);
    assert_eq!(m.contar("salidas", "true").await, 0);
    let (s, v) = m
        .como(
            &m.ana.0,
            Method::POST,
            &ruta,
            Some(json!({"plantilla_id": m.plantilla})),
        )
        .await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    assert_eq!(
        (v["tipo"].as_str(), v["contenido"].as_str()),
        (Some("plantilla"), Some("Hola, ¿sigues interesada?"))
    );
    assert_eq!(m.contar("salidas", "estado = 'pendiente'").await, 1);
    // Justo dentro de las 24 h el texto vuelve a valer.
    m.sql(&format!(
        "UPDATE conversaciones.conversaciones SET ultimo_mensaje_contacto_en = now() - interval '23 hours' WHERE id = '{chat}'"
    ))
    .await;
    let (s, _) = m
        .como(
            &m.ana.0,
            Method::POST,
            &ruta,
            Some(json!({"contenido": "Hola otra vez"})),
        )
        .await;
    assert_eq!(s, StatusCode::CREATED);
    // Un chat cuyo contacto nunca escribió: tampoco hay ventana.
    m.sql(&format!(
        "UPDATE conversaciones.conversaciones SET ultimo_mensaje_contacto_en = NULL WHERE id = '{chat}'"
    ))
    .await;
    let (s, v) = m
        .como(&m.ana.0, Method::POST, &ruta, Some(json!({"contenido": "Hola"})))
        .await;
    assert_eq!(
        (s, v["error"]["codigo"].as_str()),
        (StatusCode::UNPROCESSABLE_ENTITY, Some("ventana_cerrada"))
    );
}

#[tokio::test]
async fn una_plantilla_pendiente_inexistente_o_de_otra_empresa_no_se_manda() {
    // Aceptación: 017-A5
    let Some(m) = Mundo::montar().await else { return };
    let otra = Mundo::montar().await.unwrap();
    let chat = m.chat_de(&m.ana.0).await;
    m.sql(&format!("UPDATE conversaciones.conversaciones SET ultimo_mensaje_contacto_en = now() - interval '30 hours' WHERE id = '{chat}'")).await;
    let ruta = format!("conversaciones/{chat}/mensajes");
    for plantilla in [m.plantilla_pendiente, Uuid::new_v4(), otra.plantilla] {
        let (s, v) = m
            .como(
                &m.ana.0,
                Method::POST,
                &ruta,
                Some(json!({"plantilla_id": plantilla})),
            )
            .await;
        assert_eq!(
            (s, v["error"]["codigo"].as_str()),
            (StatusCode::UNPROCESSABLE_ENTITY, Some("plantilla_no_disponible")),
            "{v}"
        );
    }
    // Una plantilla aprobada de OTRO número de la misma empresa tampoco.
    let otro_canal = Uuid::new_v4();
    let otra_plantilla = Uuid::new_v4();
    m.sql(&format!(
        "INSERT INTO conversaciones.canales (id, empresa_id, plataforma, nombre, id_externo) VALUES ('{otro_canal}', '{e}', 'whatsapp', 'Otro', 'x-{otro_canal}');
         INSERT INTO conversaciones.lineas_whatsapp (empresa_id, canal_id, telefono_e164) VALUES ('{e}', '{otro_canal}', '{t}');
         INSERT INTO conversaciones.plantillas (id, empresa_id, canal_id, nombre, idioma, categoria, cuerpo, estado_meta)
         VALUES ('{otra_plantilla}', '{e}', '{otro_canal}', 'otra', 'es', 'utilidad', 'x', 'aprobada')",
        e = m.empresa,
        t = telefono()
    ))
    .await;
    let (s, v) = m
        .como(
            &m.ana.0,
            Method::POST,
            &ruta,
            Some(json!({"plantilla_id": otra_plantilla})),
        )
        .await;
    assert_eq!(
        (s, v["error"]["codigo"].as_str()),
        (StatusCode::UNPROCESSABLE_ENTITY, Some("plantilla_no_disponible"))
    );
    assert_eq!(m.contar("mensajes", "autor_tipo = 'equipo'").await, 0);
    assert_eq!(m.contar("salidas", "true").await, 0);
}

#[tokio::test]
async fn pasar_un_chat_deja_el_pase_con_su_nota_y_valida_a_quien_se_lo_pasa() {
    // Aceptación: 017-A6
    let Some(m) = Mundo::montar().await else { return };
    let chat = m.chat_de(&m.ana.0).await;
    let ruta = format!("conversaciones/{chat}/pasar");
    let sin_nota = m
        .como(
            &m.ana.0,
            Method::POST,
            &ruta,
            Some(json!({"a": m.luis.1, "nota": "   "})),
        )
        .await;
    assert_eq!(
        (sin_nota.0, sin_nota.1["error"]["campo"].as_str()),
        (StatusCode::UNPROCESSABLE_ENTITY, Some("nota"))
    );
    let a_si = m
        .como(
            &m.ana.0,
            Method::POST,
            &ruta,
            Some(json!({"a": m.ana.1, "nota": "x"})),
        )
        .await;
    assert_eq!(
        (a_si.0, a_si.1["error"]["campo"].as_str()),
        (StatusCode::UNPROCESSABLE_ENTITY, Some("a"))
    );
    // Gerencia solo ve: no es un asesor al que se pueda pasar; tampoco alguien de fuera.
    for destino in [m.gerencia.1, Uuid::new_v4()] {
        let (s, v) = m
            .como(
                &m.ana.0,
                Method::POST,
                &ruta,
                Some(json!({"a": destino, "nota": "x"})),
            )
            .await;
        assert_eq!(
            (s, v["error"]["campo"].as_str()),
            (StatusCode::UNPROCESSABLE_ENTITY, Some("a")),
            "{v}"
        );
    }
    let (s, _) = m
        .como(
            &m.luis.0,
            Method::POST,
            &ruta,
            Some(json!({"a": m.ana.1, "nota": "x"})),
        )
        .await;
    assert_eq!(s, StatusCode::FORBIDDEN, "Luis no tiene el chat");
    assert_eq!(
        m.contar(
            "conversacion_pases",
            &format!("conversacion_id = '{chat}' AND destino = 'persona'")
        )
        .await,
        0
    );
    let (s, v) = m
        .como(
            &m.ana.0,
            Method::POST,
            &ruta,
            Some(json!({"a": m.luis.1, "nota": "Pregunta por grupos"})),
        )
        .await;
    assert_eq!(
        (s, v["estado"].as_str(), v["asesor_id"].as_str()),
        (
            StatusCode::OK,
            Some("equipo"),
            Some(m.luis.1.to_string().as_str())
        ),
        "{v}"
    );
    let (_, detalle) = m
        .como(&m.luis.0, Method::GET, &format!("conversaciones/{chat}"), None)
        .await;
    assert_eq!(detalle["pase_entre_asesores"]["motivo"], "Pregunta por grupos");
    assert_eq!(detalle["pase_entre_asesores"]["de"], m.ana.1.to_string());
}

#[tokio::test]
async fn devolver_al_bot_y_resolver_solo_los_hace_quien_tiene_el_chat() {
    // Aceptación: 017-A7, 017-A8
    let Some(m) = Mundo::montar().await else { return };
    let chat = m.chat_de(&m.ana.0).await;
    let devolver = format!("conversaciones/{chat}/devolver-al-bot");
    let resolver = format!("conversaciones/{chat}/resolver");
    for ajeno in [&m.luis.0, &m.gerencia.0] {
        let (s, _) = m.como(ajeno, Method::POST, &devolver, None).await;
        assert_eq!(s, StatusCode::FORBIDDEN);
        let (s, _) = m
            .como(
                ajeno,
                Method::POST,
                &resolver,
                Some(json!({"motivo": "inscrito"})),
            )
            .await;
        assert_eq!(s, StatusCode::FORBIDDEN);
    }
    let (s, v) = m
        .como(
            &m.ana.0,
            Method::POST,
            &resolver,
            Some(json!({"motivo": "aburrido"})),
        )
        .await;
    assert_eq!(
        (s, v["error"]["campo"].as_str()),
        (StatusCode::UNPROCESSABLE_ENTITY, Some("motivo"))
    );
    assert_eq!(
        m.contar("conversaciones", &format!("id = '{chat}' AND estado = 'equipo'"))
            .await,
        1
    );
    let (s, v) = m.como(&m.ana.0, Method::POST, &devolver, None).await;
    assert_eq!(
        (s, v["estado"].as_str(), v["asesor_id"].is_null()),
        (StatusCode::OK, Some("bot"), true),
        "{v}"
    );
    assert_eq!(
        m.contar(
            "conversacion_pases",
            &format!("conversacion_id = '{chat}' AND destino = 'bot'")
        )
        .await,
        1
    );

    let otro = m.chat_de(&m.ana.0).await;
    let (s, v) = m
        .como(
            &m.ana.0,
            Method::POST,
            &format!("conversaciones/{otro}/resolver"),
            Some(json!({"motivo": "inscrito"})),
        )
        .await;
    assert_eq!(
        (s, v["estado"].as_str(), v["motivo_cierre"].as_str()),
        (StatusCode::OK, Some("cerrada"), Some("inscrito")),
        "{v}"
    );
    assert_eq!(
        m.contar(
            "conversaciones",
            &format!("id = '{otro}' AND cerrada_en IS NOT NULL")
        )
        .await,
        1
    );
    // Ya resuelto, no se vuelve a resolver, ni a tomar.
    let (s, _) = m
        .como(
            &m.ana.0,
            Method::POST,
            &format!("conversaciones/{otro}/resolver"),
            Some(json!({"motivo": "bot"})),
        )
        .await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    let (s, v) = m
        .como(
            &m.luis.0,
            Method::POST,
            &format!("conversaciones/{otro}/tomar"),
            None,
        )
        .await;
    assert_eq!(
        (s, v["error"]["codigo"].as_str()),
        (StatusCode::CONFLICT, Some("chat_resuelto"))
    );
}

#[tokio::test]
async fn gerencia_y_marketing_leen_todo_y_no_cambian_nada() {
    // Aceptación: 017-A9
    let Some(m) = Mundo::montar().await else { return };
    let chat = m.chat_de(&m.ana.0).await;
    for solo_ve in [&m.gerencia.0, &m.marketing.0] {
        for ruta in ["lineas", "conversaciones", "respuestas-rapidas", "plantillas"] {
            let (s, _) = m.como(solo_ve, Method::GET, ruta, None).await;
            assert_eq!(s, StatusCode::OK, "{ruta}");
        }
        let (s, _) = m
            .como(solo_ve, Method::GET, &format!("conversaciones/{chat}"), None)
            .await;
        assert_eq!(s, StatusCode::OK);
        for (accion, cuerpo) in [
            ("tomar", None),
            ("mensajes", Some(json!({"contenido": "hola"}))),
            ("pasar", Some(json!({"a": m.luis.1, "nota": "x"}))),
            ("devolver-al-bot", None),
            ("resolver", Some(json!({"motivo": "inscrito"}))),
            ("notas", Some(json!({"texto": "x"}))),
        ] {
            let (s, v) = m
                .como(
                    solo_ve,
                    Method::POST,
                    &format!("conversaciones/{chat}/{accion}"),
                    cuerpo,
                )
                .await;
            assert_eq!(
                (s, v["error"]["codigo"].as_str()),
                (StatusCode::FORBIDDEN, Some("sin_permiso")),
                "{accion}"
            );
        }
    }
    assert_eq!(
        m.contar(
            "conversaciones",
            &format!("id = '{chat}' AND estado = 'equipo' AND version = 3")
        )
        .await,
        1
    );
    assert_eq!(m.contar("mensajes", "autor_tipo = 'equipo'").await, 0);
    assert_eq!(m.contar("notas", "true").await, 0);
}

#[tokio::test]
async fn sin_token_es_401_y_lo_ajeno_es_404() {
    // Aceptación: 017-A10
    let Some(m) = Mundo::montar().await else { return };
    let otra = Mundo::montar().await.unwrap();
    let chat = m.chat_de(&m.ana.0).await;
    let ajeno = otra.chat_en_bot().await;
    let rutas = [
        (Method::GET, "lineas".to_owned()),
        (Method::GET, "conversaciones".to_owned()),
        (Method::GET, format!("conversaciones/{chat}")),
        (Method::POST, format!("conversaciones/{chat}/tomar")),
        (Method::POST, format!("conversaciones/{chat}/mensajes")),
        (Method::GET, "respuestas-rapidas".to_owned()),
        (Method::GET, "plantillas".to_owned()),
    ];
    for (metodo, ruta) in &rutas {
        let (s, v, _) = comun::pedir_como(&m.app, None, metodo.clone(), &m.ruta(ruta), None).await;
        assert_eq!(
            (s, v["error"]["codigo"].as_str()),
            (StatusCode::UNAUTHORIZED, Some("no_autenticado")),
            "{ruta}"
        );
        let (s, _, _) = comun::pedir_como(&m.app, Some("falso"), metodo.clone(), &m.ruta(ruta), None).await;
        assert_eq!(s, StatusCode::UNAUTHORIZED, "{ruta}");
    }
    // Un chat de la empresa B con la ruta de la A: 404, en lectura y en cambio.
    let (s, _) = m
        .como(&m.ana.0, Method::GET, &format!("conversaciones/{ajeno}"), None)
        .await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    for accion in ["tomar", "devolver-al-bot"] {
        let (s, _) = m
            .como(
                &m.ana.0,
                Method::POST,
                &format!("conversaciones/{ajeno}/{accion}"),
                None,
            )
            .await;
        assert_eq!(s, StatusCode::NOT_FOUND, "{accion}");
    }
    assert_eq!(
        otra.contar("conversaciones", &format!("id = '{ajeno}' AND estado = 'bot'"))
            .await,
        1
    );
    // La empresa B sin ser su miembro: 404, no 403.
    let (s, _, _) = comun::pedir_como(&m.app, Some(&m.ana.0), Method::GET, &otra.ruta("lineas"), None).await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    let (s, _, _) = comun::pedir_como(
        &m.app,
        Some(&m.ana.0),
        Method::GET,
        &otra.ruta("conversaciones"),
        None,
    )
    .await;
    assert_eq!(s, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn una_empresa_suspendida_se_oculta_a_su_equipo_y_no_admite_cambios_del_bot() {
    // Aceptación: 017-A11
    let Some(m) = Mundo::montar().await else { return };
    let chat = m.chat_esperando().await;
    let (s, _, _) = comun::pedir(
        &m.app,
        Method::POST,
        &format!("/v1/empresas/{}/suspender", m.empresa),
        None,
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    // El equipo ve la empresa suspendida como inexistente (como en las otras rutas) y admin-plataforma sí la lee.
    let (s, _) = m.como(&m.ana.0, Method::GET, "conversaciones", None).await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    let (s, _, _) = comun::pedir(&m.app, Method::GET, &m.ruta("conversaciones"), None).await;
    assert_eq!(s, StatusCode::OK);
    let (s, v, _) = comun::pedir(
        &m.app,
        Method::POST,
        &m.ruta(&format!("conversaciones/{chat}/tomar")),
        None,
    )
    .await;
    assert_eq!(
        (s, v["error"]["codigo"].as_str()),
        (StatusCode::CONFLICT, Some("empresa_suspendida")),
        "{v}"
    );
    // El bot tampoco registra nada en una empresa suspendida.
    let (s, v) = m.entrante(&telefono(), &externo(), None).await;
    assert_eq!(
        (s, v["error"]["codigo"].as_str()),
        (StatusCode::CONFLICT, Some("empresa_suspendida")),
        "{v}"
    );
    let (s, v) = m.del_bot(Method::POST, "cola-salida/arrendar", None).await;
    assert_eq!(
        (s, v["error"]["codigo"].as_str()),
        (StatusCode::CONFLICT, Some("empresa_suspendida"))
    );
}

#[tokio::test]
async fn la_bandeja_va_esperando_bot_equipo_y_resueltos_con_lo_mas_reciente_primero() {
    // Aceptación: 017-A12
    let Some(m) = Mundo::montar().await else { return };
    // Cada chat con un contacto distinto y una hora distinta para el primer mensaje: el más nuevo, el último.
    let mut hecho = Vec::new();
    for i in 0..8 {
        let hora = format!("2026-12-14T0{i}:00:00Z");
        let (s, v) = m.entrante(&telefono(), &externo(), Some(&hora)).await;
        assert_eq!(s, StatusCode::CREATED, "{v}");
        hecho.push(v["conversacion_id"].as_str().unwrap().to_owned());
    }
    // 0,1 → esperando; 2,3 → equipo (de Ana); 4 → resuelto; 5,6,7 → siguen con el bot.
    for c in &hecho[0..2] {
        m.del_bot(
            Method::POST,
            &format!("conversaciones/{c}/pase"),
            Some(json!({"motivo": "x"})),
        )
        .await;
    }
    for c in &hecho[2..5] {
        m.como(&m.ana.0, Method::POST, &format!("conversaciones/{c}/tomar"), None)
            .await;
    }
    m.como(
        &m.ana.0,
        Method::POST,
        &format!("conversaciones/{}/resolver", hecho[4]),
        Some(json!({"motivo": "no_responde"})),
    )
    .await;
    let (s, lista) = m
        .como(&m.ana.0, Method::GET, "conversaciones?limite=100", None)
        .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(
        estados(&lista),
        [
            "esperando",
            "esperando",
            "bot",
            "bot",
            "bot",
            "equipo",
            "equipo",
            "cerrada"
        ]
    );
    let orden: Vec<&str> = lista["datos"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["id"].as_str().unwrap())
        .collect();
    // Dentro de cada grupo, el de mensaje más reciente primero: los índices más altos (más tardíos) van antes.
    let pos = |i: usize| orden.iter().position(|id| *id == hecho[i]).unwrap();
    assert!(pos(1) < pos(0) && pos(7) < pos(6) && pos(6) < pos(5) && pos(3) < pos(2));
    for (seccion, esperado) in [("espera", 2), ("bot", 3), ("atendiendo", 2), ("resuelto", 1)] {
        let (_, l) = m
            .como(
                &m.ana.0,
                Method::GET,
                &format!("conversaciones?seccion={seccion}"),
                None,
            )
            .await;
        assert_eq!(l["datos"].as_array().unwrap().len(), esperado, "{seccion}");
    }
    let (s, v) = m
        .como(&m.ana.0, Method::GET, "conversaciones?seccion=otra", None)
        .await;
    assert_eq!(
        (s, v["error"]["campo"].as_str()),
        (StatusCode::UNPROCESSABLE_ENTITY, Some("seccion"))
    );
}

#[tokio::test]
async fn la_bandeja_se_pagina_por_cursor_sin_repetir_ni_saltar() {
    // Aceptación: 017-A13
    let Some(m) = Mundo::montar().await else { return };
    let mut ids = Vec::new();
    for _ in 0..5 {
        ids.push(m.chat_en_bot().await);
    }
    let mut vistos = Vec::new();
    let mut ruta = "conversaciones?limite=2".to_owned();
    let mut tamanos = Vec::new();
    loop {
        let (s, p) = m.como(&m.ana.0, Method::GET, &ruta, None).await;
        assert_eq!(s, StatusCode::OK, "{p}");
        let pagina = p["datos"].as_array().unwrap();
        tamanos.push(pagina.len());
        vistos.extend(pagina.iter().map(|c| c["id"].as_str().unwrap().to_owned()));
        match p["siguiente"].as_str() {
            Some(c) => ruta = format!("conversaciones?limite=2&despues={c}"),
            None => break,
        }
    }
    assert_eq!(tamanos, [2, 2, 1]);
    let mut a = vistos.clone();
    a.sort();
    let mut b = ids.clone();
    b.sort();
    assert_eq!(a, b);
    let (s, v) = m
        .como(&m.ana.0, Method::GET, "conversaciones?despues=inventado", None)
        .await;
    assert_eq!(
        (s, v["error"]["codigo"].as_str()),
        (StatusCode::BAD_REQUEST, Some("pedido_mal_formado"))
    );
}

#[tokio::test]
async fn buscar_por_nombre_o_por_digitos_del_telefono_y_el_sql_es_solo_texto() {
    // Aceptación: 017-A14
    let Some(m) = Mundo::montar().await else { return };
    let (_, rosa) = m.entrante("+51911165400", &externo(), None).await;
    let (_, otro) = m.entrante("+51922200222", &externo(), None).await;
    let (rosa, otro) = (
        rosa["conversacion_id"].as_str().unwrap().to_owned(),
        otro["conversacion_id"].as_str().unwrap().to_owned(),
    );
    m.sql(&format!(
        "UPDATE conversaciones.conversaciones SET contacto_nombre = 'Rosa Pérez' WHERE id = '{rosa}'"
    ))
    .await;
    m.sql(&format!(
        "UPDATE conversaciones.conversaciones SET contacto_nombre = 'Ñandú Ríos' WHERE id = '{otro}'"
    ))
    .await;
    let buscar = |q: &'static str| {
        let (m, q) = (&m, q);
        async move {
            let (s, v) = m
                .como(&m.ana.0, Method::GET, &format!("conversaciones?q={q}"), None)
                .await;
            assert_eq!(s, StatusCode::OK, "{q}: {v}");
            v["datos"]
                .as_array()
                .unwrap()
                .iter()
                .map(|c| c["id"].as_str().unwrap().to_owned())
                .collect::<Vec<_>>()
        }
    };
    assert_eq!(buscar("rosa").await, std::slice::from_ref(&rosa));
    assert_eq!(
        buscar("ROS%C3%81").await,
        std::slice::from_ref(&rosa),
        "mayúsculas y tilde"
    );
    assert_eq!(buscar("p%C3%A9rez").await, std::slice::from_ref(&rosa));
    assert_eq!(
        buscar("ri%CC%81os").await,
        Vec::<String>::new(),
        "una tilde combinada no es lo mismo: es texto"
    );
    assert_eq!(buscar("%C3%91andu").await, std::slice::from_ref(&otro));
    assert_eq!(
        buscar("654").await,
        std::slice::from_ref(&rosa),
        "dígitos: solo en el teléfono"
    );
    assert_eq!(buscar("%2B51%209222").await, std::slice::from_ref(&otro));
    // «222» solo está en el teléfono del otro.
    assert_eq!(buscar("222").await, std::slice::from_ref(&otro));
    for hostil in [
        "%25",
        "_",
        "%27%3B%20DROP%20TABLE%20conversaciones.conversaciones%3B%20--",
        "%5C",
        "%25rosa%25",
    ] {
        let (s, v) = m
            .como(&m.ana.0, Method::GET, &format!("conversaciones?q={hostil}"), None)
            .await;
        assert_eq!(s, StatusCode::OK, "{hostil}: {v}");
        assert!(
            v["datos"].as_array().unwrap().is_empty(),
            "{hostil} no debe traer chats"
        );
    }
    assert_eq!(m.contar("conversaciones", "true").await, 2, "la tabla sigue ahí");
    let (s, _) = m
        .como(
            &m.ana.0,
            Method::GET,
            &format!("conversaciones?q={}", "a".repeat(101)),
            None,
        )
        .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    let (s, _) = m
        .como(&m.ana.0, Method::GET, "conversaciones?q=a%00b", None)
        .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
}

#[tokio::test]
async fn las_lineas_dicen_su_responsable_y_cuantos_chats_esperan_y_se_filtra_por_numero() {
    // Aceptación: 017-A15
    let Some(m) = Mundo::montar().await else { return };
    let otro = m.segundo_numero().await;
    let otro_canal = otro.linea;
    m.sql(&format!(
        "UPDATE conversaciones.lineas_whatsapp SET responsable_id = '{}' WHERE canal_id = '{otro_canal}'",
        m.ana.1
    ))
    .await;
    let primero = m.chat_esperando().await;
    m.chat_esperando().await;
    // Un chat en el otro número, con la cuenta de servicio de ese número.
    let cuerpo = json!({"telefono_contacto": telefono(), "contenido": "Hola", "id_externo": externo()});
    let (s, v) = m
        .del_bot_con(&otro.token, Method::POST, "mensajes-entrantes", Some(cuerpo))
        .await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    m.del_bot_con(
        &otro.token,
        Method::POST,
        &format!("conversaciones/{}/pase", v["conversacion_id"].as_str().unwrap()),
        Some(json!({"motivo": "x"})),
    )
    .await;
    let (s, lineas) = m.como(&m.gerencia.0, Method::GET, "lineas", None).await;
    assert_eq!(s, StatusCode::OK, "{lineas}");
    let lineas = lineas.as_array().unwrap();
    assert_eq!(lineas.len(), 2);
    let por = |nombre: &str| lineas.iter().find(|l| l["nombre"] == nombre).unwrap();
    assert_eq!(
        (
            por("Eventos")["esperando"].as_i64(),
            por("Eventos")["usos"][0].as_str()
        ),
        (Some(2), Some("Eventos"))
    );
    assert_eq!(
        (
            por("Escuela")["esperando"].as_i64(),
            por("Escuela")["responsable_id"].as_str()
        ),
        (Some(1), Some(m.ana.1.to_string().as_str()))
    );
    assert!(por("Eventos")["responsable_id"].is_null());
    let (_, l) = m
        .como(
            &m.ana.0,
            Method::GET,
            &format!("conversaciones?linea={otro_canal}"),
            None,
        )
        .await;
    assert_eq!(l["datos"].as_array().unwrap().len(), 1);
    let (_, l) = m
        .como(
            &m.ana.0,
            Method::GET,
            &format!("conversaciones?linea={}", m.linea),
            None,
        )
        .await;
    assert_eq!(l["datos"].as_array().unwrap().len(), 2);
    // Al tomar uno, deja de esperar.
    m.como(
        &m.ana.0,
        Method::POST,
        &format!("conversaciones/{primero}/tomar"),
        None,
    )
    .await;
    let (_, lineas) = m.como(&m.ana.0, Method::GET, "lineas", None).await;
    let eventos = lineas
        .as_array()
        .unwrap()
        .iter()
        .find(|l| l["nombre"] == "Eventos")
        .unwrap()
        .clone();
    assert_eq!(eventos["esperando"], 1);
    // Plantillas por número.
    let (_, p) = m
        .como(
            &m.ana.0,
            Method::GET,
            &format!("plantillas?linea={otro_canal}"),
            None,
        )
        .await;
    assert!(p.as_array().unwrap().is_empty());
    let (_, p) = m.como(&m.ana.0, Method::GET, "plantillas", None).await;
    assert_eq!(p.as_array().unwrap().len(), 2);
    let (_, r) = m.como(&m.ana.0, Method::GET, "respuestas-rapidas", None).await;
    assert_eq!(r[0]["titulo"], "Medios de pago");
}

#[tokio::test]
async fn el_detalle_pagina_los_mensajes_hacia_atras_sin_repetir_ni_saltar() {
    // Aceptación: 017-A16
    let Some(m) = Mundo::montar().await else { return };
    let chat = m.chat_en_bot().await;
    m.sql(&format!(
        "INSERT INTO conversaciones.mensajes (empresa_id, conversacion_id, canal_id, autor_tipo, tipo, contenido, enviado_en)
         SELECT '{e}', '{chat}', '{l}', 'contacto', 'texto', 'm' || n, now() - make_interval(mins => 200 - n) FROM generate_series(1, 119) n",
        e = m.empresa,
        l = m.linea
    ))
    .await;
    assert_eq!(
        m.contar("mensajes", &format!("conversacion_id = '{chat}'")).await,
        120
    );
    let (s, p1) = m
        .como(&m.ana.0, Method::GET, &format!("conversaciones/{chat}"), None)
        .await;
    assert_eq!(s, StatusCode::OK, "{p1}");
    let primeros = p1["mensajes"].as_array().unwrap();
    assert_eq!(primeros.len(), 50);
    assert_eq!(
        primeros[49]["contenido"], "Hola",
        "el más nuevo, al final (orden de lectura)"
    );
    let c1 = p1["anteriores"].as_str().unwrap();
    let (_, p2) = m
        .como(
            &m.ana.0,
            Method::GET,
            &format!("conversaciones/{chat}?antes={c1}"),
            None,
        )
        .await;
    let (_, p3) = m
        .como(
            &m.ana.0,
            Method::GET,
            &format!(
                "conversaciones/{chat}?antes={}",
                p2["anteriores"].as_str().unwrap()
            ),
            None,
        )
        .await;
    let tamanos: Vec<usize> = [&p1, &p2, &p3]
        .iter()
        .map(|p| p["mensajes"].as_array().unwrap().len())
        .collect();
    assert_eq!(tamanos, [50, 50, 20]);
    assert!(p3["anteriores"].is_null());
    let mut todos: Vec<&str> = [&p3, &p2, &p1]
        .iter()
        .flat_map(|p| p["mensajes"].as_array().unwrap())
        .map(|x| x["id"].as_str().unwrap())
        .collect();
    let antes = todos.len();
    todos.sort();
    todos.dedup();
    assert_eq!((antes, todos.len()), (120, 120), "sin repetir");
    let (_, p) = m
        .como(
            &m.ana.0,
            Method::GET,
            &format!("conversaciones/{chat}?mensajes_limite=5"),
            None,
        )
        .await;
    assert_eq!(p["mensajes"].as_array().unwrap().len(), 5);
    let (s, _) = m
        .como(
            &m.ana.0,
            Method::GET,
            &format!("conversaciones/{chat}?antes=x"),
            None,
        )
        .await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn el_detalle_trae_el_pase_del_bot_la_calificacion_las_notas_y_lo_no_leido() {
    // Aceptación: 017-A17
    let Some(m) = Mundo::montar().await else { return };
    let (_, v) = m.entrante(&telefono(), &externo(), None).await;
    let chat = v["conversacion_id"].as_str().unwrap().to_owned();
    for t in ["caliente", "tibio"] {
        let (s, _) = m
            .del_bot(
                Method::POST,
                &format!("conversaciones/{chat}/calificacion"),
                Some(json!({"temperatura": t, "razon": format!("razón {t}")})),
            )
            .await;
        assert_eq!(s, StatusCode::NO_CONTENT);
    }
    m.del_bot(
        Method::POST,
        &format!("conversaciones/{chat}/pase"),
        Some(json!({"motivo": "Pide cuotas", "resumen": "Quiere dividir el pago"})),
    )
    .await;
    m.como(
        &m.ana.0,
        Method::POST,
        &format!("conversaciones/{chat}/notas"),
        Some(json!({"texto": "Prefiere llamadas"})),
    )
    .await;
    let (s, d) = m
        .como(
            &m.gerencia.0,
            Method::GET,
            &format!("conversaciones/{chat}"),
            None,
        )
        .await;
    assert_eq!(s, StatusCode::OK, "{d}");
    assert_eq!(
        (d["pase"]["motivo"].as_str(), d["pase"]["resumen"].as_str()),
        (Some("Pide cuotas"), Some("Quiere dividir el pago"))
    );
    assert_eq!(
        (
            d["calificacion"]["temperatura"].as_str(),
            d["calificacion"]["razon"].as_str()
        ),
        (Some("tibio"), Some("razón tibio")),
        "la vigente es la última"
    );
    assert_eq!(d["notas"][0]["texto"], "Prefiere llamadas");
    assert_eq!(d["no_leidos"], 1);
    assert_eq!(d["estado"], "esperando");
    // Al tomarlo, se da por leído.
    m.como(
        &m.ana.0,
        Method::POST,
        &format!("conversaciones/{chat}/tomar"),
        None,
    )
    .await;
    let (_, d) = m
        .como(&m.ana.0, Method::GET, &format!("conversaciones/{chat}"), None)
        .await;
    assert_eq!(d["no_leidos"], 0);
    // La nota se ve en otro chat de la misma persona (atada al contacto).
    m.como(
        &m.ana.0,
        Method::POST,
        &format!("conversaciones/{chat}/resolver"),
        Some(json!({"motivo": "no_responde"})),
    )
    .await;
    let telefono_del_chat: String = m
        .escalar(&format!(
            "SELECT contacto_telefono FROM conversaciones.conversaciones WHERE id = '{chat}'"
        ))
        .await;
    let (_, nuevo) = m.entrante(&telefono_del_chat, &externo(), None).await;
    assert_eq!(nuevo["chat_nuevo"], true);
    let (_, d) = m
        .como(
            &m.ana.0,
            Method::GET,
            &format!("conversaciones/{}", nuevo["conversacion_id"].as_str().unwrap()),
            None,
        )
        .await;
    assert_eq!(d["notas"][0]["texto"], "Prefiere llamadas");
}

#[tokio::test]
async fn las_notas_validan_su_texto_y_las_deja_quien_atiende_tenga_o_no_el_chat() {
    // Aceptación: 017-A18
    let Some(m) = Mundo::montar().await else { return };
    let chat = m.chat_de(&m.ana.0).await;
    let ruta = format!("conversaciones/{chat}/notas");
    for malo in ["", "   ", &"a".repeat(2001), "con\u{0}nulo"] {
        let (s, v) = m
            .como(&m.luis.0, Method::POST, &ruta, Some(json!({"texto": malo})))
            .await;
        assert_eq!(
            (s, v["error"]["campo"].as_str()),
            (StatusCode::UNPROCESSABLE_ENTITY, Some("texto")),
            "{malo:?}"
        );
    }
    let (s, v) = m
        .como(
            &m.luis.0,
            Method::POST,
            &ruta,
            Some(json!({"texto": "  Prefiere llamadas  "})),
        )
        .await;
    assert_eq!(
        (s, v["texto"].as_str(), v["autor_id"].as_str()),
        (
            StatusCode::CREATED,
            Some("Prefiere llamadas"),
            Some(m.luis.1.to_string().as_str())
        ),
        "{v}"
    );
    assert_eq!(m.contar("notas", "true").await, 1);
}

#[tokio::test]
async fn marcar_leido_lo_hace_quien_atiende_y_deja_su_fila() {
    // Aceptación: 017-A39
    let Some(m) = Mundo::montar().await else { return };
    let chat = m.chat_esperando().await;
    let (_, d) = m
        .como(&m.ana.0, Method::GET, &format!("conversaciones/{chat}"), None)
        .await;
    assert_eq!(d["no_leidos"], 1);
    let ruta = format!("conversaciones/{chat}/leido");
    let (s, _) = m.como(&m.gerencia.0, Method::POST, &ruta, None).await;
    assert_eq!(s, StatusCode::FORBIDDEN, "quien solo ve no marca");
    let (_, d) = m
        .como(&m.ana.0, Method::GET, &format!("conversaciones/{chat}"), None)
        .await;
    assert_eq!(d["no_leidos"], 1, "no cambió");
    // Ana no tiene el chat, pero atiende: lo puede marcar como leído.
    let (s, _) = m.como(&m.ana.0, Method::POST, &ruta, None).await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    let (_, d) = m
        .como(&m.ana.0, Method::GET, &format!("conversaciones/{chat}"), None)
        .await;
    assert_eq!(d["no_leidos"], 0);
    assert_eq!(
        m.contar("auditoria", "accion = 'marcar_leido' AND actor_tipo = 'equipo'")
            .await,
        1
    );
    let (s, _) = m
        .como(
            &m.ana.0,
            Method::POST,
            &format!("conversaciones/{}/leido", Uuid::new_v4()),
            None,
        )
        .await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    let (s, _) = m.como("falso", Method::POST, &ruta, None).await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn los_asesores_son_las_personas_activas_que_atienden_chats() {
    // Aceptación: 017-A40
    let Some(m) = Mundo::montar().await else { return };
    let otra = Mundo::montar().await.unwrap();
    // Una persona más de Atención al cliente que luego se suspende.
    let eva = comun::correo("eva");
    let eva_id = comun::agregar(&m.app, &m.empresa, &eva, "Atención al cliente").await;
    let (s, _, _) = comun::pedir(
        &m.app,
        Method::POST,
        &m.ruta(&format!("usuarios/{eva_id}/suspender")),
        None,
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let (s, v) = m.como(&m.gerencia.0, Method::GET, "asesores", None).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    let mut ids: Vec<&str> = v
        .as_array()
        .unwrap()
        .iter()
        .map(|a| a["id"].as_str().unwrap())
        .collect();
    ids.sort();
    let mut esperados = [m.admin.1.to_string(), m.ana.1.to_string(), m.luis.1.to_string()];
    esperados.sort();
    assert_eq!(
        ids,
        esperados.iter().map(String::as_str).collect::<Vec<_>>(),
        "Gerencia y Marketing solo ven; Eva está suspendida"
    );
    assert!(v[0]["nombre"].as_str().is_some());
    let (s, _, _) =
        comun::pedir_como(&m.app, Some(&m.ana.0), Method::GET, &otra.ruta("asesores"), None).await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    let (s, _, _) = comun::pedir_como(&m.app, None, Method::GET, &m.ruta("asesores"), None).await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);
    let (s, _) = m
        .como(
            &m.ana.0,
            Method::POST,
            &format!("conversaciones/{}/pasar", m.chat_de(&m.ana.0).await),
            Some(json!({"a": eva_id, "nota": "x"})),
        )
        .await;
    assert_eq!(
        s,
        StatusCode::UNPROCESSABLE_ENTITY,
        "una persona suspendida no recibe pases"
    );
}

#[tokio::test]
async fn un_mensaje_fallido_se_reenvia_y_vuelve_a_la_cola() {
    // Aceptación: 017-A41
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
    let ruta = format!("mensajes/{id}/reenviar");
    let (s, v) = m.como(&m.ana.0, Method::POST, &ruta, None).await;
    assert_eq!(
        (s, v["error"]["codigo"].as_str()),
        (StatusCode::CONFLICT, Some("no_esta_fallido")),
        "{v}"
    );
    // El bot confirma que falló.
    m.del_bot(Method::POST, "cola-salida/arrendar", None).await;
    let (s, _) = m
        .del_bot(
            Method::POST,
            &format!("cola-salida/{id}/confirmacion"),
            Some(json!({"estado": "fallido"})),
        )
        .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(
        m.contar(
            "salidas",
            &format!("mensaje_id = '{id}' AND estado = 'terminada'")
        )
        .await,
        1
    );
    for (token, esperado) in [
        (&m.luis.0, StatusCode::FORBIDDEN),
        (&m.gerencia.0, StatusCode::FORBIDDEN),
    ] {
        let (s, _) = m.como(token, Method::POST, &ruta, None).await;
        assert_eq!(s, esperado);
    }
    let (s, _) = m
        .como(
            &m.ana.0,
            Method::POST,
            &format!("mensajes/{}/reenviar", Uuid::new_v4()),
            None,
        )
        .await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    // Con la ventana cerrada el texto no se reenvía.
    m.sql(&format!("UPDATE conversaciones.conversaciones SET ultimo_mensaje_contacto_en = now() - interval '30 hours' WHERE id = '{chat}'")).await;
    let (s, v) = m.como(&m.ana.0, Method::POST, &ruta, None).await;
    assert_eq!(
        (s, v["error"]["codigo"].as_str()),
        (StatusCode::UNPROCESSABLE_ENTITY, Some("ventana_cerrada"))
    );
    assert_eq!(
        m.contar("mensajes", &format!("id = '{id}' AND estado_entrega = 'fallido'"))
            .await,
        1
    );
    m.sql(&format!(
        "UPDATE conversaciones.conversaciones SET ultimo_mensaje_contacto_en = now() WHERE id = '{chat}'"
    ))
    .await;
    let (s, v) = m.como(&m.ana.0, Method::POST, &ruta, None).await;
    assert_eq!(
        (s, v["id"].as_str(), v["estado_entrega"].is_null()),
        (StatusCode::OK, Some(id.as_str()), true),
        "{v}"
    );
    assert_eq!(
        m.contar(
            "salidas",
            &format!("mensaje_id = '{id}' AND estado = 'pendiente' AND intentos = 0")
        )
        .await,
        1
    );
    let (_, lote) = m.del_bot(Method::POST, "cola-salida/arrendar", None).await;
    assert_eq!(lote["datos"][0]["mensaje_id"], id.as_str(), "otra vez en la cola");
    // Ya reenviado, no está fallido: no se repite.
    let (s, _) = m.como(&m.ana.0, Method::POST, &ruta, None).await;
    assert_eq!(s, StatusCode::CONFLICT);
    assert_eq!(m.contar("auditoria", "accion = 'reenviar'").await, 1);
}
