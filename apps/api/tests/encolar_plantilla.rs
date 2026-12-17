//! `EncolarPlantilla` (spec 026) contra PostgreSQL de verdad: otro módulo encola una plantilla aprobada como mensaje del sistema y el
//! bot del número la lee de la cola de salida, con sus variables, y la confirma. Cada prueba lleva el id de su escenario (`026-A#`).
//!
//! Necesitan la base de prueba (`TEST_DATABASE_URL` y `TEST_DATABASE_URL_MIGRACIONES`); sin ella se saltan, salvo con
//! `EXIGIR_BD=1` (lo pone `scripts/verificar.sh`).
#![allow(clippy::unwrap_used)]

mod comun;

use axum::http::{Method, StatusCode};
use comun::chats::{Mundo, telefono};
use conversaciones_api::{EncolarPlantilla, ErrorEncolarPlantilla};
use crm_api::ComandosDelBot;
use empresas_application::ServicioConsultasEmpresas;
use empresas_outbound::LecturaEmpresasPg;
use kernel::{EmpresaId, MarcaId, MensajeId};
use serde_json::{Value, json};
use std::sync::Arc;
use uuid::Uuid;

/// El mundo de chats con la marca puesta al número de WhatsApp sembrado, y el servicio que encola plantillas.
async fn montar() -> Option<(Mundo, Arc<ComandosDelBot>)> {
    let m = Mundo::montar().await?;
    m.sql(&format!(
        "UPDATE conversaciones.canales SET marca_id = '{}' WHERE id = '{}'",
        m.marca, m.linea
    ))
    .await;
    let empresas = Arc::new(ServicioConsultasEmpresas::nuevo(LecturaEmpresasPg::nuevo(
        m.pool.clone(),
    )));
    let (contactos, _) = crm_api::servicios_de_contactos(&m.pool, &empresas);
    let servicio = crm_api::encolador_de_plantillas(&m.pool, &empresas, &contactos);
    Some((m, servicio))
}

fn empresa(m: &Mundo) -> EmpresaId {
    EmpresaId::desde(m.empresa.parse().unwrap())
}

/// Encola «seguimiento» (aprobada en el número sembrado) con dos variables.
async fn encolar(m: &Mundo, s: &ComandosDelBot, tel: &str) -> Result<MensajeId, ErrorEncolarPlantilla> {
    s.encolar(
        empresa(m),
        MarcaId::desde(m.marca),
        tel,
        "seguimiento",
        vec!["Ana".into(), "20 de diciembre".into()],
        None,
    )
    .await
}

/// Lo que el bot de un número lee de su cola.
async fn arrendar(m: &Mundo, token: &str) -> Vec<Value> {
    let (s, v) = m
        .del_bot_con(token, Method::POST, "cola-salida/arrendar", None)
        .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    v["datos"].as_array().unwrap().clone()
}

