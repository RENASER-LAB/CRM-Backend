//! Filtro por marca (spec 028, ABAC) en chats y seguimiento contra PostgreSQL de verdad y la aplicación completa: quien tiene
//! marcas asignadas solo ve y toca lo de esas marcas (404 en lo demás), quien no tiene ninguna asignada, Gerencia y el Administrador
//! ven todo, y un número sin marca lo ve todo el que ve chats. Cada prueba lleva el id de su escenario (`028-A#` o `028-R#`); las de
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

/// Le pone marca a un número, como dueño de las tablas: la marca de un número es la de su canal, que es donde la lee el filtro.
async fn marcar_numero(m: &Mundo, linea: Uuid, marca: Option<Uuid>) {
    let valor = marca.map_or("NULL".to_owned(), |u| format!("'{u}'"));
    m.sql(&format!(
        "UPDATE conversaciones.canales SET marca_id = {valor} WHERE id = '{linea}'"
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

/// Un contacto escribe a ese número: abre un chat y queda `esperando`.
async fn chat_esperando_en(m: &Mundo, n: &Numero) -> String {
    let r = m
        .recibir_en(n.linea, &telefono(), &externo(), None)
        .await
        .unwrap();
    assert!(r.chat_nuevo);
    r.conversacion.valor().to_string()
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
    // Aceptación: 028-A1, 028-A5, 028-A6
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
    // Aceptación: 028-A2, 028-A3, 028-A5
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
    // Aceptación: 028-A4, 028-R2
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
    // Aceptación: 028-R2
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
    // Quien envía (todavía no existe) lo dejaría fallido: aquí lo hace el dueño de las tablas.
    m.sql(&format!(
        "UPDATE conversaciones.mensajes SET estado_entrega = 'fallido' WHERE id = '{id}';
         UPDATE conversaciones.salidas SET estado = 'terminada' WHERE mensaje_id = '{id}'"
    ))
    .await;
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
    // Aceptación: 028-R1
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
    // Aceptación: 028-A5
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
async fn la_recepcion_de_mensajes_no_cambia_con_las_marcas_de_las_personas() {
    // Aceptación: 028-R6
    let Some(x) = marcado().await else { return };
    let m = &x.m;
    // Un contacto escribe al número de la B (marca que Ana no ve) y al de la A: los dos se registran.
    let r = m
        .recibir_en(x.numero_b.linea, &telefono(), &externo(), None)
        .await
        .unwrap();
    assert!(r.chat_nuevo);
    let (s, _) = m.entrante(&telefono(), &externo(), None).await;
    assert_eq!(s, StatusCode::CREATED);
}

// ---------------------------------------------------------------------------------------------------------------------
// Seguimiento

/// Las oportunidades de seguimiento de la misma empresa: una de la marca A y otra de la B, las dos de Ana y ya atendidas (así su
/// primera tarea ya venció y sale en «tareas de hoy»). Luis (Coordinación, que ve toda la empresa) y Ana quedan con solo la marca A.
struct Seguimiento {
    m: Mundo,
    a: Uuid,
    b: Uuid,
    opp_a: String,
    opp_b: String,
    tarea_b: String,
}

/// `GET` o comando con cuerpo en las rutas de seguimiento, como ese token.
async fn seg(
    m: &Mundo,
    token: &str,
    metodo: Method,
    resto: &str,
    cuerpo: Option<Value>,
) -> (StatusCode, Value) {
    m.como(token, metodo, &format!("seguimiento/{resto}"), cuerpo)
        .await
}

/// Abre una oportunidad en esa marca para Ana, como Gerencia, y devuelve su id y el de su primera tarea.
async fn abrir_para_ana(m: &Mundo, marca: Uuid) -> (String, String) {
    let (s, v) = seg(
        m,
        &m.gerencia.0,
        Method::POST,
        "oportunidades",
        Some(json!({"telefono": telefono(), "marca_id": marca, "asesor_id": m.ana.1})),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    let id = v["oportunidad"]["id"].as_str().unwrap().to_owned();
    let (s, v2) = seg(
        m,
        &m.gerencia.0,
        Method::POST,
        "interacciones",
        Some(json!({"oportunidad_id": id, "tipo": "llamada", "texto": "Contesté"})),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED, "{v2}");
    (id, v["tareas"][0]["id"].as_str().unwrap().to_owned())
}

async fn seguimiento_marcado() -> Option<Seguimiento> {
    let m = Mundo::montar().await?;
    let (a, b) = (crear_marca(&m, "Escuela").await, crear_marca(&m, "Kelin").await);
    asignar(&m, m.luis.1, &[a]).await;
    asignar(&m, m.ana.1, &[a]).await;
    let (opp_a, _) = abrir_para_ana(&m, a).await;
    let (opp_b, tarea_b) = abrir_para_ana(&m, b).await;
    Some(Seguimiento {
        m,
        a,
        b,
        opp_a,
        opp_b,
        tarea_b,
    })
}

/// Los ids de oportunidades de las seis columnas del kanban.
fn del_kanban(k: &Value) -> Vec<String> {
    let mut todas: Vec<String> = k["etapas"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|c| c["oportunidades"].as_array().unwrap().iter())
        .map(|o| o["id"].as_str().unwrap().to_owned())
        .collect();
    todas.sort();
    todas
}

#[tokio::test]
async fn la_bandeja_el_kanban_las_tareas_el_resumen_y_el_rendimiento_solo_cuentan_las_marcas_que_se_ven() {
    // Aceptación: 028-A7, 028-A10, 028-R3
    // Seguridad: quien tiene solo la marca A no ve ni cuenta lo de la B en ninguna lectura de seguimiento
    let Some(x) = seguimiento_marcado().await else {
        return;
    };
    let m = &x.m;
    let los_dos = ordenados(vec![x.opp_a.clone(), x.opp_b.clone()]);
    let solo_a = vec![x.opp_a.clone()];
    // Luis (ve toda la empresa, pero solo la marca A) y Gerencia (todas).
    for (token, esperadas, cuantas) in [
        (&m.luis.0, &solo_a, 1),
        (&m.gerencia.0, &los_dos, 2),
        (&m.admin.0, &los_dos, 2),
    ] {
        let (s, v) = seg(m, token, Method::GET, "leads", None).await;
        assert_eq!(
            (s, ids(&v, "id")),
            (StatusCode::OK, esperadas.clone()),
            "bandeja: {v}"
        );
        assert_eq!(
            v["pestanas"]["todos"],
            json!(cuantas),
            "las pestañas cuentan solo lo visible: {v}"
        );
        let (_, v) = seg(m, token, Method::GET, "kanban", None).await;
        assert_eq!(del_kanban(&v), *esperadas, "kanban: {v}");
        assert_eq!(
            v["etapas"][0]["total"],
            json!(cuantas),
            "el total de la columna: {v}"
        );
        let (_, v) = seg(m, token, Method::GET, "tareas-hoy", None).await;
        let hoy: Vec<&str> = v
            .as_array()
            .unwrap()
            .iter()
            .map(|t| t["oportunidad_id"].as_str().unwrap())
            .collect();
        assert_eq!(hoy.len(), cuantas, "tareas de hoy: {v}");
        assert!(hoy.contains(&x.opp_a.as_str()));
        let (_, v) = seg(m, token, Method::GET, "resumen", None).await;
        assert_eq!(v["porcentaje_contactados"], json!(100), "resumen: {v}");
        let (_, v) = seg(m, token, Method::GET, "rendimiento", None).await;
        let de_ana = v
            .as_array()
            .unwrap()
            .iter()
            .find(|f| f["asesor_id"] == json!(m.ana.1))
            .unwrap();
        assert_eq!(de_ana["asignados"], json!(cuantas), "rendimiento: {v}");
    }
    // La ficha: la de la A, 200; la de la B, 404; Gerencia ve las dos.
    let (s, _) = seg(
        m,
        &m.luis.0,
        Method::GET,
        &format!("oportunidades/{}", x.opp_a),
        None,
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let (s, v) = seg(
        m,
        &m.luis.0,
        Method::GET,
        &format!("oportunidades/{}", x.opp_b),
        None,
    )
    .await;
    assert_eq!(s, StatusCode::NOT_FOUND, "{v}");
    let (s, _) = seg(
        m,
        &m.gerencia.0,
        Method::GET,
        &format!("oportunidades/{}", x.opp_b),
        None,
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    // El filtro por marca que ya existía sigue funcionando junto con las marcas visibles.
    let (_, v) = seg(
        m,
        &m.gerencia.0,
        Method::GET,
        &format!("leads?marca_id={}", x.b),
        None,
    )
    .await;
    assert_eq!(ids(&v, "id"), vec![x.opp_b.clone()]);
    let (_, v) = seg(
        m,
        &m.luis.0,
        Method::GET,
        &format!("leads?marca_id={}", x.b),
        None,
    )
    .await;
    assert!(
        v["datos"].as_array().unwrap().is_empty(),
        "pedir la marca B no la revela: {v}"
    );
}

#[tokio::test]
async fn una_oportunidad_de_otra_marca_no_se_mueve_ni_se_reasigna_ni_se_anota_y_no_cambia() {
    // Aceptación: 028-A8, 028-R4
    // Seguridad: quien tiene solo la marca A no mueve, no reasigna, no marca tareas ni anota en una oportunidad de la B
    let Some(x) = seguimiento_marcado().await else {
        return;
    };
    let m = &x.m;
    let tabla = |t: &str, donde: &str| format!("SELECT count(*) FROM seguimiento.{t} WHERE {donde}");
    let antes_interacciones: i64 = m
        .escalar(&tabla(
            "interacciones",
            &format!("oportunidad_id = '{}'", x.opp_b),
        ))
        .await;
    let antes_auditoria: i64 = m.escalar(&tabla("auditoria", "true")).await;
    let version: i32 = m
        .escalar(&format!(
            "SELECT version FROM seguimiento.oportunidades WHERE id = '{}'",
            x.opp_b
        ))
        .await;
    for (metodo, ruta, cuerpo) in [
        (
            Method::PATCH,
            format!("oportunidades/{}/etapa", x.opp_b),
            Some(json!({"version": version, "etapa": "contactado"})),
        ),
        (
            Method::PATCH,
            format!("oportunidades/{}/asesor", x.opp_b),
            Some(json!({"version": version, "asesor_id": m.luis.1})),
        ),
        (Method::POST, format!("tareas/{}/hecha", x.tarea_b), None),
        (
            Method::POST,
            "interacciones".to_owned(),
            Some(json!({"oportunidad_id": x.opp_b, "tipo": "nota", "texto": "no debería entrar"})),
        ),
    ] {
        let (s, v) = seg(m, &m.luis.0, metodo, &ruta, cuerpo).await;
        assert_eq!(s, StatusCode::NOT_FOUND, "{ruta}: {v}");
    }
    // Nada cambió.
    let despues: i32 = m
        .escalar(&format!(
            "SELECT version FROM seguimiento.oportunidades WHERE id = '{}'",
            x.opp_b
        ))
        .await;
    assert_eq!(despues, version);
    let (etapa, asesor): (String, Uuid) = (
        m.escalar(&format!(
            "SELECT etapa FROM seguimiento.oportunidades WHERE id = '{}'",
            x.opp_b
        ))
        .await,
        m.escalar(&format!(
            "SELECT asesor_id FROM seguimiento.oportunidades WHERE id = '{}'",
            x.opp_b
        ))
        .await,
    );
    assert_eq!((etapa.as_str(), asesor), ("nuevo", m.ana.1));
    assert_eq!(
        m.escalar::<i64>(&tabla(
            "interacciones",
            &format!("oportunidad_id = '{}'", x.opp_b)
        ))
        .await,
        antes_interacciones
    );
    assert_eq!(
        m.escalar::<i64>(&tabla("auditoria", "true")).await,
        antes_auditoria
    );
    assert_eq!(
        m.escalar::<i64>(&tabla(
            "tareas",
            &format!("id = '{}' AND hecha_en IS NOT NULL", x.tarea_b)
        ))
        .await,
        0
    );
    // Con su marca sí (la de la A), y Gerencia (todas) mueve la de la B.
    let (s, v) = seg(
        m,
        &m.luis.0,
        Method::PATCH,
        &format!("oportunidades/{}/etapa", x.opp_a),
        Some(json!({"version": 1, "etapa": "contactado"})),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    let (s, v) = seg(
        m,
        &m.gerencia.0,
        Method::PATCH,
        &format!("oportunidades/{}/etapa", x.opp_b),
        Some(json!({"version": version, "etapa": "contactado"})),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{v}");
}

#[tokio::test]
async fn crear_una_oportunidad_en_una_marca_que_no_se_ve_da_404_y_en_la_suya_201() {
    // Aceptación: 028-A9, 028-R4
    // Seguridad: quien tiene solo la marca A no abre oportunidades en la B ni deja un contacto
    let Some(x) = seguimiento_marcado().await else {
        return;
    };
    let m = &x.m;
    let tel = telefono();
    let (s, v) = seg(
        m,
        &m.luis.0,
        Method::POST,
        "oportunidades",
        Some(json!({"telefono": tel, "marca_id": x.b})),
    )
    .await;
    assert_eq!(s, StatusCode::NOT_FOUND, "{v}");
    let (s, v) = m
        .como(
            &m.luis.0,
            Method::GET,
            &format!("contactos?q={}", tel.trim_start_matches('+')),
            None,
        )
        .await;
    assert_eq!(
        (s, v["datos"].as_array().map(Vec::len)),
        (StatusCode::OK, Some(0)),
        "ni el contacto: {v}"
    );
    let (s, v) = seg(
        m,
        &m.luis.0,
        Method::POST,
        "oportunidades",
        Some(json!({"telefono": tel, "marca_id": x.a})),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    // Quitarle las marcas a Luis le devuelve todas.
    asignar(m, m.luis.1, &[]).await;
    let (s, v) = seg(
        m,
        &m.luis.0,
        Method::POST,
        "oportunidades",
        Some(json!({"telefono": telefono(), "marca_id": x.b})),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
}

#[tokio::test]
async fn no_se_le_pasa_un_chat_a_quien_no_ve_su_marca_y_la_lista_de_asesores_lo_respeta() {
    // Aceptación: 028-R7, 028-A11
    // Seguridad: pasar un chat de la B a quien solo ve la A da 422 y no cambia nada; la lista del chat no la ofrece
    let Some(x) = marcado().await else { return };
    let m = &x.m;
    let b = &x.chat_b;
    // Luis (ve todas) toma el chat de la B.
    let (s, v) = m
        .como(
            &m.luis.0,
            Method::POST,
            &format!("conversaciones/{b}/tomar"),
            None,
        )
        .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    let auditoria = m.contar("auditoria", "true").await;
    // Pasárselo a Ana (solo A): 422 en `a`, y el chat sigue de Luis.
    let (s, v) = m
        .como(
            &m.luis.0,
            Method::POST,
            &format!("conversaciones/{b}/pasar"),
            Some(json!({"a": m.ana.1, "nota": "te lo paso"})),
        )
        .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{v}");
    assert_eq!(v["error"]["campo"], "a", "{v}");
    assert_eq!(
        m.contar(
            "conversaciones",
            &format!("id = '{b}' AND asesor_id = '{}'", m.luis.1)
        )
        .await,
        1
    );
    assert_eq!(m.contar("auditoria", "true").await, auditoria);
    // La lista del chat de la B no trae a Ana; la del de la A, sí; sin chat, también.
    let con_chat = |chat: &str| format!("asesores?chat={chat}");
    let (s, v) = m.como(&m.luis.0, Method::GET, &con_chat(b), None).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    let de_b = ids(&v, "id");
    assert!(
        de_b.contains(&m.luis.1.to_string()) && !de_b.contains(&m.ana.1.to_string()),
        "{v}"
    );
    let (_, v) = m.como(&m.luis.0, Method::GET, &con_chat(&x.chat_a), None).await;
    assert!(ids(&v, "id").contains(&m.ana.1.to_string()), "{v}");
    let (_, v) = m.como(&m.luis.0, Method::GET, "asesores", None).await;
    assert!(ids(&v, "id").contains(&m.ana.1.to_string()), "{v}");
    // Quien no ve la marca del chat no lo encuentra (404), y uno inventado tampoco.
    let (s, _) = m.como(&m.ana.0, Method::GET, &con_chat(b), None).await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    let (s, _) = m
        .como(
            &m.luis.0,
            Method::GET,
            &con_chat(&Uuid::new_v4().to_string()),
            None,
        )
        .await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    // Con la marca B asignada a Ana, sí se le puede pasar.
    asignar(m, m.ana.1, &[x.a, x.b]).await;
    let (s, v) = m
        .como(
            &m.luis.0,
            Method::POST,
            &format!("conversaciones/{b}/pasar"),
            Some(json!({"a": m.ana.1, "nota": "ahora sí"})),
        )
        .await;
    assert_eq!(s, StatusCode::OK, "{v}");
}

/// Los textos de las notas del detalle de un chat, ordenados.
fn textos_de_notas(v: &Value) -> Vec<String> {
    ordenados(
        v["notas"]
            .as_array()
            .unwrap()
            .iter()
            .map(|n| n["texto"].as_str().unwrap().to_owned())
            .collect(),
    )
}

#[tokio::test]
async fn las_notas_de_un_chat_solo_las_ve_quien_ve_la_marca_de_ese_chat() {
    // Aceptación: 028-R8, 028-A12
    // Seguridad: el mismo contacto escribe a la A y a la B; quien ve solo la A no lee en su chat la nota escrita desde la B
    let Some(x) = marcado().await else { return };
    let m = &x.m;
    let tel = telefono();
    let en_a = m.recibir_en(m.linea, &tel, &externo(), None).await.unwrap();
    let en_b = m
        .recibir_en(x.numero_b.linea, &tel, &externo(), None)
        .await
        .unwrap();
    let (chat_a, chat_b) = (
        en_a.conversacion.valor().to_string(),
        en_b.conversacion.valor().to_string(),
    );
    let contactos: i64 = m
        .escalar(&format!(
            "SELECT count(DISTINCT contacto_id) FROM conversaciones.conversaciones WHERE id IN ('{chat_a}', '{chat_b}')"
        ))
        .await;
    assert_eq!(contactos, 1, "los dos chats son del mismo contacto");
    // Luis (ve todas) deja una nota desde cada chat.
    for (chat, texto) in [(&chat_a, "nota de la A"), (&chat_b, "nota de la B")] {
        let (s, v) = m
            .como(
                &m.luis.0,
                Method::POST,
                &format!("conversaciones/{chat}/notas"),
                Some(json!({"texto": texto})),
            )
            .await;
        assert_eq!(s, StatusCode::CREATED, "{v}");
    }
    let leer = |token: &str, chat: &str| {
        let ruta = format!("conversaciones/{chat}");
        let token = token.to_owned();
        async move { m.como(&token, Method::GET, &ruta, None).await }
    };
    // Ana (solo A) ve en el chat de la A únicamente la nota de la A.
    let (s, v) = leer(&m.ana.0, &chat_a).await;
    assert_eq!(
        (s, textos_de_notas(&v)),
        (StatusCode::OK, vec!["nota de la A".to_owned()]),
        "{v}"
    );
    // Quien ve todas (Luis, Gerencia, el Administrador) las lee las dos en cualquiera de los dos chats.
    let las_dos = vec!["nota de la A".to_owned(), "nota de la B".to_owned()];
    for token in [&m.luis.0, &m.gerencia.0, &m.admin.0] {
        for chat in [&chat_a, &chat_b] {
            let (s, v) = leer(token, chat).await;
            assert_eq!((s, textos_de_notas(&v)), (StatusCode::OK, las_dos.clone()), "{v}");
        }
    }
    // Con la marca B asignada, Ana también lee la de la B.
    asignar(m, m.ana.1, &[x.a, x.b]).await;
    let (_, v) = leer(&m.ana.0, &chat_a).await;
    assert_eq!(textos_de_notas(&v), las_dos);
}

#[tokio::test]
async fn no_se_le_asigna_una_oportunidad_a_quien_no_ve_su_marca() {
    // Aceptación: 028-R7, 028-A11
    // Seguridad: reasignar a quien solo ve la A una oportunidad de la B da 422 en `asesor_id` y no cambia nada
    let Some(x) = seguimiento_marcado().await else {
        return;
    };
    let m = &x.m;
    let version = |opp: &str| format!("SELECT version FROM seguimiento.oportunidades WHERE id = '{opp}'");
    let asesor = |opp: &str| format!("SELECT asesor_id FROM seguimiento.oportunidades WHERE id = '{opp}'");
    let (v_b, auditoria): (i32, i64) = (
        m.escalar(&version(&x.opp_b)).await,
        m.escalar("SELECT count(*) FROM seguimiento.auditoria").await,
    );
    // Luis solo ve la A: Gerencia no puede dejarle la oportunidad de la B.
    let ruta_b = format!("oportunidades/{}/asesor", x.opp_b);
    let (s, v) = seg(
        m,
        &m.gerencia.0,
        Method::PATCH,
        &ruta_b,
        Some(json!({"version": v_b, "asesor_id": m.luis.1})),
    )
    .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{v}");
    assert_eq!(v["error"]["campo"], "asesor_id", "{v}");
    assert_eq!(m.escalar::<i32>(&version(&x.opp_b)).await, v_b);
    assert_eq!(m.escalar::<Uuid>(&asesor(&x.opp_b)).await, m.ana.1);
    assert_eq!(
        m.escalar::<i64>("SELECT count(*) FROM seguimiento.auditoria")
            .await,
        auditoria
    );
    // Con una versión vieja y un asesor que no la ve, también 422 (no revela la versión de lo que no se puede asignar).
    let (s, _) = seg(
        m,
        &m.gerencia.0,
        Method::PATCH,
        &ruta_b,
        Some(json!({"version": v_b + 7, "asesor_id": m.luis.1})),
    )
    .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    // La de la A sí se le puede dejar; y a quien ve todas (Gerencia), la de la B.
    let v_a: i32 = m.escalar(&version(&x.opp_a)).await;
    let (s, v) = seg(
        m,
        &m.gerencia.0,
        Method::PATCH,
        &format!("oportunidades/{}/asesor", x.opp_a),
        Some(json!({"version": v_a, "asesor_id": m.luis.1})),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    let (s, v) = seg(
        m,
        &m.gerencia.0,
        Method::PATCH,
        &ruta_b,
        Some(json!({"version": v_b, "asesor_id": m.gerencia.1})),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{v}");
}
