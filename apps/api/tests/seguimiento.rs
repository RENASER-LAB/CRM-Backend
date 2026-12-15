//! Seguimiento (spec 018) contra PostgreSQL de verdad: las rutas con la app completa, el estado de atención calculado por la
//! base (cruzado con el del dominio), la visibilidad por asesor, la seguridad por fila y los privilegios de `crm_app` directo en
//! la base, la auditoría y la API del bot. Cada prueba lleva el id de su escenario (`018-A#`). Las de seguridad se demostraron
//! rompiendo a propósito lo que protegen: la evidencia está en la entrega de la pieza.
//!
//! Necesitan la base de prueba (`TEST_DATABASE_URL` y `TEST_DATABASE_URL_MIGRACIONES`); sin ella se saltan, salvo con
//! `EXIGIR_BD=1` (lo pone `scripts/verificar.sh`).
#![allow(clippy::unwrap_used)]

mod comun;

use axum::Router;
use axum::http::{Method, StatusCode};
use comun::{agregar, app_con, correo, crear_empresa, pedir, pedir_como};
use kernel::EmpresaId;
use plataforma::bd::transaccion_de;
use serde_json::{Value, json};
use sqlx::PgPool;
use std::collections::HashMap;
use time::format_description::well_known::Rfc3339;
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

async fn app() -> Option<(Router, PgPool)> {
    app_con(comun::keycloak().await).await
}

/// El código de error de PostgreSQL de una sentencia que falló (`None` si no falló o no fue de la base).
fn codigo<T>(r: Result<T, sqlx::Error>) -> Option<String> {
    match r {
        Err(sqlx::Error::Database(d)) => d.code().map(|c| c.into_owned()),
        _ => None,
    }
}

fn uuid(texto: &str) -> Uuid {
    Uuid::parse_str(texto).unwrap()
}

/// Una empresa con una persona de cada rol base y una segunda de Atención al cliente. Cada token es el de esa persona y cada
/// `*_id` es su id de persona (el que usa `asesor_id`).
struct Equipo {
    empresa: String,
    marca: Uuid,
    admin: String,
    gerencia: String,
    marketing: String,
    coordinacion: String,
    ana: String,
    ana_id: String,
    beto: String,
    beto_id: String,
}

async fn equipo(app: &Router) -> Equipo {
    let empresa = crear_empresa(app).await["id"].as_str().unwrap().to_owned();
    let mut tokens = Vec::new();
    let mut ids = Vec::new();
    for rol in [
        "Administrador",
        "Gerencia",
        "Marketing",
        "Coordinación de marketing",
        "Atención al cliente",
        "Atención al cliente",
    ] {
        let c = correo("persona");
        ids.push(agregar(app, &empresa, &c, rol).await);
        tokens.push(format!("persona:{c}"));
    }
    let (mut t, mut i) = (tokens.into_iter(), ids.into_iter());
    let (admin, gerencia, marketing, coordinacion, ana, beto) = (
        t.next().unwrap(),
        t.next().unwrap(),
        t.next().unwrap(),
        t.next().unwrap(),
        t.next().unwrap(),
        t.next().unwrap(),
    );
    let (_, _, _, _, ana_id, beto_id) = (
        i.next(),
        i.next(),
        i.next(),
        i.next(),
        i.next().unwrap(),
        i.next().unwrap(),
    );
    Equipo {
        empresa,
        marca: Uuid::new_v4(),
        admin,
        gerencia,
        marketing,
        coordinacion,
        ana,
        ana_id,
        beto,
        beto_id,
    }
}

/// La raíz de las rutas de seguimiento de una empresa.
fn base(empresa: &str) -> String {
    format!("/v1/empresas/{empresa}/seguimiento")
}

/// Un teléfono E.164 distinto cada vez, para no chocar con otras pruebas en la misma empresa.
fn telefono(n: u32) -> String {
    format!("+5197{n:07}")
}

/// Abre una oportunidad como el token dado y devuelve la respuesta completa; falla si no responde 201.
async fn abrir(app: &Router, token: &str, e: &Equipo, tel: &str) -> Value {
    let cuerpo = json!({"telefono": tel, "marca_id": e.marca});
    let (s, r, _) = pedir_como(
        app,
        Some(token),
        Method::POST,
        &format!("{}/oportunidades", base(&e.empresa)),
        Some(cuerpo),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED, "{r}");
    r
}