#[tokio::test]
async fn el_bot_del_numero_lee_la_plantilla_con_sus_variables_y_la_confirma() {
    // Aceptación: 026-A22
    let Some((m, s)) = montar().await else { return };
    let otro = m.segundo_numero().await;
    let tel = telefono();
    let id = encolar(&m, &s, &tel).await.unwrap();
    // El bot de otro número no ve nada ni puede confirmarlo.
    assert!(arrendar(&m, &otro.token).await.is_empty());
    let (st, _) = m
        .del_bot_con(
            &otro.token,
            Method::POST,
            &format!("cola-salida/{id}/confirmacion"),
            Some(json!({"estado": "enviado"})),
        )
        .await;
    assert_eq!(st, StatusCode::NOT_FOUND);
    // El bot del número recibe la plantilla con sus variables y el teléfono de la persona.
    let lote = arrendar(&m, &m.bot).await;
    assert_eq!(lote.len(), 1, "{lote:?}");
    let msg = &lote[0];
    assert_eq!(msg["mensaje_id"], id.to_string());
    assert_eq!(msg["tipo"], "plantilla");
    assert_eq!(msg["para_telefono"], tel.as_str());
    assert_eq!(msg["desde_linea"], m.telefono_linea.as_str());
    assert_eq!(msg["plantilla"], json!({"nombre": "seguimiento", "idioma": "es"}));
    assert_eq!(msg["variables"], json!(["Ana", "20 de diciembre"]));
    assert_eq!(msg["contenido"], "Hola, ¿sigues interesada?");
    let (st, v) = m
        .del_bot(
            Method::POST,
            &format!("cola-salida/{id}/confirmacion"),
            Some(json!({"estado": "enviado", "id_externo": "wamid.sistema1"})),
        )
        .await;
    assert_eq!(
        (st, v["estado"].as_str()),
        (StatusCode::OK, Some("enviado")),
        "{v}"
    );
    assert_eq!(
        m.escalar::<String>(&format!(
            "SELECT autor_tipo || ' ' || estado_entrega FROM conversaciones.mensajes WHERE id = '{id}'"
        ))
        .await,
        "sistema enviado"
    );
    assert!(
        arrendar(&m, &m.bot).await.is_empty(),
        "lo confirmado sale de la cola"
    );
    // Su auditoría: `encolar_plantilla` como sistema, y la confirmación del bot.
    assert_eq!(
        m.contar(
            "auditoria",
            "accion = 'encolar_plantilla' AND actor_tipo = 'sistema'"
        )
        .await,
        1
    );
}

#[tokio::test]
async fn elige_el_primer_numero_de_la_marca_y_exige_la_plantilla_aprobada() {
    // Aceptación: 026-A18, 026-A19
    let Some((m, s)) = montar().await else { return };
    let tel = telefono();
    // Un segundo número de la misma marca, más nuevo: el primero es el sembrado.
    let otro = m.segundo_numero().await;
    m.sql(&format!(
        "UPDATE conversaciones.canales SET marca_id = '{}' WHERE id = '{}'",
        m.marca, otro.linea
    ))
    .await;
    let id = encolar(&m, &s, &tel).await.unwrap();
    assert_eq!(
        m.escalar::<Uuid>(&format!(
            "SELECT canal_id FROM conversaciones.mensajes WHERE id = '{id}'"
        ))
        .await,
        m.linea
    );
    // Otra vez: otro mensaje, mismo contacto (no es idempotente).
    let otra_vez = encolar(&m, &s, &tel).await.unwrap();
    assert_ne!(otra_vez, id);
    assert_eq!(m.contar("mensajes", "autor_tipo = 'sistema'").await, 2);
    // Una plantilla pendiente o inexistente, o que solo existe en el otro número, no está disponible.
    let marca = MarcaId::desde(m.marca);
    for nombre in ["borrador", "no_existe"] {
        let e = s
            .encolar(empresa(&m), marca, &tel, nombre, vec![], None)
            .await
            .unwrap_err();
        assert_eq!(e, ErrorEncolarPlantilla::PlantillaNoDisponible, "{nombre}");
    }
    // Teléfono y variables malas.
    assert_eq!(
        encolar(&m, &s, "987654321").await.unwrap_err(),
        ErrorEncolarPlantilla::TelefonoInvalido
    );
    let e = s
        .encolar(empresa(&m), marca, &tel, "seguimiento", vec!["".into()], None)
        .await
        .unwrap_err();
    assert!(matches!(e, ErrorEncolarPlantilla::VariablesInvalidas(_)), "{e:?}");
    // Sin número de la marca (otra marca de la empresa, o desconectado) no hay a dónde enviar, y no se crea el contacto.
    let contactos_antes = m.escalar::<i64>("SELECT count(*) FROM contactos.contactos").await;
    let e = s
        .encolar(
            empresa(&m),
            MarcaId::desde(Uuid::new_v4()),
            &telefono(),
            "seguimiento",
            vec![],
            None,
        )
        .await
        .unwrap_err();
    assert_eq!(e, ErrorEncolarPlantilla::SinNumero);
    m.sql(&format!(
        "UPDATE conversaciones.canales SET estado = 'desconectado' WHERE id IN ('{}', '{}')",
        m.linea, otro.linea
    ))
    .await;
    let nuevo = telefono();
    assert_eq!(
        encolar(&m, &s, &nuevo).await.unwrap_err(),
        ErrorEncolarPlantilla::SinNumero
    );
    assert_eq!(
        m.escalar::<i64>("SELECT count(*) FROM contactos.contactos").await,
        contactos_antes
    );
}

