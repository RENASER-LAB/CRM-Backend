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
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;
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

/// Crea una marca de la empresa como el Administrador y devuelve su id: «crear oportunidad» y la base exigen una marca real de la
/// empresa (issue #51).
async fn crear_marca(app: &Router, admin: &str, empresa: &str) -> Uuid {
    let (s, v, _) = pedir_como(
        app,
        Some(admin),
        Method::POST,
        &format!("/v1/empresas/{empresa}/marcas"),
        Some(json!({"nombre": format!("Marca {}", Uuid::new_v4().simple()), "nombre_corto": "M", "color": "#112233"})),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    uuid(v["id"].as_str().unwrap())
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
    let marca = crear_marca(app, &admin, &empresa).await;
    Equipo {
        empresa,
        marca,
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
    let otra_marca = crear_marca(&app, &e.admin, &e.empresa).await;
    let cuerpo = json!({"telefono": "+51 970 000 001", "marca_id": otra_marca, "origen": "landing", "asesor_id": e.beto_id});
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
        json!({"sin_atender": 2, "hoy": 1, "vencida": 1, "todos": 6, "sin_asignar": 0})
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
        json!({"sin_atender": 0, "hoy": 0, "vencida": 0, "todos": 0, "sin_asignar": 0}),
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
    // Quien ve todo recibe a todo el equipo con `seguimiento:manejar` (las seis personas), con 0 si no tiene oportunidades.
    let (_, r) = leer(&app, &e.gerencia, &format!("{}/rendimiento", base(&e.empresa))).await;
    assert_eq!(r.as_array().unwrap().len(), 6);
    let con_oportunidades = r
        .as_array()
        .unwrap()
        .iter()
        .filter(|f| f["asignados"] != json!(0))
        .count();
    assert_eq!(con_oportunidades, 2, "Ana y Beto; las otras cuatro salen en cero");
    assert!(r.as_array().unwrap().iter().all(|f| f["nombre"].is_string()));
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

// ---------------------------------------------------------------------------------------------------------------------
// Etapa, asesor, tarea e interacciones.

#[tokio::test]
async fn mover_de_etapa_es_libre_exige_la_version_y_deja_historial_y_auditoria() {
    // Aceptación: 018-A9, 018-A10 y 018-A11
    let Some((app, pool)) = app().await else { return };
    let e = equipo(&app).await;
    let id = id_de(&abrir(&app, &e.ana, &e, &telefono(1)).await);
    let ruta = format!("{}/oportunidades/{id}/etapa", base(&e.empresa));
    let (s, o) = mandar(
        &app,
        &e.ana,
        Method::PATCH,
        &ruta,
        json!({"version": 1, "etapa": "inscrito"}),
    )
    .await;
    assert_eq!(
        (s, o["etapa"].clone(), o["version"].clone()),
        (StatusCode::OK, json!("inscrito"), json!(2)),
        "{o}"
    );
    let (s, o) = mandar(
        &app,
        &e.ana,
        Method::PATCH,
        &ruta,
        json!({"version": 1, "etapa": "cliente"}),
    )
    .await;
    assert_eq!(
        (s, o["error"]["codigo"].clone()),
        (StatusCode::CONFLICT, json!("conflicto_version"))
    );
    // Hacia atrás también.
    let (s, o) = mandar(
        &app,
        &e.ana,
        Method::PATCH,
        &ruta,
        json!({"version": 2, "etapa": "nuevo"}),
    )
    .await;
    assert_eq!(
        (s, o["etapa"].clone(), o["version"].clone()),
        (StatusCode::OK, json!("nuevo"), json!(3))
    );
    // Pedir la misma etapa no cambia nada: ni versión, ni historial, ni auditoría.
    let antes = (
        contar(&pool, &e.empresa, "seguimiento.oportunidad_etapas").await,
        auditoria(&pool, &e.empresa).await.len(),
    );
    let (s, o) = mandar(
        &app,
        &e.ana,
        Method::PATCH,
        &ruta,
        json!({"version": 3, "etapa": "nuevo"}),
    )
    .await;
    assert_eq!((s, o["version"].clone()), (StatusCode::OK, json!(3)));
    assert_eq!(
        antes,
        (
            contar(&pool, &e.empresa, "seguimiento.oportunidad_etapas").await,
            auditoria(&pool, &e.empresa).await.len()
        )
    );
    // Perdido pide motivo; al sacarla de perdido, el motivo se borra.
    let (s, o) = mandar(
        &app,
        &e.ana,
        Method::PATCH,
        &ruta,
        json!({"version": 3, "etapa": "perdido"}),
    )
    .await;
    assert_eq!(
        (s, o["error"]["campo"].clone()),
        (StatusCode::UNPROCESSABLE_ENTITY, json!("motivo_perdida"))
    );
    let (s, o) = mandar(
        &app,
        &e.ana,
        Method::PATCH,
        &ruta,
        json!({"version": 3, "etapa": "perdido", "motivo_perdida": "  No   le interesó "}),
    )
    .await;
    assert_eq!(
        (s, o["motivo_perdida"].clone(), o["version"].clone()),
        (StatusCode::OK, json!("No le interesó"), json!(4)),
        "{o}"
    );
    let (s, o) = mandar(
        &app,
        &e.ana,
        Method::PATCH,
        &ruta,
        json!({"version": 4, "etapa": "contactado"}),
    )
    .await;
    assert_eq!((s, o["motivo_perdida"].clone()), (StatusCode::OK, Value::Null));
    // Datos malos: nada cambia.
    for (cuerpo, campo) in [
        (json!({"version": 5, "etapa": "ganado"}), "etapa"),
        (
            json!({"version": 5, "etapa": "perdido", "motivo_perdida": "x".repeat(301)}),
            "motivo_perdida",
        ),
        (
            json!({"version": 5, "etapa": "nuevo", "motivo_perdida": "algo"}),
            "motivo_perdida",
        ),
        (
            json!({"version": 5, "etapa": "perdido", "motivo_perdida": "con\u{0}nulo"}),
            "motivo_perdida",
        ),
    ] {
        let (s, o) = mandar(&app, &e.ana, Method::PATCH, &ruta, cuerpo).await;
        assert_eq!(
            (s, o["error"]["campo"].clone()),
            (StatusCode::UNPROCESSABLE_ENTITY, json!(campo)),
            "{o}"
        );
    }
    let (s, _) = mandar(&app, &e.ana, Method::PATCH, &ruta, json!({"etapa": "nuevo"})).await;
    assert_eq!(s, StatusCode::BAD_REQUEST, "sin versión no se mueve");
    // Historial: la etapa de nacimiento y cinco cambios (inscrito, nuevo, perdido, contactado) = 1 + 4.
    assert_eq!(
        contar(&pool, &e.empresa, "seguimiento.oportunidad_etapas").await,
        5
    );
    let cambios = auditoria(&pool, &e.empresa)
        .await
        .into_iter()
        .filter(|f| f.0 == "cambiar_etapa")
        .count();
    assert_eq!(cambios, 4);
}

#[tokio::test]
async fn dos_movimientos_a_la_vez_con_la_misma_version_uno_gana_y_el_otro_es_conflicto() {
    // Aceptación: 018-A9
    let Some((app, pool)) = app().await else { return };
    let e = equipo(&app).await;
    let id = id_de(&abrir(&app, &e.ana, &e, &telefono(1)).await);
    let ruta = format!("{}/oportunidades/{id}/etapa", base(&e.empresa));
    let (a, b) = tokio::join!(
        mandar(
            &app,
            &e.ana,
            Method::PATCH,
            &ruta,
            json!({"version": 1, "etapa": "contactado"})
        ),
        mandar(
            &app,
            &e.gerencia,
            Method::PATCH,
            &ruta,
            json!({"version": 1, "etapa": "inscrito"})
        ),
    );
    let mut estados = [a.0, b.0];
    estados.sort();
    assert_eq!(estados, [StatusCode::OK, StatusCode::CONFLICT], "{a:?} {b:?}");
    // Solo el ganador dejó historial (la fila de nacimiento y la suya).
    assert_eq!(
        contar(&pool, &e.empresa, "seguimiento.oportunidad_etapas").await,
        2
    );
    let (_, f) = leer(
        &app,
        &e.gerencia,
        &format!("{}/oportunidades/{id}", base(&e.empresa)),
    )
    .await;
    assert_eq!(f["version"], json!(2));
}

#[tokio::test]
async fn cambiar_el_asesor_exige_version_pasa_las_tareas_pendientes_y_el_asesor_tiene_que_ser_de_la_empresa()
{
    // Aceptación: 018-A13
    let Some((app, pool)) = app().await else { return };
    let e = equipo(&app).await;
    let otra = equipo(&app).await;
    let id = id_de(&abrir(&app, &e.ana, &e, &telefono(1)).await);
    let ruta = format!("{}/oportunidades/{id}/asesor", base(&e.empresa));
    let (s, o) = mandar(
        &app,
        &e.gerencia,
        Method::PATCH,
        &ruta,
        json!({"version": 1, "asesor_id": e.beto_id}),
    )
    .await;
    assert_eq!(
        (s, o["asesor_id"].clone(), o["version"].clone()),
        (StatusCode::OK, json!(e.beto_id), json!(2)),
        "{o}"
    );
    // Las tareas pendientes pasaron a Beto, y Ana ya no ve la oportunidad.
    let mut tx = transaccion_de(&pool, EmpresaId::desde(uuid(&e.empresa)))
        .await
        .unwrap();
    let responsables: Vec<Uuid> = sqlx::query_scalar(
        "SELECT DISTINCT responsable_id FROM seguimiento.tareas WHERE oportunidad_id = $1",
    )
    .bind(uuid(&id))
    .fetch_all(&mut *tx)
    .await
    .unwrap();
    tx.rollback().await.unwrap();
    assert_eq!(responsables, vec![uuid(&e.beto_id)]);
    let (s, _) = leer(&app, &e.ana, &format!("{}/oportunidades/{id}", base(&e.empresa))).await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    // Versión vieja: 409. Pedir el mismo asesor no cambia nada.
    let (s, o) = mandar(
        &app,
        &e.gerencia,
        Method::PATCH,
        &ruta,
        json!({"version": 1, "asesor_id": e.ana_id}),
    )
    .await;
    assert_eq!(
        (s, o["error"]["codigo"].clone()),
        (StatusCode::CONFLICT, json!("conflicto_version"))
    );
    let (s, o) = mandar(
        &app,
        &e.gerencia,
        Method::PATCH,
        &ruta,
        json!({"version": 2, "asesor_id": e.beto_id}),
    )
    .await;
    assert_eq!((s, o["version"].clone()), (StatusCode::OK, json!(2)));
    // Una persona de otra empresa no puede ser asesor, y la oportunidad no cambia.
    let (s, o) = mandar(
        &app,
        &e.gerencia,
        Method::PATCH,
        &ruta,
        json!({"version": 2, "asesor_id": otra.ana_id}),
    )
    .await;
    assert_eq!(
        (s, o["error"]["campo"].clone()),
        (StatusCode::UNPROCESSABLE_ENTITY, json!("asesor_id")),
        "{o}"
    );
    // Dejarla sin asesor es explícito: faltar el campo es un error.
    let (s, _) = mandar(&app, &e.gerencia, Method::PATCH, &ruta, json!({"version": 2})).await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    let (s, o) = mandar(
        &app,
        &e.gerencia,
        Method::PATCH,
        &ruta,
        json!({"version": 2, "asesor_id": null}),
    )
    .await;
    assert_eq!(
        (s, o["asesor_id"].clone(), o["version"].clone()),
        (StatusCode::OK, Value::Null, json!(3))
    );
    let (_, f) = leer(
        &app,
        &e.gerencia,
        &format!("{}/oportunidades/{id}", base(&e.empresa)),
    )
    .await;
    assert_eq!(f["asesor_id"], Value::Null);
    let cambios = auditoria(&pool, &e.empresa)
        .await
        .into_iter()
        .filter(|f| f.0 == "cambiar_asesor")
        .count();
    assert_eq!(cambios, 2, "el mismo asesor y el rechazado no anotan nada");
}

#[tokio::test]
async fn marcar_una_tarea_hecha_suma_un_intento_y_repetirlo_no_cambia_la_hora() {
    // Aceptación: 018-A14
    let Some((app, pool)) = app().await else { return };
    let e = equipo(&app).await;
    let r = abrir(&app, &e.ana, &e, &telefono(1)).await;
    let id = id_de(&r);
    let t0 = r["tareas"][0]["id"].as_str().unwrap();
    let t1 = r["tareas"][1]["id"].as_str().unwrap();
    let ruta = |t: &str| format!("{}/tareas/{t}/hecha", base(&e.empresa));
    let (s, h) = mandar(&app, &e.ana, Method::POST, &ruta(t0), json!({})).await;
    assert_eq!(
        (s, h["intentos"].clone(), h["oportunidad_id"].clone()),
        (StatusCode::OK, json!(1), json!(id)),
        "{h}"
    );
    let hora = h["tarea"]["hecha_en"].clone();
    assert!(hora.is_string());
    let (s, otra) = mandar(&app, &e.ana, Method::POST, &ruta(t1), json!({})).await;
    assert_eq!((s, otra["intentos"].clone()), (StatusCode::OK, json!(2)));
    let (s, repetida) = mandar(&app, &e.ana, Method::POST, &ruta(t0), json!({})).await;
    assert_eq!(
        (
            s,
            repetida["intentos"].clone(),
            repetida["tarea"]["hecha_en"].clone()
        ),
        (StatusCode::OK, json!(2), hora)
    );
    let (_, f) = leer(&app, &e.ana, &format!("{}/oportunidades/{id}", base(&e.empresa))).await;
    assert_eq!(f["intentos"], json!(2));
    let estados: Vec<_> = f["cadencia"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["estado"].as_str().unwrap())
        .collect();
    assert_eq!(estados, vec!["hecho", "hecho", "pendiente", "pendiente"]);
    let (s, _) = mandar(
        &app,
        &e.ana,
        Method::POST,
        &ruta(&Uuid::new_v4().to_string()),
        json!({}),
    )
    .await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    let hechas = auditoria(&pool, &e.empresa)
        .await
        .into_iter()
        .filter(|f| f.0 == "hacer_tarea")
        .count();
    assert_eq!(hechas, 2, "repetir no anota nada");
}

#[tokio::test]
async fn la_primera_interaccion_de_una_persona_marca_atendido_en_y_las_siguientes_no_lo_cambian() {
    // Aceptación: 018-A15 y 018-A8
    let Some((app, pool)) = app().await else { return };
    let e = equipo(&app).await;
    let id = id_de(&abrir(&app, &e.ana, &e, &telefono(1)).await);
    let ruta = format!("{}/interacciones", base(&e.empresa));
    let ficha = format!("{}/oportunidades/{id}", base(&e.empresa));
    let (s, i) = mandar(
        &app,
        &e.ana,
        Method::POST,
        &ruta,
        json!({"oportunidad_id": id, "tipo": "llamada", "texto": "  Contestó y pidió fechas "}),
    )
    .await;
    assert_eq!(
        (s, i["marco_atencion"].clone(), i["texto"].clone()),
        (StatusCode::CREATED, json!(true), json!("Contestó y pidió fechas")),
        "{i}"
    );
    let (_, f1) = leer(&app, &e.ana, &ficha).await;
    assert!(f1["atendido_en"].is_string());
    let (s, i) = mandar(
        &app,
        &e.ana,
        Method::POST,
        &ruta,
        json!({"oportunidad_id": id, "tipo": "nota", "texto": "Quedó en confirmar"}),
    )
    .await;
    assert_eq!(
        (s, i["marco_atencion"].clone()),
        (StatusCode::CREATED, json!(false))
    );
    let (_, f2) = leer(&app, &e.ana, &ficha).await;
    assert_eq!(f2["atendido_en"], f1["atendido_en"]);
    // La línea de tiempo trae las dos interacciones y el cambio de etapa de nacimiento, de lo más nuevo a lo más viejo.
    let linea = f2["linea_de_tiempo"].as_array().unwrap();
    let clases: Vec<_> = linea
        .iter()
        .map(|x| {
            (
                x["clase"].as_str().unwrap(),
                x["tipo"].clone(),
                x["etapa"].clone(),
            )
        })
        .collect();
    assert_eq!(
        clases,
        vec![
            ("interaccion", json!("nota"), Value::Null),
            ("interaccion", json!("llamada"), Value::Null),
            ("etapa", Value::Null, json!("nuevo"))
        ]
    );
    assert_eq!(linea[0]["autor_tipo"], json!("equipo"));
    assert_eq!(linea[0]["autor_id"], json!(e.ana_id));
    // Una persona no marca atención sobre la oportunidad de otra, y los datos malos no dejan nada.
    let cuenta = contar(&pool, &e.empresa, "seguimiento.interacciones").await;
    for cuerpo in [
        json!({"oportunidad_id": id, "tipo": "sms", "texto": "hola"}),
        json!({"oportunidad_id": id, "tipo": "nota", "texto": ""}),
        json!({"oportunidad_id": id, "tipo": "nota", "texto": "a".repeat(2001)}),
        json!({"oportunidad_id": id, "tipo": "nota", "texto": "hola\u{0}"}),
    ] {
        let (s, v) = mandar(&app, &e.ana, Method::POST, &ruta, cuerpo).await;
        assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{v}");
    }
    let (s, _) = mandar(
        &app,
        &e.ana,
        Method::POST,
        &ruta,
        json!({"oportunidad_id": Uuid::new_v4(), "tipo": "nota", "texto": "hola"}),
    )
    .await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    assert_eq!(
        contar(&pool, &e.empresa, "seguimiento.interacciones").await,
        cuenta
    );
    // Auditoría: registrar ×2 y atender ×1, sin el texto.
    let filas = auditoria(&pool, &e.empresa).await;
    let acciones: Vec<_> = filas.iter().map(|f| f.0.as_str()).collect();
    assert_eq!(acciones.iter().filter(|a| **a == "registrar").count(), 2);
    assert_eq!(acciones.iter().filter(|a| **a == "atender").count(), 1);
    assert!(
        filas
            .iter()
            .all(|f| !f.6.clone().unwrap_or_default().contains("Contestó")),
        "el texto no se audita"
    );
}

#[tokio::test]
async fn dos_primeras_interacciones_a_la_vez_marcan_la_atencion_una_sola_vez() {
    // Aceptación: 018-A15
    let Some((app, pool)) = app().await else { return };
    let e = equipo(&app).await;
    let id = id_de(&abrir(&app, &e.ana, &e, &telefono(1)).await);
    let ruta = format!("{}/interacciones", base(&e.empresa));
    let cuerpo = |t: &str| json!({"oportunidad_id": id, "tipo": "llamada", "texto": t});
    let (a, b, c) = tokio::join!(
        mandar(&app, &e.ana, Method::POST, &ruta, cuerpo("uno")),
        mandar(&app, &e.gerencia, Method::POST, &ruta, cuerpo("dos")),
        mandar(&app, &e.coordinacion, Method::POST, &ruta, cuerpo("tres")),
    );
    let marcas = [&a, &b, &c]
        .iter()
        .filter(|r| r.1["marco_atencion"] == json!(true))
        .count();
    assert!(
        [&a, &b, &c].iter().all(|r| r.0 == StatusCode::CREATED),
        "{a:?} {b:?} {c:?}"
    );
    assert_eq!(marcas, 1, "una sola marcó");
    let atender = auditoria(&pool, &e.empresa)
        .await
        .into_iter()
        .filter(|f| f.0 == "atender")
        .count();
    assert_eq!(atender, 1);
}

// ---------------------------------------------------------------------------------------------------------------------
// Indicadores.

#[tokio::test]
async fn el_resumen_tareas_de_hoy_y_rendimiento_dan_los_numeros_del_frontend() {
    // Aceptación: 018-A17
    let Some((app, pool)) = app().await else { return };
    let e = equipo(&app).await;
    let mut o = Vec::new();
    for n in 0..4 {
        o.push(id_de(&abrir(&app, &e.ana, &e, &telefono(n)).await));
    }
    let emp = &e.empresa;
    // o0: atendida a los 6 minutos, inscrita, con su tarea más tarde hoy.
    mutar(&pool, emp, ATENDER, &o[0], Some(6)).await;
    mutar(&pool, emp, COMO_INSCRITA, &o[0], None).await;
    mutar(&pool, emp, TAREAS_AL_FINAL_DE_HOY, &o[0], None).await;
    // o1: atendida a los 10 minutos, con su tarea vencida.
    mutar(&pool, emp, ATENDER, &o[1], Some(10)).await;
    mutar(&pool, emp, TAREAS_EN, &o[1], Some(-30)).await;
    // o2: sin atender.
    // o3: ingresó hace 10 días, atendida a los 2 minutos, inscrita, con su tarea vencida.
    mutar(&pool, emp, ENVEJECER, &o[3], Some(10 * 24 * 60)).await;
    mutar(&pool, emp, ATENDER, &o[3], Some(2)).await;
    mutar(&pool, emp, COMO_INSCRITA, &o[3], None).await;
    mutar(&pool, emp, TAREAS_EN, &o[3], Some(-60)).await;
    let (s, r) = leer(&app, &e.ana, &format!("{}/resumen", base(emp))).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(
        r,
        json!({"sin_atender": 1, "vencidas": 2, "inscritos_semana": 1, "minutos_primera_respuesta": 6, "porcentaje_contactados": 75}),
        "(6 + 10 + 2) / 3 = 6 minutos; 3 de 4 contactadas = 75 %"
    );
    let (_, rend) = leer(&app, &e.gerencia, &format!("{}/rendimiento", base(emp))).await;
    // Todo el equipo con `seguimiento:manejar` (seis personas): Ana primero, con sus números; las otras cinco en cero y con nombre.
    let filas = rend.as_array().unwrap();
    assert_eq!(filas.len(), 6, "{rend}");
    assert_eq!(
        (
            filas[0]["asesor_id"].clone(),
            filas[0]["asignados"].clone(),
            filas[0]["contactados"].clone(),
            filas[0]["inscritos"].clone(),
            filas[0]["vencidas"].clone()
        ),
        (json!(e.ana_id), json!(4), json!(3), json!(2), json!(2))
    );
    assert!(
        filas[1..]
            .iter()
            .all(|f| f["asignados"] == json!(0) && f["vencidas"] == json!(0) && f["nombre"].is_string())
    );
    // Una sola vez cada persona.
    let distintos: std::collections::BTreeSet<_> =
        filas.iter().map(|f| f["asesor_id"].as_str().unwrap()).collect();
    assert_eq!(distintos.len(), 6);
    // Quien ve lo suyo no ve a los demás: Beto, sin oportunidades aquí, recibe solo su fila en cero.
    let (_, suyo) = leer(&app, &e.beto, &format!("{}/rendimiento", base(emp))).await;
    assert_eq!(suyo.as_array().unwrap().len(), 1);
    assert_eq!(
        (suyo[0]["asesor_id"].clone(), suyo[0]["asignados"].clone()),
        (json!(e.beto_id), json!(0))
    );
    let (_, hoy) = leer(&app, &e.ana, &format!("{}/tareas-hoy", base(emp))).await;
    let por_oportunidad: HashMap<_, _> = hoy
        .as_array()
        .unwrap()
        .iter()
        .map(|t| (t["oportunidad_id"].as_str().unwrap().to_owned(), t))
        .collect();
    assert_eq!(
        por_oportunidad.len(),
        3,
        "o0 (hoy), o1 y o3 (vencidas); la sin atender no"
    );
    assert_eq!(por_oportunidad[&o[0]]["vencida"], json!(false));
    assert_eq!(
        (
            por_oportunidad[&o[1]]["vencida"].clone(),
            por_oportunidad[&o[3]]["vencida"].clone()
        ),
        (json!(true), json!(true))
    );
    // Por hora de vencimiento: primero la vencida hace una hora (o3), luego hace media (o1), al final la de hoy (o0).
    let orden: Vec<_> = hoy
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["oportunidad_id"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(orden, vec![o[3].clone(), o[1].clone(), o[0].clone()]);
    // Una empresa sin oportunidades: todo en cero, sin dividir por cero.
    let vacia = equipo(&app).await;
    let (_, r) = leer(
        &app,
        &vacia.gerencia,
        &format!("{}/resumen", base(&vacia.empresa)),
    )
    .await;
    assert_eq!(
        r,
        json!({"sin_atender": 0, "vencidas": 0, "inscritos_semana": 0, "minutos_primera_respuesta": 0, "porcentaje_contactados": 0})
    );
}

// ---------------------------------------------------------------------------------------------------------------------
// Acceso: 401, 403, 404 y empresa suspendida.

/// Las once rutas con un cuerpo válido (los ids de la oportunidad y la tarea de `abrir`).
fn todas_las_rutas(
    empresa: &str,
    oportunidad: &str,
    tarea: &str,
) -> Vec<(Method, String, Option<Value>, bool)> {
    let b = base(empresa);
    vec![
        (Method::GET, format!("{b}/leads"), None, false),
        (Method::GET, format!("{b}/kanban"), None, false),
        (
            Method::GET,
            format!("{b}/oportunidades/{oportunidad}"),
            None,
            false,
        ),
        (Method::GET, format!("{b}/tareas-hoy"), None, false),
        (Method::GET, format!("{b}/resumen"), None, false),
        (Method::GET, format!("{b}/rendimiento"), None, false),
        (
            Method::POST,
            format!("{b}/oportunidades"),
            Some(json!({"telefono": "+51911000000", "marca_id": Uuid::new_v4()})),
            true,
        ),
        (
            Method::PATCH,
            format!("{b}/oportunidades/{oportunidad}/etapa"),
            Some(json!({"version": 1, "etapa": "contactado"})),
            true,
        ),
        (
            Method::PATCH,
            format!("{b}/oportunidades/{oportunidad}/asesor"),
            Some(json!({"version": 1, "asesor_id": null})),
            true,
        ),
        (
            Method::POST,
            format!("{b}/tareas/{tarea}/hecha"),
            Some(json!({})),
            true,
        ),
        (
            Method::POST,
            format!("{b}/interacciones"),
            Some(json!({"oportunidad_id": oportunidad, "tipo": "nota", "texto": "hola"})),
            true,
        ),
    ]
}

#[tokio::test]
async fn sin_token_es_401_y_sin_el_permiso_es_403_en_las_once_rutas() {
    // Aceptación: 018-A18
    let Some((app, _)) = app().await else { return };
    let e = equipo(&app).await;
    let r = abrir(&app, &e.ana, &e, &telefono(1)).await;
    let (id, tarea) = (id_de(&r), r["tareas"][0]["id"].as_str().unwrap().to_owned());
    for (metodo, ruta, cuerpo, _) in todas_las_rutas(&e.empresa, &id, &tarea) {
        let (s, v, _) = pedir_como(&app, None, metodo.clone(), &ruta, cuerpo.clone()).await;
        assert_eq!(
            (s, v["error"]["codigo"].clone()),
            (StatusCode::UNAUTHORIZED, json!("no_autenticado")),
            "{metodo} {ruta}"
        );
        let (s, _, _) = pedir_como(&app, Some("falso"), metodo.clone(), &ruta, cuerpo).await;
        assert_eq!(s, StatusCode::UNAUTHORIZED, "{metodo} {ruta}");
    }
    // Gerencia pierde `seguimiento:manejar` (el Administrador se lo quita): lee, pero no cambia nada, desde el siguiente pedido.
    let (_, roles) = leer(&app, &e.admin, &format!("/v1/empresas/{}/roles", e.empresa)).await;
    let gerencia = roles
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["nombre"] == "Gerencia")
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let ruta_permisos = format!("/v1/empresas/{}/roles/{gerencia}/permisos", e.empresa);
    let (_, p) = leer(&app, &e.admin, &ruta_permisos).await;
    let sin_manejar: Vec<_> = p["permisos"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|c| **c != json!("seguimiento:manejar"))
        .cloned()
        .collect();
    assert!(sin_manejar.len() < p["permisos"].as_array().unwrap().len());
    let (s, _) = mandar(
        &app,
        &e.admin,
        Method::PUT,
        &ruta_permisos,
        json!({"version": p["version"], "permisos": sin_manejar}),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    for (metodo, ruta, cuerpo, escribe) in todas_las_rutas(&e.empresa, &id, &tarea) {
        let (s, v, _) = pedir_como(&app, Some(&e.gerencia), metodo.clone(), &ruta, cuerpo).await;
        if escribe {
            assert_eq!(
                (s, v["error"]["codigo"].clone()),
                (StatusCode::FORBIDDEN, json!("sin_permiso")),
                "{metodo} {ruta}"
            );
        } else {
            assert_eq!(s, StatusCode::OK, "{metodo} {ruta}: {v}");
        }
    }
    // Sin `seguimiento:ver` tampoco se lee (el Administrador le quita ver y ver_todo a Marketing).
    let marketing = roles
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["nombre"] == "Marketing")
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let ruta_m = format!("/v1/empresas/{}/roles/{marketing}/permisos", e.empresa);
    let (_, p) = leer(&app, &e.admin, &ruta_m).await;
    let sin_ver: Vec<_> = p["permisos"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|c| !c.as_str().unwrap().starts_with("seguimiento:ver"))
        .cloned()
        .collect();
    let (s, _) = mandar(
        &app,
        &e.admin,
        Method::PUT,
        &ruta_m,
        json!({"version": p["version"], "permisos": sin_ver}),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let (s, v) = leer(&app, &e.marketing, &format!("{}/leads", base(&e.empresa))).await;
    assert_eq!(
        (s, v["error"]["codigo"].clone()),
        (StatusCode::FORBIDDEN, json!("sin_permiso"))
    );
}

#[tokio::test]
async fn una_empresa_o_una_oportunidad_ajena_es_404_y_la_suspendida_no_admite_cambios() {
    // Aceptación: 018-A7 y 018-A19
    let Some((app, _)) = app().await else { return };
    let e = equipo(&app).await;
    let otra = equipo(&app).await;
    let r = abrir(&app, &e.ana, &e, &telefono(1)).await;
    let (id, tarea) = (id_de(&r), r["tareas"][0]["id"].as_str().unwrap().to_owned());
    // Ana, de la empresa B, pide lo de la empresa A: la empresa no existe para ella.
    for (metodo, ruta, cuerpo, _) in todas_las_rutas(&e.empresa, &id, &tarea) {
        let (s, _, _) = pedir_como(&app, Some(&otra.ana), metodo.clone(), &ruta, cuerpo).await;
        assert_eq!(s, StatusCode::NOT_FOUND, "{metodo} {ruta}");
    }
    // Gerencia de B con la oportunidad de A por la ruta de B: 404.
    let (s, _) = leer(
        &app,
        &otra.gerencia,
        &format!("{}/oportunidades/{id}", base(&otra.empresa)),
    )
    .await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    // La empresa suspendida: admin-plataforma la lee y no la cambia; quien trabaja en ella no la ve.
    let (s, _, _) = pedir(
        &app,
        Method::POST,
        &format!("/v1/empresas/{}/suspender", e.empresa),
        None,
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    for (metodo, ruta, cuerpo, escribe) in todas_las_rutas(&e.empresa, &id, &tarea) {
        let (s, v, _) = pedir(&app, metodo.clone(), &ruta, cuerpo.clone()).await;
        if escribe {
            assert_eq!(
                (s, v["error"]["codigo"].clone()),
                (StatusCode::CONFLICT, json!("empresa_suspendida")),
                "{metodo} {ruta}"
            );
        } else {
            assert_eq!(s, StatusCode::OK, "{metodo} {ruta}: {v}");
        }
        let (s, _, _) = pedir_como(&app, Some(&e.gerencia), metodo.clone(), &ruta, cuerpo).await;
        assert_eq!(s, StatusCode::NOT_FOUND, "{metodo} {ruta}");
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// Entradas hostiles.

#[tokio::test]
async fn el_texto_hostil_se_guarda_como_texto_o_se_rechaza_sin_tocar_otras_tablas() {
    // Aceptación: 018-A25
    let Some((app, pool)) = app().await else { return };
    let e = equipo(&app).await;
    let id = id_de(&abrir(&app, &e.ana, &e, &telefono(1)).await);
    let ruta = format!("{}/interacciones", base(&e.empresa));
    let guardables = [
        "'; DROP TABLE seguimiento.oportunidades; --",
        "100 % _seguro_",
        "ñandú 🙂 日本語 \" \\ ' \n con salto",
        "<script>alert(1)</script>",
    ];
    for t in guardables {
        let (s, v) = mandar(
            &app,
            &e.ana,
            Method::POST,
            &ruta,
            json!({"oportunidad_id": id, "tipo": "nota", "texto": t}),
        )
        .await;
        assert_eq!(
            (s, v["texto"].clone()),
            (StatusCode::CREATED, json!(t.trim())),
            "{t:?}"
        );
    }
    let (_, f) = leer(&app, &e.ana, &format!("{}/oportunidades/{id}", base(&e.empresa))).await;
    let textos: Vec<_> = f["linea_de_tiempo"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|x| x["texto"].as_str())
        .collect();
    assert!(guardables.iter().all(|t| textos.contains(&t.trim())));
    // Rechazados: nulo, controles, larguísimo (422 por el tope del dominio; el cuerpo de 100 000 caracteres, 413 por el del pedido).
    for t in ["\u{0}", "a\u{7}b", &"x".repeat(3000)] {
        let (s, _) = mandar(
            &app,
            &e.ana,
            Method::POST,
            &ruta,
            json!({"oportunidad_id": id, "tipo": "nota", "texto": t}),
        )
        .await;
        assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    }
    let (s, _) = mandar(
        &app,
        &e.ana,
        Method::POST,
        &ruta,
        json!({"oportunidad_id": id, "tipo": "nota", "texto": "x".repeat(100_000)}),
    )
    .await;
    assert_eq!(s, StatusCode::PAYLOAD_TOO_LARGE);
    // Teléfonos, orígenes, ids y filtros hostiles.
    let crear = format!("{}/oportunidades", base(&e.empresa));
    for tel in [
        "'; DROP TABLE x; --",
        "+51'; --",
        "\u{0}",
        &format!("+{}", "9".repeat(5000)),
    ] {
        let (s, v) = mandar(
            &app,
            &e.ana,
            Method::POST,
            &crear,
            json!({"telefono": tel, "marca_id": e.marca}),
        )
        .await;
        assert_eq!(
            (s, v["error"]["campo"].clone()),
            (StatusCode::UNPROCESSABLE_ENTITY, json!("telefono")),
            "{tel:.20}"
        );
    }
    let (s, _) = mandar(
        &app,
        &e.ana,
        Method::POST,
        &crear,
        json!({"telefono": telefono(9), "marca_id": e.marca, "origen": "x'; --"}),
    )
    .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    for q in [
        "estado=%27%3B+DROP+TABLE+x%3B--",
        "marca_id=%27",
        "limite=999999999999",
    ] {
        let (s, _) = leer(&app, &e.ana, &format!("{}/leads?{q}", base(&e.empresa))).await;
        assert!(s.is_client_error(), "{q}: {s}");
    }
    let (s, _) = leer(
        &app,
        &e.ana,
        &format!("{}/oportunidades/no-es-un-id", base(&e.empresa)),
    )
    .await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    // Todo sigue en su lugar: la oportunidad y sus tablas.
    assert_eq!(contar(&pool, &e.empresa, "seguimiento.oportunidades").await, 1);
    assert_eq!(contar(&pool, &e.empresa, "seguimiento.interacciones").await, 4);
}

// ---------------------------------------------------------------------------------------------------------------------
// Seguridad por fila, privilegios y restricciones directo en la base.

const TABLAS: [&str; 7] = [
    "seguimiento.leads",
    "seguimiento.lead_respuestas",
    "seguimiento.oportunidades",
    "seguimiento.oportunidad_etapas",
    "seguimiento.tareas",
    "seguimiento.interacciones",
    "seguimiento.auditoria",
];

/// Una empresa con una oportunidad de Ana: devuelve el equipo y los ids de su oportunidad, su contacto y su tarea.
async fn con_una_oportunidad(app: &Router) -> (Equipo, String, String, String) {
    let e = equipo(app).await;
    let r = abrir(app, &e.ana, &e, &telefono(1)).await;
    let (id, contacto, tarea) = (
        id_de(&r),
        r["contacto"]["id"].as_str().unwrap().to_owned(),
        r["tareas"][0]["id"].as_str().unwrap().to_owned(),
    );
    (e, id, contacto, tarea)
}

#[tokio::test]
async fn la_seguridad_por_fila_solo_deja_ver_y_escribir_la_empresa_fijada() {
    // Aceptación: 018-A20
    let Some((app, pool)) = app().await else { return };
    let (a, _, _, _) = con_una_oportunidad(&app).await;
    let (b, id_b, contacto_b, _) = con_una_oportunidad(&app).await;
    // Sin empresa fijada, cero filas en las siete tablas.
    for tabla in TABLAS {
        let n: i64 = sqlx::query_scalar(sqlx::AssertSqlSafe(format!("SELECT count(*) FROM {tabla}")))
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(n, 0, "{tabla} sin empresa fijada");
    }
    // Con la empresa A fijada, solo lo suyo.
    assert_eq!(contar(&pool, &a.empresa, "seguimiento.oportunidades").await, 1);
    assert_eq!(contar(&pool, &a.empresa, "seguimiento.tareas").await, 4);
    let mut tx = transaccion_de(&pool, EmpresaId::desde(uuid(&a.empresa)))
        .await
        .unwrap();
    let de_b: i64 = sqlx::query_scalar("SELECT count(*) FROM seguimiento.oportunidades WHERE id = $1")
        .bind(uuid(&id_b))
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    assert_eq!(de_b, 0, "la oportunidad de B no se ve desde A");
    // Cambiar lo de B desde A no toca nada.
    let tocadas = sqlx::query("UPDATE seguimiento.oportunidades SET etapa = 'cliente' WHERE id = $1")
        .bind(uuid(&id_b))
        .execute(&mut *tx)
        .await
        .unwrap()
        .rows_affected();
    assert_eq!(tocadas, 0);
    tx.rollback().await.unwrap();
    // Escribir una fila de B con la empresa A fijada lo rechaza PostgreSQL (42501) en cada tabla que se puede escribir.
    let escrituras: [(&str, &'static str); 5] = [
        (
            "oportunidades",
            "INSERT INTO seguimiento.oportunidades (empresa_id, contacto_id, marca_id) VALUES ($1, $2, $3)",
        ),
        (
            "leads",
            "INSERT INTO seguimiento.leads (empresa_id, contacto_id, origen) SELECT $1, $2, 'landing'",
        ),
        (
            "etapas",
            "INSERT INTO seguimiento.oportunidad_etapas (empresa_id, oportunidad_id, etapa) SELECT $1, $3, 'nuevo'",
        ),
        (
            "tareas",
            "INSERT INTO seguimiento.tareas (empresa_id, oportunidad_id, canal, texto, vence_en) SELECT $1, $3, 'llamada', 'x', now()",
        ),
        (
            "interacciones",
            "INSERT INTO seguimiento.interacciones (empresa_id, contacto_id, oportunidad_id, tipo, texto) SELECT $1, $2, $3, 'nota', 'x'",
        ),
    ];
    for (nombre, sql) in escrituras {
        let mut tx = transaccion_de(&pool, EmpresaId::desde(uuid(&a.empresa)))
            .await
            .unwrap();
        let r = sqlx::query(sql)
            .bind(uuid(&b.empresa))
            .bind(uuid(&contacto_b))
            .bind(uuid(&id_b))
            .execute(&mut *tx)
            .await;
        assert_eq!(codigo(r), Some("42501".into()), "{nombre}");
    }
    let mut tx = transaccion_de(&pool, EmpresaId::desde(uuid(&a.empresa)))
        .await
        .unwrap();
    let r = sqlx::query(
        "INSERT INTO seguimiento.auditoria (empresa_id, actor_tipo, accion, entidad, resultado) VALUES ($1, 'sistema', 'x', 'y', 'hecho')",
    )
    .bind(uuid(&b.empresa))
    .execute(&mut *tx)
    .await;
    assert_eq!(codigo(r), Some("42501".into()), "auditoria");
}

#[tokio::test]
async fn crm_app_no_borra_nada_y_solo_actualiza_oportunidades_y_tareas() {
    // Aceptación: 018-A20
    let Some((app, pool)) = app().await else { return };
    let (e, id, _, _) = con_una_oportunidad(&app).await;
    let fijada = EmpresaId::desde(uuid(&e.empresa));
    for tabla in TABLAS {
        let mut tx = transaccion_de(&pool, fijada).await.unwrap();
        let r = sqlx::query(sqlx::AssertSqlSafe(format!("DELETE FROM {tabla}")))
            .execute(&mut *tx)
            .await;
        assert_eq!(codigo(r), Some("42501".into()), "DELETE en {tabla}");
        let mut tx = transaccion_de(&pool, fijada).await.unwrap();
        let r = sqlx::query(sqlx::AssertSqlSafe(format!("TRUNCATE {tabla}")))
            .execute(&mut *tx)
            .await;
        assert_eq!(codigo(r), Some("42501".into()), "TRUNCATE en {tabla}");
    }
    // El historial, las interacciones, los leads, sus respuestas y la auditoría no se corrigen (de un lead solo se completan
    // `completado_en`, `calificado` y `puntaje`, y de sus respuestas la `respuesta`: spec 027, lo prueba registro_landing).
    for (tabla, columna) in [
        ("seguimiento.oportunidad_etapas", "etapa"),
        ("seguimiento.interacciones", "texto"),
        ("seguimiento.leads", "origen"),
        ("seguimiento.lead_respuestas", "pregunta_id"),
        ("seguimiento.auditoria", "accion"),
    ] {
        let mut tx = transaccion_de(&pool, fijada).await.unwrap();
        let r = sqlx::query(sqlx::AssertSqlSafe(format!(
            "UPDATE {tabla} SET {columna} = {columna}"
        )))
        .execute(&mut *tx)
        .await;
        assert_eq!(codigo(r), Some("42501".into()), "UPDATE en {tabla}");
    }
    // Lo que sí cambia: las oportunidades y las tareas.
    mutar(&pool, &e.empresa, COMO_INSCRITA, &id, None).await;
    mutar(&pool, &e.empresa, TAREAS_EN, &id, Some(5)).await;
    // La app no es superusuario ni se salta la seguridad por fila.
    let (super_, salta): (bool, bool) =
        sqlx::query_as("SELECT rolsuper, rolbypassrls FROM pg_roles WHERE rolname = current_user")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!((super_, salta), (false, false));
}

#[tokio::test]
async fn las_claves_foraneas_y_las_restricciones_de_la_base_protegen_lo_que_la_app_no_revisa() {
    // Aceptación: 018-A20
    let Some((app, pool)) = app().await else { return };
    let (a, id_a, contacto_a, _) = con_una_oportunidad(&app).await;
    let (b, _, contacto_b, _) = con_una_oportunidad(&app).await;
    let fijada = EmpresaId::desde(uuid(&a.empresa));
    // Una sentencia dentro de su propia transacción de A; devuelve el código de error.
    async fn intentar(
        pool: &PgPool,
        empresa: EmpresaId,
        sql: &'static str,
        binds: &[Uuid],
    ) -> Option<String> {
        let mut tx = transaccion_de(pool, empresa).await.unwrap();
        let mut q = sqlx::query(sql);
        for b in binds {
            q = q.bind(*b);
        }
        codigo(q.execute(&mut *tx).await)
    }
    let (ea, id, ca, cb, aa, ab) = (
        uuid(&a.empresa),
        uuid(&id_a),
        uuid(&contacto_a),
        uuid(&contacto_b),
        uuid(&a.ana_id),
        uuid(&b.ana_id),
    );
    // Mezclar empresas: el contacto de B en una oportunidad de A, el asesor de B y una interacción con otro contacto.
    let casos: [(&str, &'static str, Vec<Uuid>, &str); 10] = [
        (
            "contacto de otra empresa en una oportunidad",
            "INSERT INTO seguimiento.oportunidades (empresa_id, contacto_id, marca_id) VALUES ($1, $2, gen_random_uuid())",
            vec![ea, cb],
            "23503",
        ),
        (
            "asesor de otra empresa",
            "UPDATE seguimiento.oportunidades SET asesor_id = $2 WHERE id = $1",
            vec![id, ab],
            "23503",
        ),
        (
            "responsable de otra empresa",
            "UPDATE seguimiento.tareas SET responsable_id = $2 WHERE oportunidad_id = $1",
            vec![id, ab],
            "23503",
        ),
        (
            "interacción con el contacto de otra oportunidad",
            "INSERT INTO seguimiento.interacciones (empresa_id, contacto_id, oportunidad_id, tipo, texto) VALUES ($1, $3, $2, 'nota', 'x')",
            vec![ea, id, cb],
            "23503",
        ),
        (
            "perdido sin motivo",
            "UPDATE seguimiento.oportunidades SET etapa = 'perdido' WHERE id = $1",
            vec![id],
            "23514",
        ),
        (
            "motivo en una etapa que no es perdido",
            "UPDATE seguimiento.oportunidades SET motivo_perdida = 'caro' WHERE id = $1",
            vec![id],
            "23514",
        ),
        (
            "una etapa que no existe",
            "UPDATE seguimiento.oportunidades SET etapa = 'ganado' WHERE id = $1",
            vec![id],
            "23514",
        ),
        (
            "un paso de cadencia que no existe",
            "INSERT INTO seguimiento.tareas (empresa_id, oportunidad_id, canal, paso_cadencia, texto, vence_en) VALUES ($1, $2, 'llamada', 5, 'x', now())",
            vec![ea, id],
            "23514",
        ),
        (
            "el mismo paso de cadencia dos veces",
            "INSERT INTO seguimiento.tareas (empresa_id, oportunidad_id, canal, paso_cadencia, texto, vence_en) VALUES ($1, $2, 'llamada', 0, 'x', now())",
            vec![ea, id],
            "23505",
        ),
        (
            "una interacción del bot con persona",
            "INSERT INTO seguimiento.interacciones (empresa_id, contacto_id, oportunidad_id, autor_tipo, autor_id, tipo, texto)
             VALUES ($1, $3, $2, 'bot', $4, 'nota', 'x')",
            vec![ea, id, ca, aa],
            "23514",
        ),
    ];
    for (nombre, sql, binds, esperado) in casos {
        assert_eq!(
            intentar(&pool, fijada, sql, &binds).await,
            Some(esperado.into()),
            "{nombre}"
        );
    }
    assert_eq!(
        intentar(
            &pool,
            fijada,
            "INSERT INTO seguimiento.leads (empresa_id, contacto_id, origen) VALUES ($1, $2, 'tiktok')",
            &[ea, ca]
        )
        .await,
        Some("23514".into()),
        "origen desconocido"
    );
}

#[tokio::test]
async fn las_siete_tablas_tienen_la_seguridad_por_fila_activa_forzada_y_con_su_politica() {
    // Aceptación: 018-A20
    let Some((_, pool)) = app().await else { return };
    for tabla in TABLAS {
        let (activa, forzada): (bool, bool) = sqlx::query_as(
            "SELECT relrowsecurity, relforcerowsecurity FROM pg_class WHERE oid = $1::regclass",
        )
        .bind(tabla)
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!((activa, forzada), (true, true), "{tabla}");
        let nombre = tabla.trim_start_matches("seguimiento.");
        let politicas: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM pg_policies WHERE schemaname = 'seguimiento' AND tablename = $1
               AND policyname = 'por_empresa' AND qual LIKE '%app.empresa_id%' AND with_check LIKE '%app.empresa_id%'",
        )
        .bind(nombre)
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(politicas, 1, "{tabla} necesita su política por_empresa");
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// Auditoría y la API del bot.

fn servicios(
    pool: &PgPool,
) -> (
    std::sync::Arc<crm_api::ComandosDeSeguimiento>,
    std::sync::Arc<crm_api::ConsultasDeSeguimiento>,
) {
    use std::sync::Arc;
    let empresas = Arc::new(empresas_application::ServicioConsultasEmpresas::nuevo(
        empresas_outbound::LecturaEmpresasPg::nuevo(pool.clone()),
    ));
    let (cc, cq) = crm_api::servicios_de_contactos(pool, &empresas);
    let usuarios = Arc::new(usuarios_application::ServicioConsultasUsuarios::nuevo(
        usuarios_outbound::LecturaUsuariosPg::nuevo(pool.clone()),
        usuarios_outbound::EmpresasPorApi(Arc::clone(&empresas)),
    ));
    crm_api::servicios_de_seguimiento(pool, &empresas, &cc, &cq, &usuarios)
}

#[tokio::test]
async fn cada_cambio_deja_su_fila_con_quien_lo_hizo_y_el_pedido_sin_datos_personales() {
    // Aceptación: 018-A22
    let Some((app, pool)) = app().await else { return };
    let e = equipo(&app).await;
    let r = abrir(&app, &e.ana, &e, &telefono(1)).await;
    let (id, t0) = (id_de(&r), r["tareas"][0]["id"].as_str().unwrap().to_owned());
    let b = base(&e.empresa);
    mandar(
        &app,
        &e.ana,
        Method::POST,
        &format!("{b}/tareas/{t0}/hecha"),
        json!({}),
    )
    .await;
    let (s, _, pedido_etapa) = pedir_como(
        &app,
        Some(&e.ana),
        Method::PATCH,
        &format!("{b}/oportunidades/{id}/etapa"),
        Some(json!({"version": 1, "etapa": "perdido", "motivo_perdida": "Se fue a otra escuela"})),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    mandar(
        &app,
        &e.gerencia,
        Method::PATCH,
        &format!("{b}/oportunidades/{id}/asesor"),
        json!({"version": 2, "asesor_id": e.beto_id}),
    )
    .await;
    mandar(
        &app,
        &e.beto,
        Method::POST,
        &format!("{b}/interacciones"),
        json!({"oportunidad_id": id, "tipo": "correo", "texto": "Texto privado del correo"}),
    )
    .await;
    let filas = auditoria(&pool, &e.empresa).await;
    let resumen: Vec<(&str, &str)> = filas.iter().map(|f| (f.0.as_str(), f.1.as_str())).collect();
    assert_eq!(
        resumen,
        vec![
            ("crear", "oportunidad"),
            ("hacer_tarea", "tarea"),
            ("cambiar_etapa", "oportunidad"),
            ("cancelar_tareas", "oportunidad"),
            ("cambiar_asesor", "oportunidad"),
            ("registrar", "interaccion"),
            ("atender", "oportunidad"),
        ]
    );
    // Quién: Ana creó, marcó y movió (y al cerrar se cancelaron las tareas); Gerencia (otra persona) cambió el asesor; Beto hizo lo demás. Todas llevan el id del pedido.
    let quien: Vec<_> = filas.iter().map(|f| f.4.unwrap().to_string()).collect();
    assert!(quien[..4].iter().all(|q| *q == e.ana_id));
    assert_ne!(quien[4], e.ana_id);
    assert_eq!(&quien[5..], &[e.beto_id.clone(), e.beto_id.clone()]);
    assert!(filas.iter().all(|f| f.3 == "equipo" && f.5.is_some()));
    assert_eq!(
        filas[2].5.as_deref(),
        pedido_etapa.as_deref(),
        "el id del pedido cruza con las trazas"
    );
    assert_eq!(filas[2].2, Some(uuid(&id)));
    let cambios: Value = serde_json::from_str(filas[2].6.as_deref().unwrap()).unwrap();
    assert_eq!(
        cambios,
        json!({"antes": {"etapa": "nuevo"}, "despues": {"etapa": "perdido"}}),
        "sin el motivo"
    );
    assert_eq!(
        serde_json::from_str::<Value>(filas[4].6.as_deref().unwrap()).unwrap()["despues"],
        json!({"asesor_id": e.beto_id})
    );
    // Nada de texto libre ni de datos personales en lo que se anotó.
    let todo = filas.iter().filter_map(|f| f.6.clone()).collect::<String>();
    for secreto in ["Se fue a otra escuela", "Texto privado", &telefono(1)] {
        assert!(!todo.contains(secreto), "la auditoría guardó «{secreto}»");
    }
    // La ve admin-plataforma junto a la de los otros módulos.
    let (s, a, _) = pedir(
        &app,
        Method::GET,
        &format!("/v1/empresas/{}/auditoria?limite=100", e.empresa),
        None,
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let entidades: std::collections::BTreeSet<_> = a["datos"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["entidad"].as_str().unwrap())
        .collect();
    assert!(
        ["oportunidad", "tarea", "interaccion", "membresia", "contacto"]
            .iter()
            .all(|n| entidades.contains(n)),
        "{entidades:?}"
    );
}

#[tokio::test]
async fn si_la_fila_de_auditoria_falla_el_cambio_no_se_guarda() {
    // Aceptación: 018-A22
    use kernel::{Actor, ContactoId, MarcaId, OportunidadId, TareaId, UsuarioId, Version};
    use seguimiento_application::{
        CambiarAsesor, ComandosSeguimiento, CrearOportunidad, MoverDeEtapa, RegistrarInteraccion,
    };
    let Some((app, pool)) = app().await else { return };
    let (e, id, _, tarea) = con_una_oportunidad(&app).await;
    let (comandos, _) = servicios(&pool);
    let empresa = EmpresaId::desde(uuid(&e.empresa));
    let admin = Actor {
        usuario: None,
        admin_plataforma: true,
        membresias: vec![],
    };
    let (oportunidad, tarea) = (OportunidadId::desde(uuid(&id)), TareaId::desde(uuid(&tarea)));
    let antes = (
        contar(&pool, &e.empresa, "seguimiento.oportunidades").await,
        auditoria(&pool, &e.empresa).await.len(),
    );
    // La fila de auditoría no admite un id de pedido de más de 100 caracteres (la tabla lo exige): con uno así, la fila falla
    // en cada cambio y, como va en la misma transacción, el cambio también.
    let falla = plataforma::auditoria::con_id_de_pedido("x".repeat(101), async {
        let crear = comandos
            .crear(
                &admin,
                empresa,
                CrearOportunidad {
                    telefono: "+51955555555".into(),
                    marca_id: MarcaId::desde(e.marca),
                    origen: Some("landing".into()),
                    asesor_id: None,
                },
            )
            .await;
        let mover = comandos
            .mover_de_etapa(
                &admin,
                empresa,
                oportunidad,
                MoverDeEtapa {
                    version: Version(1),
                    etapa: "inscrito".into(),
                    motivo_perdida: None,
                },
            )
            .await;
        let asesor = comandos
            .cambiar_asesor(
                &admin,
                empresa,
                oportunidad,
                CambiarAsesor {
                    version: Version(1),
                    asesor_id: Some(UsuarioId::desde(uuid(&e.beto_id))),
                },
            )
            .await;
        let hecha = comandos.marcar_tarea_hecha(&admin, empresa, tarea).await;
        let interaccion = comandos
            .registrar_interaccion(
                &admin,
                empresa,
                RegistrarInteraccion {
                    oportunidad_id: oportunidad,
                    tipo: "nota".into(),
                    texto: "hola".into(),
                },
            )
            .await;
        (
            crear.is_err(),
            mover.is_err(),
            asesor.is_err(),
            hecha.is_err(),
            interaccion.is_err(),
        )
    })
    .await;
    assert_eq!(
        falla,
        (true, true, true, true, true),
        "si la fila falla, el cambio falla"
    );
    // Nada se guardó: la misma oportunidad, en su versión 1, sin lead nuevo, sin hecha, sin interacciones, sin contacto de más.
    assert_eq!(
        (
            contar(&pool, &e.empresa, "seguimiento.oportunidades").await,
            auditoria(&pool, &e.empresa).await.len()
        ),
        antes
    );
    assert_eq!(contar(&pool, &e.empresa, "seguimiento.leads").await, 0);
    assert_eq!(contar(&pool, &e.empresa, "seguimiento.interacciones").await, 0);
    assert_eq!(
        contar(&pool, &e.empresa, "seguimiento.oportunidad_etapas").await,
        1
    );
    let (_, f) = leer(&app, &e.ana, &format!("{}/oportunidades/{id}", base(&e.empresa))).await;
    assert_eq!(
        (
            f["version"].clone(),
            f["etapa"].clone(),
            f["intentos"].clone(),
            f["atendido_en"].clone()
        ),
        (json!(1), json!("nuevo"), json!(0), Value::Null)
    );
    let _ = ContactoId::desde(Uuid::nil());
}

#[tokio::test]
async fn la_api_del_bot_anota_en_la_linea_de_tiempo_sin_marcar_la_atencion() {
    // Aceptación: 018-A15
    use kernel::{EmpresaId, OportunidadId};
    use seguimiento_api::{ErrorInteraccionDelBot, RegistrarInteraccionDelBot};
    let Some((app, pool)) = app().await else { return };
    let (e, id, _, _) = con_una_oportunidad(&app).await;
    let otra = equipo(&app).await;
    let (comandos, _) = servicios(&pool);
    let empresa = EmpresaId::desde(uuid(&e.empresa));
    let oportunidad = OportunidadId::desde(uuid(&id));
    comandos
        .registrar_interaccion_del_bot(empresa, oportunidad, "Le envió fechas y precio")
        .await
        .unwrap();
    let (_, f) = leer(&app, &e.ana, &format!("{}/oportunidades/{id}", base(&e.empresa))).await;
    assert_eq!(f["atendido_en"], Value::Null, "el bot no cuenta");
    assert_eq!(f["estado"], json!("sin-atender"));
    let entrada = &f["linea_de_tiempo"][0];
    assert_eq!(
        (
            entrada["autor_tipo"].clone(),
            entrada["texto"].clone(),
            entrada["autor_id"].clone()
        ),
        (json!("bot"), json!("Le envió fechas y precio"), Value::Null)
    );
    let filas = auditoria(&pool, &e.empresa).await;
    assert_eq!(
        (filas[1].0.as_str(), filas[1].3.as_str(), filas[1].4),
        ("registrar", "sistema", None)
    );
    // Una persona después sí la marca; lo ajeno, vacío y suspendido se rechaza.
    let (s, i) = mandar(
        &app,
        &e.ana,
        Method::POST,
        &format!("{}/interacciones", base(&e.empresa)),
        json!({"oportunidad_id": id, "tipo": "whatsapp", "texto": "Le escribí"}),
    )
    .await;
    assert_eq!(
        (s, i["marco_atencion"].clone()),
        (StatusCode::CREATED, json!(true))
    );
    assert_eq!(
        comandos
            .registrar_interaccion_del_bot(empresa, oportunidad, "  ")
            .await,
        Err(ErrorInteraccionDelBot::TextoInvalido)
    );
    let ajena = EmpresaId::desde(uuid(&otra.empresa));
    assert_eq!(
        comandos
            .registrar_interaccion_del_bot(ajena, oportunidad, "hola")
            .await,
        Err(ErrorInteraccionDelBot::NoExiste)
    );
    let (s, _, _) = pedir(
        &app,
        Method::POST,
        &format!("/v1/empresas/{}/suspender", e.empresa),
        None,
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(
        comandos
            .registrar_interaccion_del_bot(empresa, oportunidad, "hola")
            .await,
        Err(ErrorInteraccionDelBot::EmpresaSuspendida)
    );
}

#[tokio::test]
async fn una_nota_no_marca_la_atencion_pero_un_whatsapp_o_un_correo_si() {
    // Aceptación: 018-A15
    let Some((app, pool)) = app().await else { return };
    let e = equipo(&app).await;
    let ruta = format!("{}/interacciones", base(&e.empresa));
    let ficha = |id: &str| format!("{}/oportunidades/{id}", base(&e.empresa));
    for (n, (tipo, marca)) in [
        ("nota", false),
        ("whatsapp", true),
        ("correo", true),
        ("llamada", true),
    ]
    .into_iter()
    .enumerate()
    {
        let id = id_de(&abrir(&app, &e.ana, &e, &telefono(n as u32)).await);
        let (s, i) = mandar(
            &app,
            &e.ana,
            Method::POST,
            &ruta,
            json!({"oportunidad_id": id, "tipo": tipo, "texto": "Hola"}),
        )
        .await;
        assert_eq!(
            (s, i["marco_atencion"].clone()),
            (StatusCode::CREATED, json!(marca)),
            "{tipo}: {i}"
        );
        let (_, f) = leer(&app, &e.ana, &ficha(&id)).await;
        assert_eq!(f["atendido_en"].is_string(), marca, "{tipo}");
        assert_eq!(f["estado"] == json!("sin-atender"), !marca, "{tipo}");
    }
    // La nota sola no deja la oportunidad atendida: no se anota «atender».
    let atender = auditoria(&pool, &e.empresa)
        .await
        .into_iter()
        .filter(|f| f.0 == "atender")
        .count();
    assert_eq!(atender, 3);
}

// ---------------------------------------------------------------------------------------------------------------------
// Una sola oportunidad abierta por contacto y marca (decisión del 2026-12-16).

/// Pide abrir una oportunidad y devuelve el estado y el cuerpo, sin exigir que salga bien.
async fn intentar_abrir(
    app: &Router,
    token: &str,
    empresa: &str,
    tel: &str,
    marca: Uuid,
) -> (StatusCode, Value) {
    let ruta = format!("{}/oportunidades", base(empresa));
    mandar(
        app,
        token,
        Method::POST,
        &ruta,
        json!({"telefono": tel, "marca_id": marca}),
    )
    .await
}

#[tokio::test]
async fn un_contacto_no_tiene_dos_oportunidades_abiertas_en_la_misma_marca() {
    // Aceptación: 018-A26
    let Some((app, pool)) = app().await else { return };
    let e = equipo(&app).await;
    let primera = id_de(&abrir(&app, &e.ana, &e, &telefono(1)).await);
    // La misma persona y la misma marca: 409 con el id de la que ya existe si quien pide la ve (su asesor, o quien ve todo; aunque
    // escriba otro formato). Beto no ve la de Ana: el 409 sale sin el id (018-R19).
    for (token, tel, existente) in [
        (&e.ana, telefono(1), json!(primera)),
        (&e.beto, telefono(1), Value::Null),
        (&e.gerencia, "+51 97 0000001".replace(' ', ""), json!(primera)),
    ] {
        let (s, v) = intentar_abrir(&app, token, &e.empresa, &tel, e.marca).await;
        assert_eq!(
            (s, v["error"]["codigo"].clone(), v["error"]["existente"].clone()),
            (StatusCode::CONFLICT, json!("ya_existe"), existente),
            "{v}"
        );
    }
    assert_eq!(contar(&pool, &e.empresa, "seguimiento.oportunidades").await, 1);
    assert_eq!(
        contar(&pool, &e.empresa, "seguimiento.tareas").await,
        4,
        "el 409 no deja ni una cadencia"
    );
    // Otra marca y otra persona sí.
    let otra_marca = crear_marca(&app, &e.admin, &e.empresa).await;
    assert_eq!(
        intentar_abrir(&app, &e.ana, &e.empresa, &telefono(1), otra_marca)
            .await
            .0,
        StatusCode::CREATED
    );
    assert_eq!(
        intentar_abrir(&app, &e.ana, &e.empresa, &telefono(2), e.marca)
            .await
            .0,
        StatusCode::CREATED
    );
    // Cerrada (cliente o perdido) libera el lugar.
    let etapa = format!("{}/oportunidades/{primera}/etapa", base(&e.empresa));
    let (s, _) = mandar(
        &app,
        &e.ana,
        Method::PATCH,
        &etapa,
        json!({"version": 1, "etapa": "cliente"}),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let (s, segunda) = intentar_abrir(&app, &e.ana, &e.empresa, &telefono(1), e.marca).await;
    assert_eq!(s, StatusCode::CREATED, "{segunda}");
    let segunda = id_de(&segunda);
    // Reabrir la cerrada choca con la que ya está abierta, y dice cuál.
    let (s, v) = mandar(
        &app,
        &e.ana,
        Method::PATCH,
        &etapa,
        json!({"version": 2, "etapa": "contactado"}),
    )
    .await;
    assert_eq!(
        (s, v["error"]["codigo"].clone(), v["error"]["existente"].clone()),
        (StatusCode::CONFLICT, json!("ya_existe"), json!(segunda)),
        "{v}"
    );
    // Cuando la otra se cierra, ya se puede reabrir; y entonces la que se cerró ya no deja abrir otra.
    let otra = format!("{}/oportunidades/{segunda}/etapa", base(&e.empresa));
    let (s, _) = mandar(
        &app,
        &e.ana,
        Method::PATCH,
        &otra,
        json!({"version": 1, "etapa": "perdido", "motivo_perdida": "No contestó"}),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let (s, v) = mandar(
        &app,
        &e.ana,
        Method::PATCH,
        &etapa,
        json!({"version": 2, "etapa": "contactado"}),
    )
    .await;
    assert_eq!((s, v["version"].clone()), (StatusCode::OK, json!(3)), "{v}");
    assert_eq!(
        intentar_abrir(&app, &e.ana, &e.empresa, &telefono(1), e.marca)
            .await
            .0,
        StatusCode::CONFLICT
    );
    // La base lo exige sola: una segunda abierta escrita directo también se rechaza (23505).
    let mut tx = transaccion_de(&pool, EmpresaId::desde(uuid(&e.empresa)))
        .await
        .unwrap();
    let r = sqlx::query(
        "INSERT INTO seguimiento.oportunidades (empresa_id, contacto_id, marca_id)
         SELECT empresa_id, contacto_id, marca_id FROM seguimiento.oportunidades WHERE id = $1",
    )
    .bind(uuid(&primera))
    .execute(&mut *tx)
    .await;
    assert_eq!(codigo(r), Some("23505".into()));
}

#[tokio::test]
async fn cinco_pedidos_a_la_vez_para_la_misma_persona_y_marca_dejan_una_sola_oportunidad() {
    // Aceptación: 018-A26
    let Some((app, pool)) = app().await else { return };
    let e = equipo(&app).await;
    let pedidos = (0..5).map(|_| {
        let (app, token, empresa) = (app.clone(), e.ana.clone(), e.empresa.clone());
        async move { intentar_abrir(&app, &token, &empresa, &telefono(7), e.marca).await }
    });
    let resultados = futures_util_join(pedidos).await;
    let creadas: Vec<_> = resultados.iter().filter(|r| r.0 == StatusCode::CREATED).collect();
    assert_eq!(creadas.len(), 1, "{resultados:?}");
    let id = id_de(&creadas[0].1);
    for (s, v) in resultados.iter().filter(|r| r.0 != StatusCode::CREATED) {
        assert_eq!(
            (*s, v["error"]["existente"].clone()),
            (StatusCode::CONFLICT, json!(id)),
            "{v}"
        );
    }
    assert_eq!(contar(&pool, &e.empresa, "seguimiento.oportunidades").await, 1);
    assert_eq!(contar(&pool, &e.empresa, "seguimiento.tareas").await, 4);
    assert_eq!(
        contar(&pool, &e.empresa, "seguimiento.oportunidad_etapas").await,
        1
    );
}

/// Espera a todos los pedidos a la vez (sin sumar una dependencia: `tokio::spawn` de cada uno).
async fn futures_util_join<F>(pedidos: impl IntoIterator<Item = F>) -> Vec<(StatusCode, Value)>
where
    F: std::future::Future<Output = (StatusCode, Value)> + Send + 'static,
{
    let tareas: Vec<_> = pedidos.into_iter().map(tokio::spawn).collect();
    let mut salidas = Vec::new();
    for t in tareas {
        salidas.push(t.await.unwrap());
    }
    salidas
}

// ---------------------------------------------------------------------------------------------------------------------
// Cerrar cancela las tareas pendientes y reabrir arma la cadencia de nuevo (decisión del 2026-12-16).

#[tokio::test]
async fn cerrar_cancela_las_tareas_pendientes_y_reabrir_arma_la_cadencia_de_nuevo() {
    // Aceptación: 018-A27
    let Some((app, pool)) = app().await else { return };
    let e = equipo(&app).await;
    let r = abrir(&app, &e.ana, &e, &telefono(1)).await;
    let (id, t0, t1) = (
        id_de(&r),
        r["tareas"][0]["id"].as_str().unwrap().to_owned(),
        r["tareas"][1]["id"].as_str().unwrap().to_owned(),
    );
    let (ficha, etapa, hoy) = (
        format!("{}/oportunidades/{id}", base(&e.empresa)),
        format!("{}/oportunidades/{id}/etapa", base(&e.empresa)),
        format!("{}/tareas-hoy", base(&e.empresa)),
    );
    // Atendida y con su tarea del día 1 vencida: sale en las tareas de hoy. La del día 0 ya se hizo.
    mutar(&pool, &e.empresa, ATENDER, &id, Some(5)).await;
    let (s, _) = mandar(
        &app,
        &e.ana,
        Method::POST,
        &format!("{}/tareas/{t0}/hecha", base(&e.empresa)),
        json!({}),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    mutar(&pool, &e.empresa, TAREAS_EN, &id, Some(-90)).await;
    let (_, antes) = leer(&app, &e.ana, &hoy).await;
    assert_eq!(antes.as_array().unwrap().len(), 1);
    // Cerrarla cancela las 3 pendientes: no salen en «hoy», la ficha las dice canceladas y no se pueden marcar.
    let (s, o) = mandar(
        &app,
        &e.ana,
        Method::PATCH,
        &etapa,
        json!({"version": 1, "etapa": "perdido", "motivo_perdida": "Se fue"}),
    )
    .await;
    assert_eq!((s, o["version"].clone()), (StatusCode::OK, json!(2)), "{o}");
    let (_, f) = leer(&app, &e.ana, &ficha).await;
    let estados: Vec<_> = f["cadencia"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["estado"].as_str().unwrap())
        .collect();
    assert_eq!(estados, vec!["hecho", "cancelado", "cancelado", "cancelado"]);
    assert!(f["cadencia"][1]["cancelada_en"].is_string());
    assert_eq!(
        (f["estado"].clone(), f["intentos"].clone()),
        (json!("al-dia"), json!(1))
    );
    let (_, despues) = leer(&app, &e.ana, &hoy).await;
    assert_eq!(despues, json!([]));
    let (s, v) = mandar(
        &app,
        &e.ana,
        Method::POST,
        &format!("{}/tareas/{t1}/hecha", base(&e.empresa)),
        json!({}),
    )
    .await;
    assert_eq!(
        (s, v["error"]["codigo"].clone()),
        (StatusCode::CONFLICT, json!("tarea_cancelada")),
        "{v}"
    );
    let (s, _) = mandar(
        &app,
        &e.beto,
        Method::POST,
        &format!("{}/tareas/{t1}/hecha", base(&e.empresa)),
        json!({}),
    )
    .await;
    assert_eq!(
        s,
        StatusCode::NOT_FOUND,
        "a quien no ve la oportunidad no se le dice que está cancelada"
    );
    let anotadas = |filas: &[FilaAuditoria], accion: &str| -> Vec<Value> {
        filas
            .iter()
            .filter(|f| f.0 == accion)
            .map(|f| serde_json::from_str(f.6.as_deref().unwrap()).unwrap())
            .collect()
    };
    let filas = auditoria(&pool, &e.empresa).await;
    assert_eq!(
        anotadas(&filas, "cancelar_tareas"),
        vec![json!({"antes": {"tareas_pendientes": 3}, "despues": {"tareas_pendientes": 0}})]
    );
    // De cerrada a cerrada no cambia nada en las tareas.
    let (s, _) = mandar(
        &app,
        &e.ana,
        Method::PATCH,
        &etapa,
        json!({"version": 2, "etapa": "cliente"}),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(
        anotadas(&auditoria(&pool, &e.empresa).await, "cancelar_tareas").len(),
        1
    );
    assert_eq!(contar(&pool, &e.empresa, "seguimiento.tareas").await, 4);
    // Reabrirla arma la cadencia de nuevo desde ese día: cuatro tareas nuevas, intentos en 0.
    let (s, o) = mandar(
        &app,
        &e.ana,
        Method::PATCH,
        &etapa,
        json!({"version": 3, "etapa": "contactado"}),
    )
    .await;
    assert_eq!(
        (s, o["etapa"].clone()),
        (StatusCode::OK, json!("contactado")),
        "{o}"
    );
    let (_, f) = leer(&app, &e.ana, &ficha).await;
    let pasos: Vec<_> = f["cadencia"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["dia"].as_i64().unwrap())
        .collect();
    assert_eq!(pasos, vec![0, 1, 3, 7]);
    assert_eq!(f["intentos"], json!(0));
    let reapertura = instante(&f["cadencia"][0]["vence_en"]);
    let dias: Vec<_> = f["cadencia"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| (instante(&p["vence_en"]) - reapertura).whole_days())
        .collect();
    assert_eq!(dias, vec![0, 1, 3, 7]);
    assert!(
        f["cadencia"]
            .as_array()
            .unwrap()
            .iter()
            .all(|p| p["cancelada_en"].is_null() && p["hecha_en"].is_null())
    );
    assert!(
        (OffsetDateTime::now_utc() - reapertura).whole_seconds().abs() < 60,
        "desde el día en que se reabrió"
    );
    assert_eq!(
        contar(&pool, &e.empresa, "seguimiento.tareas").await,
        8,
        "las viejas se quedan como historial"
    );
    let filas = auditoria(&pool, &e.empresa).await;
    assert_eq!(
        anotadas(&filas, "armar_cadencia"),
        vec![json!({"antes": {"tareas_pendientes": 0}, "despues": {"tareas_pendientes": 4}})]
    );
    // Y se cierra otra vez: cancela las cuatro de este ciclo, no las del anterior.
    let (s, _) = mandar(
        &app,
        &e.ana,
        Method::PATCH,
        &etapa,
        json!({"version": 4, "etapa": "cliente"}),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let filas = auditoria(&pool, &e.empresa).await;
    assert_eq!(
        anotadas(&filas, "cancelar_tareas").last().unwrap()["antes"],
        json!({"tareas_pendientes": 4})
    );
}

// ---------------------------------------------------------------------------------------------------------------------
// Asesor con la membresía activa y oportunidades sin asesor que se toman (decisión del 2026-12-16).

#[tokio::test]
async fn solo_se_asigna_un_asesor_con_la_membresia_activa_y_se_comprueba_por_usuarios() {
    // Aceptación: 018-A28
    let Some((app, pool)) = app().await else { return };
    let e = equipo(&app).await;
    let id = id_de(&abrir(&app, &e.ana, &e, &telefono(1)).await);
    let (s, _, _) = pedir(
        &app,
        Method::POST,
        &format!("/v1/empresas/{}/usuarios/{}/suspender", e.empresa, e.beto_id),
        None,
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    // Beto, suspendido, no puede ser asesor: ni al crear (y no se crea ni el contacto) ni al cambiar.
    let cuerpo = json!({"telefono": telefono(2), "marca_id": e.marca, "asesor_id": e.beto_id});
    let (s, v) = mandar(
        &app,
        &e.gerencia,
        Method::POST,
        &format!("{}/oportunidades", base(&e.empresa)),
        cuerpo,
    )
    .await;
    assert_eq!(
        (s, v["error"]["campo"].clone()),
        (StatusCode::UNPROCESSABLE_ENTITY, json!("asesor_id")),
        "{v}"
    );
    assert_eq!(contar(&pool, &e.empresa, "seguimiento.oportunidades").await, 1);
    let ruta = format!("{}/oportunidades/{id}/asesor", base(&e.empresa));
    let (s, v) = mandar(
        &app,
        &e.gerencia,
        Method::PATCH,
        &ruta,
        json!({"version": 1, "asesor_id": e.beto_id}),
    )
    .await;
    assert_eq!(
        (s, v["error"]["campo"].clone()),
        (StatusCode::UNPROCESSABLE_ENTITY, json!("asesor_id")),
        "{v}"
    );
    // Reactivado, sí.
    let (s, _, _) = pedir(
        &app,
        Method::POST,
        &format!("/v1/empresas/{}/usuarios/{}/activar", e.empresa, e.beto_id),
        None,
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let (s, v) = mandar(
        &app,
        &e.gerencia,
        Method::PATCH,
        &ruta,
        json!({"version": 1, "asesor_id": e.beto_id}),
    )
    .await;
    assert_eq!(
        (s, v["asesor_id"].clone()),
        (StatusCode::OK, json!(e.beto_id)),
        "{v}"
    );
}

#[tokio::test]
async fn quien_maneja_toma_una_oportunidad_sin_asesor_solo_para_si_y_no_quita_la_de_otro() {
    // Aceptación: 018-A28
    let Some((app, pool)) = app().await else { return };
    let e = equipo(&app).await;
    let id = id_de(&abrir(&app, &e.ana, &e, &telefono(1)).await);
    let ruta = format!("{}/oportunidades/{id}/asesor", base(&e.empresa));
    // Gerencia la deja sin asesor: ya nadie la ve entre los asesores.
    let (s, _) = mandar(
        &app,
        &e.gerencia,
        Method::PATCH,
        &ruta,
        json!({"version": 1, "asesor_id": null}),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    // Quien maneja la puede ver (para tomarla), pero todavía no cambiarla: eso lo hace su asesor o quien la toma.
    let (s, _) = leer(&app, &e.ana, &format!("{}/oportunidades/{id}", base(&e.empresa))).await;
    assert_eq!(s, StatusCode::OK);
    let (s, _) = mandar(
        &app,
        &e.ana,
        Method::PATCH,
        &format!("{}/oportunidades/{id}/etapa", base(&e.empresa)),
        json!({"version": 2, "etapa": "contactado"}),
    )
    .await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    // Beto no se la puede dar a Ana, pero sí tomarla para él.
    let (s, _) = mandar(
        &app,
        &e.beto,
        Method::PATCH,
        &ruta,
        json!({"version": 2, "asesor_id": e.ana_id}),
    )
    .await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    let (s, v) = mandar(
        &app,
        &e.beto,
        Method::PATCH,
        &ruta,
        json!({"version": 1, "asesor_id": e.beto_id}),
    )
    .await;
    assert_eq!(
        (s, v["error"]["codigo"].clone()),
        (StatusCode::CONFLICT, json!("conflicto_version")),
        "versión vieja: {v}"
    );
    let (s, v) = mandar(
        &app,
        &e.beto,
        Method::PATCH,
        &ruta,
        json!({"version": 2, "asesor_id": e.beto_id}),
    )
    .await;
    assert_eq!(
        (s, v["asesor_id"].clone(), v["version"].clone()),
        (StatusCode::OK, json!(e.beto_id), json!(3)),
        "{v}"
    );
    // Ya es de Beto: Ana no se la quita ni se la pasa.
    let (s, _) = mandar(
        &app,
        &e.ana,
        Method::PATCH,
        &ruta,
        json!({"version": 3, "asesor_id": e.ana_id}),
    )
    .await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    // Sus tareas pendientes pasaron a Beto.
    let mut tx = transaccion_de(&pool, EmpresaId::desde(uuid(&e.empresa)))
        .await
        .unwrap();
    let responsables: Vec<Uuid> = sqlx::query_scalar(
        "SELECT DISTINCT responsable_id FROM seguimiento.tareas WHERE oportunidad_id = $1",
    )
    .bind(uuid(&id))
    .fetch_all(&mut *tx)
    .await
    .unwrap();
    assert_eq!(responsables, vec![uuid(&e.beto_id)]);
}

// ---------------------------------------------------------------------------------------------------------------------
// «Hoy» se cuenta en la zona horaria de la empresa (decisión del 2026-12-16).

/// Un reloj fijo, para que «hoy» no dependa de cuándo se corre la prueba.
struct RelojFijo(OffsetDateTime);

impl seguimiento_application::ports::outbound::Reloj for RelojFijo {
    fn ahora(&self) -> OffsetDateTime {
        self.0
    }
}

#[tokio::test]
async fn hoy_se_cuenta_en_la_zona_horaria_de_la_empresa() {
    // Aceptación: 018-A29
    use kernel::{Actor, Limite};
    use seguimiento_application::{ConsultasSeguimiento, FiltroBandeja, ServicioConsultasSeguimiento};
    use std::sync::Arc;
    let Some((app, pool)) = app().await else { return };
    // Dos empresas con la misma tarea a la misma hora: una en la hora de Lima y otra en la de Auckland.
    let lima = equipo(&app).await;
    let (s, auckland, _) = pedir(
        &app,
        Method::POST,
        "/v1/empresas",
        Some(json!({"nombre": "Renaser NZ", "slug": comun::slug(), "zona_horaria": "Pacific/Auckland"})),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED, "{auckland}");
    let auckland_id = auckland["id"].as_str().unwrap().to_owned();
    let ana = correo("ana");
    agregar(&app, &auckland_id, &ana, "Atención al cliente").await;
    let ana_nz = format!("persona:{ana}");
    let marca = crear_marca(&app, comun::ADMIN, &auckland_id).await;
    let en_nz = {
        let ruta = format!("{}/oportunidades", base(&auckland_id));
        let (s, r) = mandar(
            &app,
            &ana_nz,
            Method::POST,
            &ruta,
            json!({"telefono": telefono(1), "marca_id": marca}),
        )
        .await;
        assert_eq!(s, StatusCode::CREATED, "{r}");
        id_de(&r)
    };
    let en_lima = id_de(&abrir(&app, &lima.ana, &lima, &telefono(1)).await);
    // Atendidas, con sus tareas pendientes el 16/12/2026 a las 08:00 UTC.
    const LA_TAREA: &str =
        "UPDATE seguimiento.tareas SET vence_en = '2026-12-16T08:00:00Z' WHERE oportunidad_id = $1";
    for (empresa, id) in [(&auckland_id, &en_nz), (&lima.empresa, &en_lima)] {
        mutar(&pool, empresa, ATENDER, id, Some(1)).await;
        mutar(&pool, empresa, LA_TAREA, id, None).await;
    }
    // Son las 03:00 UTC del 16/12: en Lima todavía es el 15 a las 22:00 y la tarea es de mañana; en Auckland (UTC+13) son las
    // 16:00 del 16 y la tarea, a las 21:00, es de hoy y aún no vence.
    let ahora = OffsetDateTime::parse("2026-12-16T03:00:00Z", &Rfc3339).unwrap();
    let empresas = Arc::new(empresas_application::ServicioConsultasEmpresas::nuevo(
        empresas_outbound::LecturaEmpresasPg::nuevo(pool.clone()),
    ));
    let (cc, cq) = crm_api::servicios_de_contactos(&pool, &empresas);
    let consultas = ServicioConsultasSeguimiento::nuevo(
        seguimiento_outbound::LecturaSeguimientoPg::nuevo(pool.clone()),
        seguimiento_outbound::EmpresasPorApi(Arc::clone(&empresas)),
        RelojFijo(ahora),
        seguimiento_outbound::ContactosPorApi(cc, cq),
        seguimiento_outbound::AsesoresPorApi(Arc::new(
            usuarios_application::ServicioConsultasUsuarios::nuevo(
                usuarios_outbound::LecturaUsuariosPg::nuevo(pool.clone()),
                usuarios_outbound::EmpresasPorApi(Arc::clone(&empresas)),
            ),
        )),
        seguimiento_outbound::MarcasVisiblesPorApi(Arc::new(crm_api::personas_con_marcas(&pool, &empresas))),
    );
    let admin = Actor {
        usuario: None,
        admin_plataforma: true,
        membresias: vec![],
    };
    let filtro = || FiltroBandeja {
        sin_asignar: false,
        marca: None,
        estado: None,
        limite: Limite::desde(None),
    };
    for (empresa, esperado) in [(&lima.empresa, "al-dia"), (&auckland_id, "hoy")] {
        let e = EmpresaId::desde(uuid(empresa));
        let b = consultas.bandeja(&admin, e, filtro()).await.unwrap();
        assert_eq!(b.datos.len(), 1);
        assert_eq!(b.datos[0].atencion.estado, esperado, "{empresa}");
        let hoy = consultas.tareas_de_hoy(&admin, e).await.unwrap();
        assert_eq!(hoy.len(), usize::from(esperado == "hoy"), "{empresa}");
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// «Sin asignar»: quien maneja ve también las oportunidades sin asesor (decisión del 2026-12-16).

#[tokio::test]
async fn quien_maneja_ve_en_la_bandeja_y_el_kanban_las_oportunidades_sin_asesor_pero_no_las_de_otro() {
    // Aceptación: 018-A31
    let Some((app, _)) = app().await else { return };
    let e = equipo(&app).await;
    let b = base(&e.empresa);
    let de_ana = id_de(&abrir(&app, &e.ana, &e, &telefono(1)).await);
    let de_beto = id_de(&abrir(&app, &e.beto, &e, &telefono(2)).await);
    let libre = id_de(&abrir(&app, &e.beto, &e, &telefono(3)).await);
    let (s, _) = mandar(
        &app,
        &e.gerencia,
        Method::PATCH,
        &format!("{b}/oportunidades/{libre}/asesor"),
        json!({"version": 1, "asesor_id": null}),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    // Ana ve la suya y la libre, no la de Beto; su pestaña «sin asignar» cuenta 1.
    let (_, lista) = leer(&app, &e.ana, &format!("{b}/leads")).await;
    let mut vistas = ids(&lista["datos"]);
    vistas.sort();
    let mut esperadas = vec![de_ana.clone(), libre.clone()];
    esperadas.sort();
    assert_eq!(vistas, esperadas);
    assert_eq!(lista["pestanas"]["sin_asignar"], json!(1));
    assert_eq!(lista["pestanas"]["todos"], json!(2));
    // El filtro «sin asignar» deja solo la libre, y las cuentas no cambian.
    let (_, solo) = leer(&app, &e.ana, &format!("{b}/leads?sin_asignar=true")).await;
    assert_eq!(ids(&solo["datos"]), vec![libre.clone()]);
    assert_eq!(solo["datos"][0]["asesor_id"], Value::Null);
    assert_eq!(solo["pestanas"]["todos"], json!(2));
    // En el kanban, igual; y su ficha también se puede abrir, la de Beto no.
    let (_, k) = leer(&app, &e.ana, &format!("{b}/kanban")).await;
    let mut en_kanban = ids(&k["etapas"][0]["oportunidades"]);
    en_kanban.sort();
    assert_eq!(en_kanban, esperadas);
    let (_, k) = leer(&app, &e.ana, &format!("{b}/kanban?sin_asignar=true")).await;
    assert_eq!(ids(&k["etapas"][0]["oportunidades"]), vec![libre.clone()]);
    assert_eq!(k["etapas"][0]["total"], json!(1));
    assert_eq!(
        leer(&app, &e.ana, &format!("{b}/oportunidades/{libre}")).await.0,
        StatusCode::OK
    );
    assert_eq!(
        leer(&app, &e.ana, &format!("{b}/oportunidades/{de_beto}"))
            .await
            .0,
        StatusCode::NOT_FOUND
    );
    // Quien ve todo sigue viendo todo (tres) y el filtro también le sirve.
    let (_, g) = leer(&app, &e.gerencia, &format!("{b}/leads")).await;
    assert_eq!(g["datos"].as_array().unwrap().len(), 3);
    let (_, g) = leer(&app, &e.gerencia, &format!("{b}/leads?sin_asignar=true")).await;
    assert_eq!(ids(&g["datos"]), vec![libre.clone()]);
    // Las tareas de hoy, el resumen y el rendimiento no cambian: siguen siendo de lo propio.
    let (_, r) = leer(&app, &e.ana, &format!("{b}/resumen")).await;
    assert_eq!(r["sin_atender"], json!(1));
    // Quien solo puede ver (sin manejar) no ve lo libre.
    let (_, roles) = leer(&app, &e.admin, &format!("/v1/empresas/{}/roles", e.empresa)).await;
    let atencion = roles
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["nombre"] == "Atención al cliente")
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let ruta_permisos = format!("/v1/empresas/{}/roles/{atencion}/permisos", e.empresa);
    let (_, p) = leer(&app, &e.admin, &ruta_permisos).await;
    let sin_manejar: Vec<_> = p["permisos"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|c| **c != json!("seguimiento:manejar"))
        .cloned()
        .collect();
    let (s, _) = mandar(
        &app,
        &e.admin,
        Method::PUT,
        &ruta_permisos,
        json!({"version": p["version"], "permisos": sin_manejar}),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let (_, solo_ve) = leer(&app, &e.ana, &format!("{b}/leads")).await;
    assert_eq!(
        ids(&solo_ve["datos"]),
        vec![de_ana.clone()],
        "sin manejar, solo lo suyo"
    );
    assert_eq!(
        leer(&app, &e.ana, &format!("{b}/oportunidades/{libre}")).await.0,
        StatusCode::NOT_FOUND
    );
}

// ---------------------------------------------------------------------------------------------------------------------
// Issue #51: la marca de una oportunidad y quién actúa.

/// Un `POST …/oportunidades` con la marca dada, como el token dado.
async fn abrir_con_marca(app: &Router, token: &str, empresa: &str, marca: Uuid) -> (StatusCode, Value) {
    let cuerpo = json!({"telefono": telefono(5), "marca_id": marca});
    mandar(
        app,
        token,
        Method::POST,
        &format!("{}/oportunidades", base(empresa)),
        cuerpo,
    )
    .await
}

/// Una marca de la empresa que no es de la otra, o que no existe, es 422 `marca_id` con la misma respuesta (no dice cuál es cuál) y
/// no deja ni contacto ni oportunidad. Una marca archivada se acepta, como antes. Quien solo ve algunas marcas recibe 404 con
/// cualquiera que no tenga asignada, sea de otra empresa o inexistente: igual.
#[tokio::test]
async fn crear_con_una_marca_que_no_es_de_la_empresa_es_422_marca_id_y_no_dice_si_existe_en_otra() {
    // Aceptación: 018-A36
    // Aceptación: 018-A37
    // Seguridad: «crear oportunidad» no deja usar ni descubrir la marca de otra empresa
    let Some((app, pool)) = app().await else { return };
    let (e, otra) = (equipo(&app).await, equipo(&app).await);
    let inexistente = Uuid::new_v4();
    let (s1, ajena) = abrir_con_marca(&app, &e.gerencia, &e.empresa, otra.marca).await;
    let (s2, nada) = abrir_con_marca(&app, &e.gerencia, &e.empresa, inexistente).await;
    assert_eq!(
        (s1, s2, ajena["error"]["campo"].clone()),
        (
            StatusCode::UNPROCESSABLE_ENTITY,
            StatusCode::UNPROCESSABLE_ENTITY,
            json!("marca_id")
        ),
        "{ajena} {nada}"
    );
    assert_eq!(
        ajena, nada,
        "una marca de otra empresa se responde igual que una que no existe"
    );
    assert_eq!(contar(&pool, &e.empresa, "seguimiento.oportunidades").await, 0);
    assert_eq!(
        contar(&pool, &e.empresa, "contactos.contactos").await,
        0,
        "ni el contacto"
    );
    assert_eq!(auditoria(&pool, &e.empresa).await.len(), 0);

    // Ana ve solo su marca: con cualquier otra, 404, sea de otra empresa o inexistente.
    let (s, v, _) = pedir_como(
        &app,
        Some(&e.admin),
        Method::PUT,
        &format!("/v1/empresas/{}/usuarios/{}/marcas", e.empresa, e.ana_id),
        Some(json!({"marcas": [e.marca]})),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    let (s1, ajena) = abrir_con_marca(&app, &e.ana, &e.empresa, otra.marca).await;
    let (s2, nada) = abrir_con_marca(&app, &e.ana, &e.empresa, inexistente).await;
    assert_eq!(
        (s1, s2),
        (StatusCode::NOT_FOUND, StatusCode::NOT_FOUND),
        "{ajena} {nada}"
    );
    assert_eq!(ajena, nada);
    assert_eq!(
        abrir_con_marca(&app, &e.ana, &e.empresa, e.marca).await.0,
        StatusCode::CREATED
    );

    // Una marca archivada sigue admitiendo oportunidades (la comprobación solo mira que sea de la empresa).
    let archivada = crear_marca(&app, &e.admin, &e.empresa).await;
    let (s, v, _) = pedir_como(
        &app,
        Some(&e.admin),
        Method::POST,
        &format!("/v1/empresas/{}/marcas/{archivada}/archivar", e.empresa),
        None,
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    let (s, v) = abrir_con_marca(&app, &e.gerencia, &e.empresa, archivada).await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
}

/// Un admin de plataforma con persona pero sin membresía en la empresa mueve de etapa y anota: su id queda en `cambiado_por` y en
/// `autor_id` (las claves van a `usuarios.usuarios`, no a la membresía).
#[tokio::test]
async fn un_admin_de_plataforma_que_no_es_miembro_mueve_de_etapa_y_anota() {
    // Aceptación: 018-A34
    use kernel::{Actor, OportunidadId, UsuarioId, Version};
    use seguimiento_application::{ComandosSeguimiento, MoverDeEtapa, RegistrarInteraccion};
    let Some((app, pool)) = app().await else { return };
    let (e, id, _, _) = con_una_oportunidad(&app).await;
    let (comandos, _) = servicios(&pool);
    let empresa = EmpresaId::desde(uuid(&e.empresa));
    let persona: Uuid = sqlx::query_scalar(
        "INSERT INTO usuarios.usuarios (email, nombre) VALUES ($1, 'Admin sin membresía') RETURNING id",
    )
    .bind(correo("admin-sin-membresia"))
    .fetch_one(&pool)
    .await
    .unwrap();
    let admin = Actor {
        usuario: Some(UsuarioId::desde(persona)),
        admin_plataforma: true,
        membresias: vec![],
    };
    let oportunidad = OportunidadId::desde(uuid(&id));
    comandos
        .mover_de_etapa(
            &admin,
            empresa,
            oportunidad,
            MoverDeEtapa {
                version: Version(1),
                etapa: "inscrito".into(),
                motivo_perdida: None,
            },
        )
        .await
        .unwrap();
    comandos
        .registrar_interaccion(
            &admin,
            empresa,
            RegistrarInteraccion {
                oportunidad_id: oportunidad,
                tipo: "nota".into(),
                texto: "la anota el admin".into(),
            },
        )
        .await
        .unwrap();
    let mut tx = transaccion_de(&pool, empresa).await.unwrap();
    let (cambio, nota): (Option<Uuid>, Option<Uuid>) = sqlx::query_as(
        "SELECT (SELECT cambiado_por FROM seguimiento.oportunidad_etapas WHERE etapa = 'inscrito'),
                (SELECT autor_id FROM seguimiento.interacciones WHERE texto = 'la anota el admin')",
    )
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    assert_eq!((cambio, nota), (Some(persona), Some(persona)));
}