/// El id de la oportunidad que devolvió `abrir`.
fn id_de(r: &Value) -> String {
    r["oportunidad"]["id"].as_str().unwrap().to_owned()
}

/// Un `GET` como el token dado.
async fn leer(app: &Router, token: &str, ruta: &str) -> (StatusCode, Value) {
    let (s, v, _) = pedir_como(app, Some(token), Method::GET, ruta, None).await;
    (s, v)
}

/// Un `PATCH` o `POST` con cuerpo como el token dado.
async fn mandar(app: &Router, token: &str, metodo: Method, ruta: &str, cuerpo: Value) -> (StatusCode, Value) {
    let (s, v, _) = pedir_como(app, Some(token), metodo, ruta, Some(cuerpo)).await;
    (s, v)
}

/// Los ids de una lista de oportunidades (la bandeja o una columna), en su orden.
fn ids(lista: &Value) -> Vec<String> {
    lista
        .as_array()
        .unwrap()
        .iter()
        .map(|l| l["id"].as_str().unwrap().to_owned())
        .collect()
}

/// Corre una sentencia como la app (`crm_app` con la empresa fijada) sobre una fila, con un número opcional.
async fn mutar(pool: &PgPool, empresa: &str, sql: &'static str, id: &str, n: Option<i32>) {
    let mut tx = transaccion_de(pool, EmpresaId::desde(uuid(empresa)))
        .await
        .unwrap();
    let q = sqlx::query(sql).bind(uuid(id));
    let q = if let Some(n) = n { q.bind(n) } else { q };
    q.execute(&mut *tx).await.unwrap();
    tx.commit().await.unwrap();
}

/// Hace que la oportunidad haya ingresado hace `n` minutos.
const ENVEJECER: &str =
    "UPDATE seguimiento.oportunidades SET creado_en = now() - make_interval(mins => $2) WHERE id = $1";
/// La marca como atendida `n` minutos después de su ingreso.
const ATENDER: &str =
    "UPDATE seguimiento.oportunidades SET atendido_en = creado_en + make_interval(mins => $2) WHERE id = $1";
/// Pone el vencimiento de todas sus tareas pendientes dentro de `n` minutos (negativo, ya vencidas).
const TAREAS_EN: &str = "UPDATE seguimiento.tareas SET vence_en = now() + make_interval(mins => $2) WHERE oportunidad_id = $1 AND hecha_en IS NULL";
/// Pone el vencimiento de todas sus tareas pendientes al final de hoy en Lima (menos un segundo): ni vencidas ni de otro día.
const TAREAS_AL_FINAL_DE_HOY: &str = "UPDATE seguimiento.tareas SET
        vence_en = ((date_trunc('day', now() AT TIME ZONE 'America/Lima') + interval '1 day') AT TIME ZONE 'America/Lima')
                   - interval '1 second'
    WHERE oportunidad_id = $1 AND hecha_en IS NULL";
/// Cierra la oportunidad como cliente.
const COMO_CLIENTE: &str = "UPDATE seguimiento.oportunidades SET etapa = 'cliente' WHERE id = $1";
/// Pasa la oportunidad a inscrito.
const COMO_INSCRITA: &str = "UPDATE seguimiento.oportunidades SET etapa = 'inscrito' WHERE id = $1";

/// Cuántas filas tiene la tabla para esa empresa, leídas como la app (`crm_app` con la empresa fijada).
async fn contar(pool: &PgPool, empresa: &str, tabla: &'static str) -> i64 {
    let mut tx = transaccion_de(pool, EmpresaId::desde(uuid(empresa)))
        .await
        .unwrap();
    let n: i64 = sqlx::query_scalar(sqlx::AssertSqlSafe(format!("SELECT count(*) FROM {tabla}")))
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    tx.rollback().await.unwrap();
    n
}