#[tokio::test]
async fn reutiliza_el_chat_abierto_y_no_abre_la_ventana_de_24_horas() {
    // Aceptación: 026-A23
    let Some((m, s)) = montar().await else { return };
    let tel = telefono();
    encolar(&m, &s, &tel).await.unwrap();
    encolar(&m, &s, &tel).await.unwrap();
    assert_eq!(
        m.contar("conversaciones", "true").await,
        1,
        "el mismo chat abierto"
    );
    assert_eq!(
        m.contar("conversaciones", "ultimo_mensaje_contacto_en IS NOT NULL")
            .await,
        0
    );
    assert_eq!(m.contar("mensajes", "autor_tipo = 'sistema'").await, 2);
    // Con el chat resuelto, el siguiente abre otro.
    m.sql("UPDATE conversaciones.conversaciones SET estado = 'cerrada', motivo_cierre = 'inscrito', cerrada_en = now()").await;
    encolar(&m, &s, &tel).await.unwrap();
    assert_eq!(m.contar("conversaciones", "true").await, 2);
    assert_eq!(m.contar("conversaciones", "estado = 'bot'").await, 1);
    assert_eq!(
        m.contar("conversaciones", "ultimo_mensaje_contacto_en IS NOT NULL")
            .await,
        0
    );
}

#[tokio::test]
async fn lo_encolado_no_guarda_datos_personales_en_la_auditoria_y_no_se_reescribe() {
    // Aceptación: 026-A24
    // Seguridad: la auditoría lleva ids y cantidades, no el teléfono ni las variables; la app no puede cambiar el texto ni las
    // variables de un mensaje guardado, y el estado de entrega sigue siendo solo del equipo y del sistema.
    let Some((m, s)) = montar().await else { return };
    let tel = telefono();
    let id = encolar(&m, &s, &tel).await.unwrap();
    let cambios = m
        .escalar::<String>(
            "SELECT cambios::text FROM conversaciones.auditoria WHERE accion = 'encolar_plantilla'",
        )
        .await;
    for secreto in [tel.as_str(), "Ana", "20 de diciembre", "interesada"] {
        assert!(
            !cambios.contains(secreto),
            "la auditoría guardó «{secreto}»: {cambios}"
        );
    }
    assert!(cambios.contains("\"variables\": 2"), "{cambios}");
    for columna in [
        "variables = '[\"x\"]'::jsonb",
        "contenido = 'otro'",
        "autor_tipo = 'equipo'",
        "plantilla_id = NULL",
    ] {
        let mut tx = plataforma::bd::transaccion_de(&m.pool, empresa(&m))
            .await
            .unwrap();
        let r = sqlx::query(sqlx::AssertSqlSafe(format!(
            "UPDATE conversaciones.mensajes SET {columna} WHERE id = '{id}'"
        )))
        .execute(&mut *tx)
        .await;
        let codigo = match r {
            Err(sqlx::Error::Database(d)) => d.code().map(|c| c.into_owned()),
            _ => None,
        };
        assert_eq!(codigo.as_deref(), Some("42501"), "{columna}");
    }
    // Un mensaje del contacto o de la IA sigue sin estado de entrega (la 0004 solo lo permite al sistema).
    let mut tx = plataforma::bd::transaccion_de(&m.dueno, empresa(&m))
        .await
        .unwrap();
    let r = sqlx::query(sqlx::AssertSqlSafe(format!(
        "UPDATE conversaciones.mensajes SET autor_tipo = 'ia', estado_entrega = 'enviado' WHERE id = '{id}'"
    )))
    .execute(&mut *tx)
    .await;
    assert!(
        matches!(&r, Err(sqlx::Error::Database(d)) if d.code().as_deref() == Some("23514")),
        "{r:?}"
    );
}

