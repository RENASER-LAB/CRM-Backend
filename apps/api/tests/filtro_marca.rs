//! Filtro por marca (spec 027, ABAC) en chats y seguimiento contra PostgreSQL de verdad y la aplicación completa: quien tiene
//! marcas asignadas solo ve y toca lo de esas marcas (404 en lo demás), quien no tiene ninguna asignada, Gerencia y el Administrador
//! ven todo, y un número sin marca lo ve todo el que ve chats. Cada prueba lleva el id de su escenario (`027-A#` o `027-R#`); las de
//! seguridad se demostraron rompiendo a propósito el filtro (la evidencia está en la entrega de la pieza).
//!
//! Necesitan la base de prueba (`TEST_DATABASE_URL` y `TEST_DATABASE_URL_MIGRACIONES`); sin ella se saltan, salvo con
//! `EXIGIR_BD=1` (lo pone `scripts/verificar.sh`).
#![allow(clippy::unwrap_used)]

mod comun;

use axum::http::{Method, StatusCode};
use comun::chats::{Mundo, Numero, externo, telefono};
use comun::pedir_como;
use serde_json::{Value, json};
use uuid::Uuid;

/// Crea una marca como el Administrador y devuelve su id.
async fn crear_marca(m: &Mundo, nombre: &str) -> Uuid {
    let (s, v, _) = pedir_como(
        &m.app,
        Some(&m.admin.0),
        Method::POST,
        &m.ruta("marcas"),
        Some(json!({"nombre": format!("{nombre} {}", Uuid::new_v4().simple()), "nombre_corto": "M", "color": "#112233"})),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    Uuid::parse_str(v["id"].as_str().unwrap()).unwrap()
}

/// El Administrador deja a esa persona con solo esas marcas (vacío: con ninguna asignada, ve todas).
async fn asignar(m: &Mundo, persona: Uuid, marcas: &[Uuid]) {
    let (s, v, _) = pedir_como(
        &m.app,
        Some(&m.admin.0),
        Method::PUT,
        &m.ruta(&format!("usuarios/{persona}/marcas")),
        Some(json!({"marcas": marcas})),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{v}");
}

/// Le pone marca a un número, como dueño de las tablas.
async fn marcar_numero(m: &Mundo, linea: Uuid, marca: Option<Uuid>) {
    let valor = marca.map_or("NULL".to_owned(), |u| format!("'{u}'"));
    m.sql(&format!(
        "UPDATE conversaciones.lineas_whatsapp SET marca_id = {valor} WHERE canal_id = '{linea}'"
    ))
    .await;
}

/// La empresa de chats con dos marcas: el número de siempre es de la A y uno nuevo, de la B; hay un chat esperando en cada uno.
/// Ana (Atención al cliente) queda con solo la marca A; Luis (Coordinación) y Gerencia, sin restricción.
struct Marcado {
    m: Mundo,
    a: Uuid,
    b: Uuid,
    numero_b: Numero,
    chat_a: String,
    chat_b: String,
}

async fn marcado() -> Option<Marcado> {
    let m = Mundo::montar().await?;
    let (a, b) = (crear_marca(&m, "Escuela").await, crear_marca(&m, "Kelin").await);
    marcar_numero(&m, m.linea, Some(a)).await;
    let numero_b = m.segundo_numero().await;
    marcar_numero(&m, numero_b.linea, Some(b)).await;
    asignar(&m, m.ana.1, &[a]).await;
    let chat_a = m.chat_esperando().await;
    let chat_b = chat_esperando_en(&m, &numero_b).await;
    Some(Marcado {
        m,
        a,
        b,
        numero_b,
        chat_a,
        chat_b,
    })
}

/// Abre un chat en ese número, con la cuenta de servicio del número, y el bot pide el pase: queda `esperando`.
async fn chat_esperando_en(m: &Mundo, n: &Numero) -> String {
    let (s, v) = m
        .del_bot_con(
            &n.token,
            Method::POST,
            "mensajes-entrantes",
            Some(json!({"telefono_contacto": telefono(), "contenido": "Hola", "id_externo": externo()})),
        )
        .await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    let chat = v["conversacion_id"].as_str().unwrap().to_owned();
    let (s, v) = m
        .del_bot_con(
            &n.token,
            Method::POST,
            &format!("conversaciones/{chat}/pase"),
            Some(json!({"motivo": "Quiere pagar en cuotas", "resumen": "Pidió cuotas"})),
        )
        .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    chat
}

/// Los ids de una lista (`datos`) o de un arreglo, para comparar sin depender del orden.
fn ids(v: &Value, campo: &str) -> Vec<String> {
    let lista = v.get("datos").unwrap_or(v);
    let mut ids: Vec<String> = lista
        .as_array()
        .unwrap()
        .iter()
        .map(|x| x[campo].as_str().unwrap().to_owned())
        .collect();
    ids.sort();
    ids
}

fn ordenados(mut v: Vec<String>) -> Vec<String> {
    v.sort();
    v
}

#[tokio::test]
async fn los_numeros_solo_muestran_los_de_las_marcas_que_ve_la_persona() {
    // Aceptación: 027-A1, 027-A5, 027-A6
    let Some(x) = marcado().await else { return };
    let m = &x.m;
    let los_dos = ordenados(vec![m.linea.to_string(), x.numero_b.linea.to_string()]);
    // Ana, con solo la marca A, ve solo el número de la A.
    let (s, v) = m.como(&m.ana.0, Method::GET, "lineas", None).await;
    assert_eq!(
        (s, ids(&v, "id")),
        (StatusCode::OK, vec![m.linea.to_string()]),
        "{v}"
    );
    // Luis (sin marcas asignadas), Gerencia y el Administrador ven los dos.
    for token in [&m.luis.0, &m.gerencia.0, &m.admin.0] {
        let (s, v) = m.como(token, Method::GET, "lineas", None).await;
        assert_eq!((s, ids(&v, "id")), (StatusCode::OK, los_dos.clone()), "{v}");
    }
    // Un número sin marca lo ve todo el que ve chats, también Ana.
    let libre = m.segundo_numero().await;
    let (_, v) = m.como(&m.ana.0, Method::GET, "lineas", None).await;
    assert_eq!(
        ids(&v, "id"),
        ordenados(vec![m.linea.to_string(), libre.linea.to_string()])
    );
    // Gerencia y el Administrador ven todas aunque les asignen una sola marca.
    asignar(m, m.gerencia.1, &[x.a]).await;
    asignar(m, m.admin.1, &[x.a]).await;
    for token in [&m.gerencia.0, &m.admin.0] {
        let (_, v) = m.como(token, Method::GET, "lineas", None).await;
        assert_eq!(v.as_array().unwrap().len(), 3, "{v}");
    }
}

#[tokio::test]
async fn la_bandeja_y_el_detalle_solo_traen_los_chats_de_las_marcas_que_ve() {
    // Aceptación: 027-A2, 027-A3, 027-A5
    // Seguridad: quien tiene solo la marca A no ve en la bandeja ni abre un chat de la marca B
    let Some(x) = marcado().await else { return };
    let m = &x.m;
    let (s, v) = m.como(&m.ana.0, Method::GET, "conversaciones", None).await;
    assert_eq!(
        (s, ids(&v, "id")),
        (StatusCode::OK, vec![x.chat_a.clone()]),
        "{v}"
    );
    // Pedir el número de la B no trae nada.
    let ruta = format!("conversaciones?linea={}", x.numero_b.linea);
    let (s, v) = m.como(&m.ana.0, Method::GET, &ruta, None).await;
    assert_eq!(
        (s, v["datos"].as_array().unwrap().len()),
        (StatusCode::OK, 0),
        "{v}"
    );
    // El detalle: el de la A, 200; el de la B, 404 (no se revela que existe).
    let (s, _) = m
        .como(
            &m.ana.0,
            Method::GET,
            &format!("conversaciones/{}", x.chat_a),
            None,
        )
        .await;
    assert_eq!(s, StatusCode::OK);
    let (s, v) = m
        .como(
            &m.ana.0,
            Method::GET,
            &format!("conversaciones/{}", x.chat_b),
            None,
        )
        .await;
    assert_eq!(
        (s, v["error"]["codigo"].as_str()),
        (StatusCode::NOT_FOUND, Some("no_existe")),
        "{v}"
    );
    // Luis, Gerencia y el Administrador ven los dos chats.
    let los_dos = ordenados(vec![x.chat_a.clone(), x.chat_b.clone()]);
    for token in [&m.luis.0, &m.gerencia.0, &m.admin.0] {
        let (_, v) = m.como(token, Method::GET, "conversaciones", None).await;
        assert_eq!(ids(&v, "id"), los_dos);
        let (s, _) = m
            .como(token, Method::GET, &format!("conversaciones/{}", x.chat_b), None)
            .await;
        assert_eq!(s, StatusCode::OK);
    }
}

#[tokio::test]
async fn un_chat_de_otra_marca_no_se_toca_y_no_cambia() {
    // Aceptación: 027-A4, 027-R2
    // Seguridad: quien tiene solo la marca A no toma, responde, pasa, devuelve, resuelve, anota ni marca leído un chat de la B
    let Some(x) = marcado().await else { return };
    let m = &x.m;
    let b = &x.chat_b;
    // Luis (ve todas) toma el chat de la B: así Ana tampoco podría tocarlo por ser suyo.
    let (s, v) = m
        .como(
            &m.luis.0,
            Method::POST,
            &format!("conversaciones/{b}/tomar"),
            None,
        )
        .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    let version: i32 = m
        .escalar(&format!(
            "SELECT version FROM conversaciones.conversaciones WHERE id = '{b}' AND estado = 'equipo'"
        ))
        .await;
    let leido = format!("SELECT leida_hasta::text FROM conversaciones.conversaciones WHERE id = '{b}'");
    let leida_antes: Option<String> = m.escalar(&leido).await;
    let mensajes = m.contar("mensajes", &format!("conversacion_id = '{b}'")).await;
    let auditoria = m.contar("auditoria", "true").await;
    for (ruta, cuerpo) in [
        (format!("conversaciones/{b}/tomar"), None),
        (
            format!("conversaciones/{b}/mensajes"),
            Some(json!({"contenido": "hola"})),
        ),
        (
            format!("conversaciones/{b}/pasar"),
            Some(json!({"a": m.luis.1, "nota": "te lo paso"})),
        ),
        (format!("conversaciones/{b}/devolver-al-bot"), None),
        (
            format!("conversaciones/{b}/resolver"),
            Some(json!({"motivo": "inscrito"})),
        ),
        (
            format!("conversaciones/{b}/notas"),
            Some(json!({"texto": "una nota"})),
        ),
        (format!("conversaciones/{b}/leido"), None),
    ] {
        let (s, v) = m.como(&m.ana.0, Method::POST, &ruta, cuerpo).await;
        assert_eq!(s, StatusCode::NOT_FOUND, "{ruta}: {v}");
    }
    // Nada cambió: mismo estado, versión, mensajes y filas de auditoría.
    assert_eq!(
        m.contar(
            "conversaciones",
            &format!("id = '{b}' AND estado = 'equipo' AND version = {version}"),
        )
        .await,
        1
    );
    assert_eq!(
        m.escalar::<Option<String>>(&leido).await,
        leida_antes,
        "no se marcó leído"
    );
    assert_eq!(
        m.contar("mensajes", &format!("conversacion_id = '{b}'")).await,
        mensajes
    );
    assert_eq!(m.contar("notas", "true").await, 0);
    assert_eq!(m.contar("auditoria", "true").await, auditoria);
    // Con su marca, Ana sí toma y marca leído (el de la A).
    for ruta in [
        format!("conversaciones/{}/tomar", x.chat_a),
        format!("conversaciones/{}/leido", x.chat_a),
    ] {
        let (s, v) = m.como(&m.ana.0, Method::POST, &ruta, None).await;
        assert!(
            s == StatusCode::OK || s == StatusCode::NO_CONTENT,
            "{ruta}: {s} {v}"
        );
    }
}

#[tokio::test]
async fn reenviar_un_mensaje_de_un_chat_de_otra_marca_da_404() {
    // Aceptación: 027-R2
    // Seguridad: quien tiene solo la marca A no reenvía un mensaje fallido de la B
    let Some(x) = marcado().await else { return };
    let m = &x.m;
    let (s, v) = m
        .como(
            &m.luis.0,
            Method::POST,
            &format!("conversaciones/{}/tomar", x.chat_b),
            None,
        )
        .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    let (s, enviado) = m
        .como(
            &m.luis.0,
            Method::POST,
            &format!("conversaciones/{}/mensajes", x.chat_b),
            Some(json!({"contenido": "hola"})),
        )
        .await;
    assert_eq!(s, StatusCode::CREATED, "{enviado}");
    let id = enviado["id"].as_str().unwrap().to_owned();
    // El bot de la B confirma que falló.
    m.del_bot_con(&x.numero_b.token, Method::POST, "cola-salida/arrendar", None)
        .await;
    let (s, v) = m
        .del_bot_con(
            &x.numero_b.token,
            Method::POST,
            &format!("cola-salida/{id}/confirmacion"),
            Some(json!({"estado": "fallido"})),
        )
        .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    let ruta = format!("mensajes/{id}/reenviar");
    let (s, v) = m.como(&m.ana.0, Method::POST, &ruta, None).await;
    assert_eq!(s, StatusCode::NOT_FOUND, "{v}");
    assert_eq!(
        m.contar(
            "salidas",
            &format!("mensaje_id = '{id}' AND estado = 'terminada'")
        )
        .await,
        1
    );
    // Quien sí ve la marca (Luis, que es el dueño del chat) lo reenvía.
    let (s, v) = m.como(&m.luis.0, Method::POST, &ruta, None).await;
    assert_eq!(s, StatusCode::OK, "{v}");
}

#[tokio::test]
async fn las_plantillas_de_un_numero_de_otra_marca_no_se_ven() {
    // Aceptación: 027-R1
    // Seguridad: las plantillas de un número de una marca que no se ve no salen de la lista
    let Some(x) = marcado().await else { return };
    let m = &x.m;
    m.sql(&format!(
        "INSERT INTO conversaciones.plantillas (empresa_id, canal_id, nombre, idioma, categoria, cuerpo, estado_meta)
         VALUES ('{}', '{}', 'de_la_b', 'es', 'utilidad', 'Hola desde la B', 'aprobada')",
        m.empresa, x.numero_b.linea
    ))
    .await;
    let (s, v) = m.como(&m.ana.0, Method::GET, "plantillas", None).await;
    let nombres: Vec<&str> = v
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["nombre"].as_str().unwrap())
        .collect();
    assert_eq!(s, StatusCode::OK);
    assert!(
        !nombres.contains(&"de_la_b") && nombres.contains(&"seguimiento"),
        "{nombres:?}"
    );
    let (_, v) = m.como(&m.luis.0, Method::GET, "plantillas", None).await;
    assert!(v.as_array().unwrap().iter().any(|p| p["nombre"] == "de_la_b"));
}

#[tokio::test]
async fn quitar_o_cambiar_las_marcas_cambia_lo_que_se_ve_en_el_siguiente_pedido() {
    // Aceptación: 027-A5
    let Some(x) = marcado().await else { return };
    let m = &x.m;
    let los_dos = ordenados(vec![x.chat_a.clone(), x.chat_b.clone()]);
    // Sin marcas asignadas, Ana ve todo.
    asignar(m, m.ana.1, &[]).await;
    let (_, v) = m.como(&m.ana.0, Method::GET, "conversaciones", None).await;
    assert_eq!(ids(&v, "id"), los_dos);
    // Con la marca B, ve solo el chat de la B.
    asignar(m, m.ana.1, &[x.b]).await;
    let (_, v) = m.como(&m.ana.0, Method::GET, "conversaciones", None).await;
    assert_eq!(ids(&v, "id"), vec![x.chat_b.clone()]);
}

#[tokio::test]
async fn la_api_del_bot_no_cambia_con_las_marcas_de_las_personas() {
    // Aceptación: 027-R6
    let Some(x) = marcado().await else { return };
    let m = &x.m;
    // El bot de la B (marca que Ana no ve) sigue registrando mensajes y pidiendo pases, y el bot de la A también.
    let (s, v) = m
        .del_bot_con(
            &x.numero_b.token,
            Method::POST,
            "mensajes-entrantes",
            Some(json!({"telefono_contacto": telefono(), "contenido": "Hola", "id_externo": externo()})),
        )
        .await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    let (s, _) = m.entrante(&telefono(), &externo(), None).await;
    assert_eq!(s, StatusCode::CREATED);
}