/// Las filas de auditoría de seguimiento de una empresa, de la más vieja a la más nueva:
/// `(accion, entidad, entidad_id, actor_tipo, usuario_id, id_pedido, cambios como texto)`.
type FilaAuditoria = (
    String,
    String,
    Option<Uuid>,
    String,
    Option<Uuid>,
    Option<String>,
    Option<String>,
);
async fn auditoria(pool: &PgPool, empresa: &str) -> Vec<FilaAuditoria> {
    let mut tx = transaccion_de(pool, EmpresaId::desde(uuid(empresa)))
        .await
        .unwrap();
    let filas = sqlx::query_as(
        "SELECT accion, entidad, entidad_id, actor_tipo, usuario_id, id_pedido, cambios::text
         FROM seguimiento.auditoria WHERE empresa_id = $1 ORDER BY creado_en, id",
    )
    .bind(uuid(empresa))
    .fetch_all(&mut *tx)
    .await
    .unwrap();
    tx.rollback().await.unwrap();
    filas
}

fn instante(v: &Value) -> OffsetDateTime {
    OffsetDateTime::parse(v.as_str().unwrap(), &Rfc3339).unwrap()
}

// ---------------------------------------------------------------------------------------------------------------------
// Crear y la cadencia.

#[tokio::test]
async fn crear_responde_201_con_location_en_nuevo_con_su_cadencia_y_su_historial() {
    // Aceptación: 018-A1 y 018-A2
    let Some((app, pool)) = app().await else { return };
    let e = equipo(&app).await;
    let r = abrir(&app, &e.ana, &e, &telefono(1)).await;
    let o = &r["oportunidad"];
    assert_eq!(
        (o["etapa"].as_str(), o["version"].as_i64()),
        (Some("nuevo"), Some(1))
    );
    assert_eq!(o["asesor_id"], json!(e.ana_id), "la atiende quien la crea");
    assert_eq!(o["atendido_en"], Value::Null);
    assert_eq!(r["contacto"]["telefono"], json!(telefono(1)));
    let id = id_de(&r);
    // Location apunta a su ficha.
    let (s, _, _) = pedir_como(
        &app,
        Some(&e.ana),
        Method::POST,
        &format!("{}/oportunidades", base(&e.empresa)),
        Some(json!({"telefono": telefono(2), "marca_id": e.marca})),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED);
    let (s, ficha) = leer(&app, &e.ana, &format!("{}/oportunidades/{id}", base(&e.empresa))).await;
    assert_eq!(s, StatusCode::OK, "{ficha}");
    // La cadencia: días 0, 1, 3 y 7 desde el ingreso, por whatsapp, llamada, whatsapp y whatsapp.
    let tareas = r["tareas"].as_array().unwrap();
    let pasos: Vec<_> = tareas
        .iter()
        .map(|t| (t["paso_cadencia"].as_i64().unwrap(), t["canal"].as_str().unwrap()))
        .collect();
    assert_eq!(
        pasos,
        vec![(0, "whatsapp"), (1, "llamada"), (3, "whatsapp"), (7, "whatsapp")]
    );
    let ingreso = instante(&o["ingreso"]);
    let dias: Vec<_> = tareas
        .iter()
        .map(|t| (instante(&t["vence_en"]) - ingreso).whole_days())
        .collect();
    assert_eq!(dias, vec![0, 1, 3, 7]);
    assert!(tareas.iter().all(|t| t["hecha_en"].is_null()));
    // Una fila de historial en `nuevo` y la auditoría de crear.
    assert_eq!(
        contar(&pool, &e.empresa, "seguimiento.oportunidad_etapas").await,
        2,
        "una por oportunidad creada"
    );
    assert_eq!(contar(&pool, &e.empresa, "seguimiento.tareas").await, 8);
}