#[tokio::test]
async fn una_empresa_suspendida_o_ajena_no_encola() {
    // Aceptación: 026-A21
    // Seguridad: una marca de otra empresa no tiene número aquí, y una empresa suspendida no recibe mensajes del sistema.
    let Some((m, s)) = montar().await else { return };
    let otra = Mundo::montar().await.unwrap();
    let e = s
        .encolar(
            empresa(&otra),
            MarcaId::desde(m.marca),
            &telefono(),
            "seguimiento",
            vec![],
            None,
        )
        .await
        .unwrap_err();
    assert_eq!(e, ErrorEncolarPlantilla::SinNumero);
    assert_eq!(otra.contar("mensajes", "autor_tipo = 'sistema'").await, 0);
    let e = s
        .encolar(
            EmpresaId::desde(Uuid::new_v4()),
            MarcaId::desde(m.marca),
            &telefono(),
            "seguimiento",
            vec![],
            None,
        )
        .await
        .unwrap_err();
    assert_eq!(e, ErrorEncolarPlantilla::EmpresaNoExiste);
    let (st, _, _) = comun::pedir(
        &m.app,
        Method::POST,
        &format!("/v1/empresas/{}/suspender", m.empresa),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(
        encolar(&m, &s, &telefono()).await.unwrap_err(),
        ErrorEncolarPlantilla::EmpresaSuspendida
    );
    assert_eq!(m.contar("mensajes", "autor_tipo = 'sistema'").await, 0);
}

#[tokio::test]
async fn el_contrato_de_la_cola_trae_las_variables_vacias_en_un_mensaje_del_equipo() {
    // Aceptación: 026-A22
    let Some((m, _)) = montar().await else { return };
    let chat = m.chat_de(&m.ana.0).await;
    let (st, v) = m
        .como(
            &m.ana.0,
            Method::POST,
            &format!("conversaciones/{chat}/mensajes"),
            Some(json!({"contenido": "hola"})),
        )
        .await;
    assert_eq!(st, StatusCode::CREATED, "{v}");
    let lote = arrendar(&m, &m.bot).await;
    assert_eq!(lote.len(), 1);
    assert_eq!(lote[0]["variables"], json!([]));
}

/// Encola «seguimiento» con una clave de idempotencia.
async fn encolar_con_clave(
    m: &Mundo,
    s: &ComandosDelBot,
    tel: &str,
    clave: &str,
) -> Result<MensajeId, ErrorEncolarPlantilla> {
    s.encolar(
        empresa(m),
        MarcaId::desde(m.marca),
        tel,
        "seguimiento",
        vec!["Ana".into(), "20 de diciembre".into()],
        Some(clave),
    )
    .await
}

#[tokio::test]
async fn con_clave_el_mismo_pedido_deja_un_solo_mensaje_aunque_se_repita() {
    // Aceptación: 026-A25
    let Some((m, s)) = montar().await else { return };
    let tel = telefono();
    let primero = encolar_con_clave(&m, &s, &tel, "cita-1").await.unwrap();
    assert_eq!(encolar_con_clave(&m, &s, &tel, "cita-1").await.unwrap(), primero);
    assert_eq!(m.contar("mensajes", "autor_tipo = 'sistema'").await, 1);
    assert_eq!(m.contar("salidas", "true").await, 1);
    assert_eq!(
        m.contar("auditoria", "accion = 'encolar_plantilla'").await,
        1,
        "el reintento no audita otra vez"
    );
    // Otra clave, o sin clave, es otro mensaje; la misma clave en otra empresa también.
    assert_ne!(encolar_con_clave(&m, &s, &tel, "cita-2").await.unwrap(), primero);
    assert_ne!(encolar(&m, &s, &tel).await.unwrap(), primero);
    assert_eq!(m.contar("mensajes", "autor_tipo = 'sistema'").await, 3);
    let Some((otra, s_otra)) = montar().await else {
        return;
    };
    let de_otra = encolar_con_clave(&otra, &s_otra, &tel, "cita-1").await.unwrap();
    assert_ne!(de_otra, primero);
    // La clave mala se rechaza.
    let e = encolar_con_clave(&m, &s, &tel, "").await.unwrap_err();
    assert!(matches!(e, ErrorEncolarPlantilla::ClaveInvalida(_)), "{e:?}");
    // El reintento responde con el original aunque el número ya no esté: el pedido ya se hizo.
    m.sql(&format!(
        "UPDATE conversaciones.canales SET estado = 'desconectado' WHERE id = '{}'",
        m.linea
    ))
    .await;
    assert_eq!(encolar_con_clave(&m, &s, &tel, "cita-1").await.unwrap(), primero);
}

#[tokio::test]
async fn varios_pedidos_a_la_vez_con_la_misma_clave_dejan_un_solo_mensaje() {
    // Aceptación: 026-A25
    // Seguridad: la carrera la decide el índice único de la base, no una lectura previa.
    let Some((m, s)) = montar().await else { return };
    let m = Arc::new(m);
    let tel = telefono();
    let tareas: Vec<_> = (0..12)
        .map(|_| {
            let (m, s, tel) = (m.clone(), s.clone(), tel.clone());
            tokio::spawn(async move { encolar_con_clave(&m, &s, &tel, "carrera-1").await })
        })
        .collect();
    let mut ids = Vec::new();
    for t in tareas {
        ids.push(t.await.unwrap().unwrap());
    }
    assert!(
        ids.iter().all(|i| *i == ids[0]),
        "todos devuelven el mismo id: {ids:?}"
    );
    assert_eq!(m.contar("mensajes", "autor_tipo = 'sistema'").await, 1);
    assert_eq!(m.contar("salidas", "true").await, 1);
    assert_eq!(m.contar("conversaciones", "true").await, 1, "y un solo chat");
    assert_eq!(m.contar("auditoria", "accion = 'encolar_plantilla'").await, 1);
}

/// Lo que dice PostgreSQL al ejecutar `sentencia` como dueño de las tablas, fijado a la empresa del mundo: su código SQLSTATE y el
/// nombre de la restricción que falló.
async fn fallo_de(m: &Mundo, sentencia: &str) -> Option<(String, Option<String>)> {
    let mut tx = plataforma::bd::transaccion_de(&m.dueno, empresa(m))
        .await
        .unwrap();
    match sqlx::query(sqlx::AssertSqlSafe(sentencia.to_owned()))
        .execute(&mut *tx)
        .await
    {
        Err(sqlx::Error::Database(d)) => Some((
            d.code().map(|c| c.into_owned()).unwrap_or_default(),
            d.constraint().map(str::to_owned),
        )),
        _ => None,
    }
}

#[tokio::test]
async fn la_clave_solo_la_lleva_un_mensaje_del_sistema_y_no_se_repite() {
    // Aceptación: 026-A25
    // Seguridad: la base rechaza una clave en un mensaje de otro autor (CHECK) y dos iguales en la misma empresa (índice único).
    let Some((m, s)) = montar().await else { return };
    let tel = telefono();
    encolar_con_clave(&m, &s, &tel, "unica").await.unwrap();
    let chat = m.chat_de(&m.ana.0).await;
    for (autor, codigo, restriccion) in [
        ("ia", "23514", "mensajes_clave_sistema"),
        ("sistema", "23505", "mensajes_clave_sistema_unica"),
    ] {
        let r = fallo_de(
            &m,
            &format!(
                "INSERT INTO conversaciones.mensajes (empresa_id, conversacion_id, canal_id, autor_tipo, tipo, contenido, clave_sistema)
                 SELECT empresa_id, id, canal_id, '{autor}', 'texto', 'x', 'unica' FROM conversaciones.conversaciones WHERE id = '{chat}'"
            ),
        )
        .await;
        assert_eq!(
            r,
            Some((codigo.to_owned(), Some(restriccion.to_owned()))),
            "{autor}"
        );
    }
}