#[tokio::test]
async fn el_origen_guarda_su_lead_y_dos_marcas_de_la_misma_persona_comparten_el_contacto() {
    // Aceptación: 018-A3
    let Some((app, pool)) = app().await else { return };
    let e = equipo(&app).await;
    let ruta = format!("{}/oportunidades", base(&e.empresa));
    let primera = abrir(&app, &e.ana, &e, &telefono(1)).await;
    let cuerpo = json!({"telefono": "+51 970 000 001", "marca_id": Uuid::new_v4(), "origen": "landing", "asesor_id": e.beto_id});
    let (s, segunda) = mandar(&app, &e.gerencia, Method::POST, &ruta, cuerpo).await;
    assert_eq!(s, StatusCode::CREATED, "{segunda}");
    assert_eq!(
        primera["contacto"]["id"], segunda["contacto"]["id"],
        "la misma persona, un solo contacto"
    );
    assert_eq!(segunda["oportunidad"]["asesor_id"], json!(e.beto_id));
    assert_eq!(
        contar(&pool, &e.empresa, "seguimiento.leads").await,
        1,
        "solo la segunda dijo su origen"
    );
    let (_, ficha) = leer(&app, &e.gerencia, &format!("{ruta}/{}", id_de(&segunda))).await;
    assert_eq!(ficha["origen"], json!("landing"));
    let (_, sin) = leer(&app, &e.gerencia, &format!("{ruta}/{}", id_de(&primera))).await;
    assert_eq!(sin["origen"], Value::Null);
}

// ---------------------------------------------------------------------------------------------------------------------
// El estado calculado, la bandeja y su orden.

/// Arma seis oportunidades de Ana, una por cada caso del estado, y devuelve sus ids por nombre.
async fn seis_casos(app: &Router, pool: &PgPool, e: &Equipo) -> HashMap<&'static str, String> {
    let mut m = HashMap::new();
    for (n, nombre) in ["alerta", "reciente", "vencida", "hoy", "al_dia", "cerrada"]
        .into_iter()
        .enumerate()
    {
        let r = abrir(app, &e.ana, e, &telefono(100 + n as u32)).await;
        m.insert(nombre, id_de(&r));
    }
    let emp = &e.empresa;
    // Sin atender hace 20 minutos (en alerta) y recién llegada (sin alerta).
    mutar(pool, emp, ENVEJECER, &m["alerta"], Some(20)).await;
    // Atendida con su tarea vencida hace 90 minutos.
    mutar(pool, emp, ATENDER, &m["vencida"], Some(5)).await;
    mutar(pool, emp, TAREAS_EN, &m["vencida"], Some(-90)).await;
    // Atendida con su tarea para más tarde hoy.
    mutar(pool, emp, ATENDER, &m["hoy"], Some(5)).await;
    mutar(pool, emp, TAREAS_AL_FINAL_DE_HOY, &m["hoy"], None).await;
    // Atendida con su tarea dentro de tres días.
    mutar(pool, emp, ATENDER, &m["al_dia"], Some(5)).await;
    mutar(pool, emp, TAREAS_EN, &m["al_dia"], Some(3 * 24 * 60)).await;
    // Cerrada, con una tarea vencida: nada que atender.
    mutar(pool, emp, ATENDER, &m["cerrada"], Some(5)).await;
    mutar(pool, emp, TAREAS_EN, &m["cerrada"], Some(-90)).await;
    mutar(pool, emp, COMO_CLIENTE, &m["cerrada"], None).await;
    m
}

#[tokio::test]
async fn la_bandeja_calcula_el_estado_la_alerta_y_el_orden() {
    // Aceptación: 018-A4 y 018-A5
    let Some((app, pool)) = app().await else { return };
    let e = equipo(&app).await;
    let m = seis_casos(&app, &pool, &e).await;
    let (s, b) = leer(&app, &e.ana, &format!("{}/leads", base(&e.empresa))).await;
    assert_eq!(s, StatusCode::OK, "{b}");
    let por_id: HashMap<_, _> = b["datos"]
        .as_array()
        .unwrap()
        .iter()
        .map(|l| (l["id"].as_str().unwrap().to_owned(), l))
        .collect();
    let estado = |n: &str| {
        (
            por_id[&m[n]]["estado"].as_str().unwrap(),
            por_id[&m[n]]["en_alerta"].as_bool().unwrap(),
        )
    };
    assert_eq!(estado("alerta"), ("sin-atender", true));
    assert_eq!(estado("reciente"), ("sin-atender", false));
    assert_eq!(estado("vencida"), ("vencida", true));
    assert_eq!(estado("hoy"), ("hoy", false));
    assert_eq!(estado("al_dia"), ("al-dia", false));
    assert_eq!(estado("cerrada"), ("al-dia", false));
    let espera = |n: &str| por_id[&m[n]]["minutos_espera"].as_i64().unwrap();
    assert!((20..=21).contains(&espera("alerta")), "{}", espera("alerta"));
    assert!((90..=91).contains(&espera("vencida")), "{}", espera("vencida"));
    assert_eq!((espera("hoy"), espera("al_dia"), espera("cerrada")), (0, 0, 0));
    // El orden: sin atender (la que más espera primero), vencida, de hoy y al día (con tarea antes que sin ella).
    let orden = ids(&b["datos"]);
    let esperado: Vec<String> = ["alerta", "reciente", "vencida", "hoy", "cerrada", "al_dia"]
        .iter()
        .map(|n| m[n].clone())
        .collect();
    assert_eq!(orden, esperado);
    assert_eq!(
        b["pestanas"],
        json!({"sin_atender": 2, "hoy": 1, "vencida": 1, "todos": 6})
    );
    assert_eq!(b["hay_mas"], json!(false));
}

#[tokio::test]
async fn la_bandeja_de_la_base_coincide_con_el_calculo_del_dominio_y_su_orden() {
    // Aceptación: 018-A4 y 018-A5 (cruza el CASE de SQL con `seguimiento_domain::calcular_atencion`)
    use seguimiento_domain::{Atencion, EstadoAtencion, ordenar_por_urgencia};
    let Some((app, pool)) = app().await else { return };
    let e = equipo(&app).await;
    let m = seis_casos(&app, &pool, &e).await;
    let (_, b) = leer(&app, &e.ana, &format!("{}/leads", base(&e.empresa))).await;
    for l in b["datos"].as_array().unwrap() {
        let (s, f) = leer(
            &app,
            &e.ana,
            &format!("{}/oportunidades/{}", base(&e.empresa), l["id"].as_str().unwrap()),
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        assert_eq!(f["estado"], l["estado"], "estado de {}", l["id"]);
        assert_eq!(f["en_alerta"], l["en_alerta"], "alerta de {}", l["id"]);
        let (a, b2) = (
            f["minutos_espera"].as_i64().unwrap(),
            l["minutos_espera"].as_i64().unwrap(),
        );
        assert!((a - b2).abs() <= 1, "espera {a} frente a {b2}");
    }
    // La lista ya viene en el orden del dominio.
    let filas: Vec<(Atencion, Option<OffsetDateTime>)> = b["datos"]
        .as_array()
        .unwrap()
        .iter()
        .map(|l| {
            let estado = EstadoAtencion::desde_texto(l["estado"].as_str().unwrap()).unwrap();
            (
                Atencion::nueva(estado, l["minutos_espera"].as_i64().unwrap()),
                l["proxima_tarea"]["vence_en"]
                    .as_str()
                    .map(|t| OffsetDateTime::parse(t, &Rfc3339).unwrap()),
            )
        })
        .collect();
    for par in filas.windows(2) {
        let orden = ordenar_por_urgencia((&par[0].0, par[0].1), (&par[1].0, par[1].1));
        assert_ne!(orden, std::cmp::Ordering::Greater, "{par:?}");
    }
    assert_eq!(filas.len(), m.len());
}

#[tokio::test]
async fn la_bandeja_filtra_por_pestana_y_por_marca_y_acota_el_limite() {
    // Aceptación: 018-A5
    let Some((app, pool)) = app().await else { return };
    let e = equipo(&app).await;
    let m = seis_casos(&app, &pool, &e).await;
    let ruta = format!("{}/leads", base(&e.empresa));
    let (_, solo) = leer(&app, &e.ana, &format!("{ruta}?estado=sin-atender")).await;
    assert_eq!(
        ids(&solo["datos"]),
        vec![m["alerta"].clone(), m["reciente"].clone()]
    );
    assert_eq!(
        solo["pestanas"]["todos"],
        json!(6),
        "las cuentas no dependen de la pestaña"
    );
    let (_, vacia) = leer(
        &app,
        &e.ana,
        &format!("{ruta}?estado=hoy&marca_id={}", Uuid::new_v4()),
    )
    .await;
    assert_eq!(vacia["datos"], json!([]));
    assert_eq!(
        vacia["pestanas"],
        json!({"sin_atender": 0, "hoy": 0, "vencida": 0, "todos": 0}),
        "el filtro de marca cuenta también"
    );
    let (_, de_la_marca) = leer(&app, &e.ana, &format!("{ruta}?marca_id={}", e.marca)).await;
    assert_eq!(de_la_marca["datos"].as_array().unwrap().len(), 6);
    let (_, dos) = leer(&app, &e.ana, &format!("{ruta}?limite=2")).await;
    assert_eq!(
        (dos["datos"].as_array().unwrap().len(), dos["hay_mas"].clone()),
        (2, json!(true))
    );
    for malo in [
        "estado=todos",
        "estado=Hoy",
        "marca_id=nada",
        "limite=-1",
        "otro=1",
    ] {
        let (s, _) = leer(&app, &e.ana, &format!("{ruta}?{malo}")).await;
        assert!(
            s == StatusCode::UNPROCESSABLE_ENTITY || s == StatusCode::BAD_REQUEST,
            "{malo}: {s}"
        );
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// El kanban y lo que ve cada persona.

#[tokio::test]
async fn cada_persona_ve_lo_suyo_y_quien_tiene_ver_todo_ve_toda_la_empresa() {
    // Aceptación: 018-A6
    let Some((app, pool)) = app().await else { return };
    let e = equipo(&app).await;
    let a1 = id_de(&abrir(&app, &e.ana, &e, &telefono(1)).await);
    let a2 = id_de(&abrir(&app, &e.ana, &e, &telefono(2)).await);
    let b1 = id_de(&abrir(&app, &e.beto, &e, &telefono(3)).await);
    mutar(&pool, &e.empresa, COMO_INSCRITA, &a2, None).await;
    let (s, k) = leer(&app, &e.ana, &format!("{}/kanban", base(&e.empresa))).await;
    assert_eq!(s, StatusCode::OK, "{k}");
    let etapas: Vec<_> = k["etapas"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["etapa"].as_str().unwrap())
        .collect();
    assert_eq!(
        etapas,
        vec!["nuevo", "contactado", "inscrito", "asistio", "cliente", "perdido"]
    );
    let columna = |k: &Value, i: usize| ids(&k["etapas"][i]["oportunidades"]);
    assert_eq!(columna(&k, 0), vec![a1.clone()]);
    assert_eq!(columna(&k, 2), vec![a2.clone()]);
    assert_eq!(k["etapas"][0]["total"], json!(1), "Ana no cuenta lo de Beto");
    for quien in [&e.gerencia, &e.coordinacion, &e.admin] {
        let (_, k) = leer(&app, quien, &format!("{}/kanban", base(&e.empresa))).await;
        let mut todas: Vec<String> = (0..6).flat_map(|i| columna(&k, i)).collect();
        todas.sort();
        let mut esperadas = vec![a1.clone(), a2.clone(), b1.clone()];
        esperadas.sort();
        assert_eq!(todas, esperadas, "ve_todo ve las tres");
        assert_eq!(k["etapas"][0]["total"], json!(2));
    }
    // Marketing tampoco ve lo de Ana: ve solo lo suyo (nada).
    let (_, k) = leer(&app, &e.marketing, &format!("{}/kanban", base(&e.empresa))).await;
    assert!((0..6).all(|i| columna(&k, i).is_empty()));
    // Lo mismo con la bandeja, las tareas de hoy y los indicadores.
    let (_, ba) = leer(&app, &e.beto, &format!("{}/leads", base(&e.empresa))).await;
    assert_eq!(ids(&ba["datos"]), vec![b1.clone()]);
    let (_, bg) = leer(&app, &e.gerencia, &format!("{}/leads", base(&e.empresa))).await;
    assert_eq!(bg["datos"].as_array().unwrap().len(), 3);
    let (_, r) = leer(&app, &e.beto, &format!("{}/rendimiento", base(&e.empresa))).await;
    assert_eq!(r.as_array().unwrap().len(), 1);
    let (_, r) = leer(&app, &e.gerencia, &format!("{}/rendimiento", base(&e.empresa))).await;
    assert_eq!(r.as_array().unwrap().len(), 2);
    let (_, rs) = leer(&app, &e.beto, &format!("{}/resumen", base(&e.empresa))).await;
    assert_eq!(rs["sin_atender"], json!(1));
    let (_, rs) = leer(&app, &e.gerencia, &format!("{}/resumen", base(&e.empresa))).await;
    assert_eq!(rs["sin_atender"], json!(3));
    let (_, th) = leer(&app, &e.beto, &format!("{}/tareas-hoy", base(&e.empresa))).await;
    assert_eq!(th, json!([]), "sin atender no cuenta como tarea de hoy");
}

#[tokio::test]
async fn el_kanban_trae_el_total_de_cada_columna_aunque_corte_las_tarjetas_y_filtra_por_marca() {
    // Aceptación: 018-A6
    let Some((app, pool)) = app().await else { return };
    let e = equipo(&app).await;
    let mut ids_creados = Vec::new();
    for n in 0..3 {
        ids_creados.push(id_de(&abrir(&app, &e.ana, &e, &telefono(n)).await));
    }
    mutar(&pool, &e.empresa, COMO_CLIENTE, &ids_creados[0], None).await;
    let ruta = format!("{}/kanban", base(&e.empresa));
    let (_, k) = leer(&app, &e.ana, &format!("{ruta}?limite=1")).await;
    assert_eq!(k["etapas"][0]["total"], json!(2));
    assert_eq!(k["etapas"][0]["oportunidades"].as_array().unwrap().len(), 1);
    assert_eq!(k["etapas"][4]["total"], json!(1));
    let (_, k) = leer(&app, &e.ana, &format!("{ruta}?marca_id={}", Uuid::new_v4())).await;
    assert!(
        k["etapas"]
            .as_array()
            .unwrap()
            .iter()
            .all(|c| c["total"] == json!(0) && c["oportunidades"] == json!([]))
    );
    // La más nueva de la columna sale primero.
    let (_, k) = leer(&app, &e.ana, &ruta).await;
    assert_eq!(
        ids(&k["etapas"][0]["oportunidades"]),
        vec![ids_creados[2].clone(), ids_creados[1].clone()]
    );
}

#[tokio::test]
async fn lo_ajeno_es_404_en_la_ficha_la_etapa_el_asesor_la_tarea_y_la_interaccion() {
    // Aceptación: 018-A7
    let Some((app, _)) = app().await else { return };
    let e = equipo(&app).await;
    let r = abrir(&app, &e.ana, &e, &telefono(1)).await;
    let (id, tarea) = (id_de(&r), r["tareas"][0]["id"].as_str().unwrap().to_owned());
    let b = base(&e.empresa);
    let (s, _) = leer(&app, &e.beto, &format!("{b}/oportunidades/{id}")).await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    let (s, _) = mandar(
        &app,
        &e.beto,
        Method::PATCH,
        &format!("{b}/oportunidades/{id}/etapa"),
        json!({"version": 1, "etapa": "contactado"}),
    )
    .await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    let (s, _) = mandar(
        &app,
        &e.beto,
        Method::PATCH,
        &format!("{b}/oportunidades/{id}/asesor"),
        json!({"version": 1, "asesor_id": e.beto_id}),
    )
    .await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    let (s, _) = mandar(
        &app,
        &e.beto,
        Method::POST,
        &format!("{b}/tareas/{tarea}/hecha"),
        json!({}),
    )
    .await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    let (s, _) = mandar(
        &app,
        &e.beto,
        Method::POST,
        &format!("{b}/interacciones"),
        json!({"oportunidad_id": id, "tipo": "nota", "texto": "hola"}),
    )
    .await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    // Y nada cambió: Gerencia ve la oportunidad intacta.
    let (_, f) = leer(&app, &e.gerencia, &format!("{b}/oportunidades/{id}")).await;
    assert_eq!(
        (
            f["etapa"].clone(),
            f["version"].clone(),
            f["atendido_en"].clone(),
            f["asesor_id"].clone()
        ),
        (json!("nuevo"), json!(1), Value::Null, json!(e.ana_id))
    );
    assert_eq!(f["cadencia"][0]["hecha_en"], Value::Null);
    // Una oportunidad que no existe da lo mismo que una ajena.
    let (s, _) = leer(&app, &e.ana, &format!("{b}/oportunidades/{}", Uuid::new_v4())).await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    let _ = pedir; // `pedir` (admin-plataforma) se usa en otras pruebas
}
