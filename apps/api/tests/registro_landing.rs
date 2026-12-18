//! El registro desde una landing (spec 027) contra PostgreSQL de verdad y con los servicios reales de contactos y seguimiento
//! (`RegistrarDesdeLanding`): el contacto, la prueba del consentimiento, el lead con sus respuestas, la oportunidad con su
//! cadencia, la idempotencia también con pedidos a la vez, el aislamiento entre empresas, los privilegios de `crm_app` y que la
//! auditoría no lleve datos personales. Cada prueba lleva el id de su escenario (`027-A#`); las de seguridad se demostraron
//! rompiendo a propósito lo que protegen (la evidencia está en la entrega de la pieza).
//!
//! Necesitan la base de prueba (`TEST_DATABASE_URL` y `TEST_DATABASE_URL_MIGRACIONES`); sin ella se saltan, salvo con
//! `EXIGIR_BD=1` (lo pone `scripts/verificar.sh`).
#![allow(clippy::unwrap_used)]

mod comun;

use axum::Router;
use axum::http::{Method, StatusCode};
use comun::{app_con, crear_empresa, pedir};
use kernel::{
    CanalConsentimiento, CoberturaConsentimiento, EmpresaId, FinalidadConsentimiento, MarcaId, PreguntaId,
};
use plataforma::bd::transaccion_de;
use seguimiento_api::{
    ConsentimientoLanding, ErrorRegistro, LeadRegistrado, OrigenLanding, RegistrarDesdeLanding,
    RegistroLanding, RespuestaLanding, ResultadoRegistro, ViaLead,
};
use sqlx::PgPool;
use std::sync::Arc;
use uuid::Uuid;

const TEXTO: &str = "Autorizo a RENASER a escribirme por WhatsApp. Puedo pedir la baja respondiendo BAJA.";
const IP: &str = "203.0.113.9";
/// Lo que cubre el registro de prueba por defecto: promociones por WhatsApp.
const WHATSAPP: CoberturaConsentimiento = CoberturaConsentimiento {
    finalidad: FinalidadConsentimiento::Promociones,
    canal: CanalConsentimiento::Whatsapp,
};
const CAMPANA: u128 = 0xca;
const PREGUNTA_CIUDAD: u128 = 0x41;
const PREGUNTA_INTERES: u128 = 0x42;

async fn app() -> Option<(Router, PgPool)> {
    app_con(comun::keycloak().await).await
}

fn uuid(texto: &str) -> Uuid {
    Uuid::parse_str(texto).unwrap()
}

fn empresa_de(id: &str) -> EmpresaId {
    EmpresaId::desde(uuid(id))
}

/// Los servicios reales de seguimiento (con contactos, empresas y usuarios reales) sobre el pool de `crm_app`.
fn servicio(pool: &PgPool) -> Arc<crm_api::ComandosDeSeguimiento> {
    let empresas = Arc::new(empresas_application::ServicioConsultasEmpresas::nuevo(
        empresas_outbound::LecturaEmpresasPg::nuevo(pool.clone()),
    ));
    let (cc, cq) = crm_api::servicios_de_contactos(pool, &empresas);
    let usuarios = Arc::new(usuarios_application::ServicioConsultasUsuarios::nuevo(
        usuarios_outbound::LecturaUsuariosPg::nuevo(pool.clone()),
        usuarios_outbound::EmpresasPorApi(Arc::clone(&empresas)),
    ));
    crm_api::servicios_de_seguimiento(pool, &empresas, &cc, &cq, &usuarios).0
}

/// Crea dos marcas y el cuestionario de [`registro`] con `crm_app` y la empresa fijada por [`transaccion_de`].
async fn nueva_empresa(app: &Router, pool: &PgPool) -> String {
    let e = crear_empresa(app).await["id"].as_str().unwrap().to_owned();
    let mut tx = transaccion_de(pool, empresa_de(&e)).await.unwrap();
    for n in [1u128, 2] {
        sqlx::query(
            "INSERT INTO empresas.marcas (id, empresa_id, nombre, nombre_corto, color) VALUES ($1, $2, $3, $4, '#112233')",
        )
        .bind(marca(&e, n).valor())
        .bind(uuid(&e))
        .bind(format!("Marca {n}"))
        .bind(format!("M{n}"))
        .execute(&mut *tx)
        .await
        .unwrap();
    }
    crear_cuestionario(&mut tx, &e).await;
    tx.commit().await.unwrap();
    e
}

/// Deriva los ids de [`nueva_empresa`] para que cada prueba use sus propias filas, también al registrar en paralelo.
fn id_de_prueba(empresa: &str, n: u128) -> Uuid {
    Uuid::from_u128(uuid(empresa).as_u128() ^ n)
}

/// La marca número `n` de la empresa `e` (la crea [`nueva_empresa`]).
fn marca(empresa: &str, n: u128) -> MarcaId {
    MarcaId::desde(id_de_prueba(empresa, n))
}

/// Invierte los últimos 32 bits para que el código buscado en la auditoría no sea parte del id de empresa.
fn codigo_campana(empresa: &str) -> String {
    format!("{:08x}", !uuid(empresa).as_u128() & 0xffff_ffff)
}

/// Crea el producto, la campaña y las preguntas que [`registro`] y [`incompleto`] referencian por empresa.
async fn crear_cuestionario(tx: &mut sqlx::PgConnection, e: &str) {
    sqlx::query(
        "WITH autor AS (
             INSERT INTO usuarios.usuarios (email, nombre) VALUES ($1, 'Autor de prueba') RETURNING id),
         producto AS (
             INSERT INTO ventas.productos (empresa_id, marca_id, nombre, tipo, precio, moneda, estado)
             VALUES ($2, $3, 'Taller', 'curso', 1, 'PEN', 'a_la_venta') RETURNING id),
         campana AS (
             INSERT INTO campanas.campanas (id, empresa_id, producto_id, nombre, codigo, estado, creado_por)
             SELECT $4, $2, producto.id, 'Taller', $5, 'publicada', autor.id FROM producto, autor RETURNING id)
         INSERT INTO campanas.landings (empresa_id, campana_id, titular, descripcion, registro)
         SELECT $2, id, 'Taller', 'Registro al taller', 'cuestionario' FROM campana",
    )
    .bind(comun::correo("autor"))
    .bind(uuid(e))
    .bind(marca(e, 1).valor())
    .bind(id_de_prueba(e, CAMPANA))
    .bind(codigo_campana(e))
    .execute(&mut *tx)
    .await
    .unwrap();
    sqlx::query(
        r#"INSERT INTO campanas.formulario_preguntas
               (id, empresa_id, campana_id, orden, pregunta, tipo, obligatoria, paso, opciones)
           VALUES ($1, $2, $3, 1, 'Ciudad', 'texto_corto', true, 1, NULL),
                  ($4, $2, $3, 2, 'Interés', 'opcion_multiple', true, 2,
                   '[{"texto":"Ventas","descalifica":false,"puntos":4},
                     {"texto":"Marketing","descalifica":false,"puntos":4}]')"#,
    )
    .bind(id_de_prueba(e, PREGUNTA_CIUDAD))
    .bind(uuid(e))
    .bind(id_de_prueba(e, CAMPANA))
    .bind(id_de_prueba(e, PREGUNTA_INTERES))
    .execute(tx)
    .await
    .unwrap();
}

/// Un registro completo y válido: con campaña, origen de publicidad y dos respuestas (una de opción múltiple).
fn registro(empresa: &str, id: &str, telefono: &str) -> RegistroLanding {
    RegistroLanding {
        id_externo: id.into(),
        via: ViaLead::Landing,
        marca_id: marca(empresa, 1),
        campana_id: Some(kernel::CampanaId::desde(id_de_prueba(empresa, CAMPANA))),
        producto_id: None,
        codigo_campana: Some(codigo_campana(empresa)),
        nombre: "Ana Pérez".into(),
        telefono: telefono.into(),
        correo: Some("ana.perez@correo.com".into()),
        consentimiento: ConsentimientoLanding {
            version: "2026-11-v1".into(),
            texto: TEXTO.into(),
            ip: Some(IP.parse().unwrap()),
            otorgado: true,
            cubre: vec![WHATSAPP],
        },
        origen: OrigenLanding {
            utm_source: Some("meta".into()),
            utm_term: Some("crecimiento personal".into()),
            fbclid: Some("IwAR-abc".into()),
            ..OrigenLanding::default()
        },
        respuestas: vec![
            RespuestaLanding {
                pregunta_id: PreguntaId::desde(id_de_prueba(empresa, PREGUNTA_CIUDAD)),
                valores: vec!["Lima".into()],
            },
            RespuestaLanding {
                pregunta_id: PreguntaId::desde(id_de_prueba(empresa, PREGUNTA_INTERES)),
                valores: vec!["Ventas".into(), "Marketing".into()],
            },
        ],
        calificado: Some(true),
        puntaje: Some(8),
        completo: true,
    }
}

/// Un teléfono peruano distinto por número, en E.164.
fn tel(n: u32) -> String {
    format!("+519{:08}", 10_000_000 + n)
}

/// Una consulta de un solo número como la app: `crm_app` con la empresa fijada.
async fn contar(pool: &PgPool, empresa: &str, tabla: &'static str) -> i64 {
    let mut tx = transaccion_de(pool, empresa_de(empresa)).await.unwrap();
    let n: i64 = sqlx::query_scalar(sqlx::AssertSqlSafe(format!("SELECT count(*) FROM {tabla}")))
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    tx.rollback().await.unwrap();
    n
}

/// El código de error de PostgreSQL de una sentencia que falló.
fn codigo<T>(r: Result<T, sqlx::Error>) -> Option<String> {
    match r {
        Err(sqlx::Error::Database(d)) => d.code().map(|c| c.into_owned()),
        _ => None,
    }
}

/// Una fila de auditoría entera: acción, entidad, actor, persona y la fila como texto.
type FilaAuditoria = (String, String, String, Option<Uuid>, String);
/// Una fila del historial de consentimientos: finalidad, canal, otorgado, fuente, versión, texto e IP.
type FilaConsentimiento = (
    String,
    String,
    bool,
    String,
    Option<String>,
    Option<String>,
    Option<String>,
);
/// Un lead: vía, clave externa, campaña, marca, calificado, puntaje y datos originales.
type FilaLead = (
    String,
    String,
    Option<Uuid>,
    Option<Uuid>,
    Option<bool>,
    Option<i32>,
    String,
);

/// Todas las filas de auditoría de la empresa en un módulo, como texto: cada fila entera, para buscar datos personales.
async fn auditoria(pool: &PgPool, empresa: &str, esquema: &'static str) -> Vec<FilaAuditoria> {
    let mut tx = transaccion_de(pool, empresa_de(empresa)).await.unwrap();
    let sql = match esquema {
        "seguimiento" => {
            "SELECT accion, entidad, actor_tipo, usuario_id, a::text FROM seguimiento.auditoria a ORDER BY creado_en, id"
        }
        _ => {
            "SELECT accion, entidad, actor_tipo, usuario_id, a::text FROM contactos.auditoria a ORDER BY creado_en, id"
        }
    };
    let filas = sqlx::query_as(sql).fetch_all(&mut *tx).await.unwrap();
    tx.rollback().await.unwrap();
    filas
}

#[tokio::test]
async fn un_registro_completo_deja_contacto_prueba_de_consentimiento_lead_y_oportunidad() {
    // Aceptación: 027-A1
    let Some((app, pool)) = app().await else { return };
    let e = nueva_empresa(&app, &pool).await;
    let s = servicio(&pool);
    let r = s
        .registrar(empresa_de(&e), registro(&e, "reg-1", &tel(1)))
        .await
        .unwrap();
    assert_eq!(r.resultado, ResultadoRegistro::Creado { completo: true });
    let mut tx = transaccion_de(&pool, empresa_de(&e)).await.unwrap();
    // El contacto: su nombre, su teléfono y su correo.
    let (nombre, version): (Option<String>, i32) =
        sqlx::query_as("SELECT nombre, version FROM contactos.contactos WHERE id = $1")
            .bind(r.contacto.valor())
            .fetch_one(&mut *tx)
            .await
            .unwrap();
    assert_eq!((nombre.as_deref(), version), (Some("Ana Pérez"), 2));
    let identidades: Vec<(String, String, bool)> = sqlx::query_as(
        "SELECT tipo, valor, es_principal FROM contactos.contacto_identidades WHERE contacto_id = $1 ORDER BY tipo",
    )
    .bind(r.contacto.valor())
    .fetch_all(&mut *tx)
    .await
    .unwrap();
    assert_eq!(
        identidades,
        vec![
            ("email".into(), "ana.perez@correo.com".into(), true),
            ("telefono".into(), tel(1), true)
        ]
    );
    // La prueba del consentimiento: finalidad, canal, versión, texto e IP.
    let k: FilaConsentimiento = sqlx::query_as(
        "SELECT finalidad, canal, otorgado, fuente, version_texto, texto, host(ip)
         FROM contactos.consentimientos WHERE contacto_id = $1",
    )
    .bind(r.contacto.valor())
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    assert_eq!(
        k,
        (
            "promociones".into(),
            "whatsapp".into(),
            true,
            "landing".into(),
            Some("2026-11-v1".into()),
            Some(TEXTO.into()),
            Some(IP.into())
        )
    );
    // El lead: vía, clave externa, campaña, marca, lo que calculó el servidor y de qué publicidad llegó (sin datos personales).
    let l: FilaLead = sqlx::query_as(
        "SELECT origen, id_externo, campana_id, marca_id, calificado, puntaje, datos_originales::text
         FROM seguimiento.leads WHERE id = $1",
    )
    .bind(r.lead.valor())
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    assert_eq!(
        (l.0.as_str(), l.1.as_str(), l.2, l.3, l.4, l.5),
        (
            "landing",
            "reg-1",
            Some(id_de_prueba(&e, CAMPANA)),
            Some(marca(&e, 1).valor()),
            Some(true),
            Some(8)
        )
    );
    let datos: serde_json::Value = serde_json::from_str(&l.6).unwrap();
    assert_eq!(datos["origen"]["utm_source"], "meta");
    assert_eq!(datos["origen"]["utm_term"], "crecimiento personal");
    assert_eq!(datos["codigo_campana"], codigo_campana(&e));
    assert!(
        !l.6.contains("Ana") && !l.6.contains("correo.com"),
        "sin datos personales: {}",
        l.6
    );
    // Las respuestas: una por pregunta; la opción múltiple, una por línea.
    let resp: Vec<(Uuid, String)> = sqlx::query_as(
        "SELECT pregunta_id, respuesta FROM seguimiento.lead_respuestas WHERE lead_id = $1 ORDER BY pregunta_id",
    )
    .bind(r.lead.valor())
    .fetch_all(&mut *tx)
    .await
    .unwrap();
    let mut esperadas: Vec<(Uuid, String)> = vec![
        (id_de_prueba(&e, PREGUNTA_CIUDAD), "Lima".into()),
        (id_de_prueba(&e, PREGUNTA_INTERES), "Ventas\nMarketing".into()),
    ];
    esperadas.sort_unstable();
    assert_eq!(resp, esperadas);
    // La oportunidad: en `nuevo`, sin asesor, ligada al lead, con su historial y sus cuatro tareas sin responsable.
    let o: (String, Option<Uuid>, Option<Uuid>, i32) = sqlx::query_as(
        "SELECT etapa, asesor_id, lead_id, version FROM seguimiento.oportunidades WHERE id = $1",
    )
    .bind(r.oportunidad.valor())
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    assert_eq!(o, ("nuevo".into(), None, Some(r.lead.valor()), 1));
    let tareas: Vec<(Option<i16>, String, Option<Uuid>)> = sqlx::query_as(
        "SELECT paso_cadencia, canal, responsable_id FROM seguimiento.tareas WHERE oportunidad_id = $1 ORDER BY paso_cadencia",
    )
    .bind(r.oportunidad.valor())
    .fetch_all(&mut *tx)
    .await
    .unwrap();
    assert_eq!(
        tareas,
        vec![
            (Some(0), "whatsapp".into(), None),
            (Some(1), "llamada".into(), None),
            (Some(3), "whatsapp".into(), None),
            (Some(7), "whatsapp".into(), None)
        ]
    );
    let etapas: i64 =
        sqlx::query_scalar("SELECT count(*) FROM seguimiento.oportunidad_etapas WHERE oportunidad_id = $1")
            .bind(r.oportunidad.valor())
            .fetch_one(&mut *tx)
            .await
            .unwrap();
    assert_eq!(etapas, 1);
    tx.rollback().await.unwrap();
}

#[tokio::test]
async fn sin_consentimiento_no_se_crea_ni_el_contacto() {
    // Aceptación: 027-A2
    // Seguridad: sin la casilla no se guarda a nadie, tampoco en contactos.
    let Some((app, pool)) = app().await else { return };
    let e = nueva_empresa(&app, &pool).await;
    let mut r = registro(&e, "reg-1", &tel(2));
    r.consentimiento.otorgado = false;
    let err = servicio(&pool).registrar(empresa_de(&e), r).await.unwrap_err();
    assert_eq!(err, ErrorRegistro::SinConsentimiento);
    for tabla in [
        "contactos.contactos",
        "contactos.consentimientos",
        "seguimiento.leads",
        "seguimiento.oportunidades",
    ] {
        assert_eq!(contar(&pool, &e, tabla).await, 0, "{tabla}");
    }
}

#[tokio::test]
async fn quien_se_dio_de_baja_y_vuelve_a_aceptar_queda_aceptado_con_una_fila_nueva() {
    // Aceptación: 024-A27
    // Aceptación: 027-A3
    // Seguridad: la baja es historia y no se toca: volver a aceptar agrega una fila, nunca corrige la baja.
    let Some((app, pool)) = app().await else { return };
    let e = nueva_empresa(&app, &pool).await;
    let s = servicio(&pool);
    let primero = s
        .registrar(empresa_de(&e), registro(&e, "reg-1", &tel(3)))
        .await
        .unwrap();
    let baja = |finalidad: &'static str| {
        let (pool, e) = (pool.clone(), e.clone());
        async move {
            let mut tx = transaccion_de(&pool, empresa_de(&e)).await.unwrap();
            sqlx::query(
                "INSERT INTO contactos.consentimientos (empresa_id, contacto_id, finalidad, canal, otorgado, fuente)
                 VALUES ($1, $2, $3, 'whatsapp', false, 'manual')",
            )
            .bind(uuid(&e))
            .bind(primero.contacto.valor())
            .bind(finalidad)
            .execute(&mut *tx)
            .await
            .unwrap();
            tx.commit().await.unwrap();
        }
    };
    baja("recordatorios").await;
    baja("promociones").await;
    let segundo = s
        .registrar(empresa_de(&e), registro(&e, "reg-2", &tel(3)))
        .await
        .unwrap();
    assert_eq!(segundo.resultado, ResultadoRegistro::Creado { completo: true });
    assert_eq!(segundo.contacto, primero.contacto);
    let mut tx = transaccion_de(&pool, empresa_de(&e)).await.unwrap();
    let historial: Vec<(String, bool, String)> = sqlx::query_as(
        "SELECT finalidad, otorgado, fuente FROM contactos.consentimientos
         WHERE finalidad = 'promociones' AND canal = 'whatsapp' ORDER BY registrado_en, id",
    )
    .fetch_all(&mut *tx)
    .await
    .unwrap();
    tx.rollback().await.unwrap();
    assert_eq!(
        historial,
        vec![
            ("promociones".to_owned(), true, "landing".to_owned()),
            ("promociones".to_owned(), false, "manual".to_owned()),
            ("promociones".to_owned(), true, "landing".to_owned()),
        ],
        "la aceptación, la baja (intacta) y la aceptación nueva"
    );
    assert_eq!(contar(&pool, &e, "seguimiento.leads").await, 2);
}

#[tokio::test]
async fn repetir_el_id_externo_no_duplica_nada_tampoco_con_ocho_pedidos_a_la_vez() {
    // Aceptación: 027-A4
    // Seguridad: la idempotencia la sostiene la base (restricción única), no solo el código: ocho pedidos a la vez dejan uno.
    let Some((app, pool)) = app().await else { return };
    let e = nueva_empresa(&app, &pool).await;
    let s = servicio(&pool);
    let uno = s
        .registrar(empresa_de(&e), registro(&e, "reg-1", &tel(4)))
        .await
        .unwrap();
    let dos = s
        .registrar(empresa_de(&e), registro(&e, "reg-1", &tel(4)))
        .await
        .unwrap();
    assert_eq!(uno.resultado, ResultadoRegistro::Creado { completo: true });
    assert_eq!(dos.resultado, ResultadoRegistro::SinCambios);
    assert_eq!(
        (uno.contacto, uno.lead, uno.oportunidad),
        (dos.contacto, dos.lead, dos.oportunidad)
    );
    // Ahora a la vez, con otra clave.
    let tareas: Vec<_> = (0..8)
        .map(|_| {
            let (s, e) = (Arc::clone(&s), e.clone());
            tokio::spawn(async move { s.registrar(empresa_de(&e), registro(&e, "reg-2", &tel(5))).await })
        })
        .collect();
    let mut resultados: Vec<LeadRegistrado> = Vec::new();
    for t in tareas {
        resultados.push(t.await.unwrap().unwrap());
    }
    assert_eq!(
        resultados.iter().filter(|r| r.resultado.quedo_completo()).count(),
        1,
        "solo uno lo creó"
    );
    assert!(resultados.windows(2).all(
        |w| (w[0].lead, w[0].oportunidad, w[0].contacto) == (w[1].lead, w[1].oportunidad, w[1].contacto)
    ));
    // Una fila de cada cosa por persona: dos personas en total.
    for (tabla, esperado) in [
        ("contactos.contactos", 2),
        ("contactos.consentimientos", 2),
        ("seguimiento.leads", 2),
        ("seguimiento.lead_respuestas", 4),
        ("seguimiento.oportunidades", 2),
        ("seguimiento.tareas", 8),
        ("seguimiento.oportunidad_etapas", 2),
    ] {
        assert_eq!(contar(&pool, &e, tabla).await, esperado, "{tabla}");
    }
}

/// El historial de la oportunidad de `r`: tipo, texto y autor de cada interacción.
async fn notas(pool: &PgPool, e: &str, r: &LeadRegistrado) -> Vec<(String, String, Option<Uuid>)> {
    let mut tx = transaccion_de(pool, empresa_de(e)).await.unwrap();
    sqlx::query_as("SELECT tipo, texto, autor_id FROM seguimiento.interacciones WHERE oportunidad_id = $1")
        .bind(r.oportunidad.valor())
        .fetch_all(&mut *tx)
        .await
        .unwrap()
}

#[tokio::test]
async fn otro_registro_reusa_la_oportunidad_abierta_y_ocho_a_la_vez_dejan_una() {
    // Aceptación: 024-A85
    // Aceptación: 027-A5
    let Some((app, pool)) = app().await else { return };
    let e = nueva_empresa(&app, &pool).await;
    let s = servicio(&pool);
    let uno = s
        .registrar(empresa_de(&e), registro(&e, "reg-1", &tel(6)))
        .await
        .unwrap();
    let dos = s
        .registrar(empresa_de(&e), registro(&e, "reg-2", &tel(6)))
        .await
        .unwrap();
    assert_eq!(dos.resultado, ResultadoRegistro::Creado { completo: true });
    assert_eq!(dos.oportunidad, uno.oportunidad, "se reusa la abierta");
    let nota = (
        "nota".to_owned(),
        "Se volvió a registrar desde una landing.".to_owned(),
        None,
    );
    assert_eq!(
        notas(&pool, &e, &uno).await,
        vec![nota.clone()],
        "una nota del sistema por registro nuevo"
    );
    assert_ne!(dos.lead, uno.lead);
    assert_eq!(
        contar(&pool, &e, "seguimiento.tareas").await,
        4,
        "la cadencia no se duplica"
    );
    // Repetir el segundo (el que reusó) devuelve la misma oportunidad.
    let repetido = s
        .registrar(empresa_de(&e), registro(&e, "reg-2", &tel(6)))
        .await
        .unwrap();
    assert_eq!(
        (repetido.lead, repetido.oportunidad, repetido.resultado),
        (dos.lead, uno.oportunidad, ResultadoRegistro::SinCambios)
    );
    assert_eq!(notas(&pool, &e, &uno).await.len(), 1, "repetir no deja otra nota");
    let atendido: bool = {
        let mut tx = transaccion_de(&pool, empresa_de(&e)).await.unwrap();
        sqlx::query_scalar("SELECT atendido_en IS NOT NULL FROM seguimiento.oportunidades WHERE id = $1")
            .bind(uno.oportunidad.valor())
            .fetch_one(&mut *tx)
            .await
            .unwrap()
    };
    assert!(!atendido, "la nota del sistema no cuenta como atención");
    // Otra marca: otra oportunidad.
    let mut otra = registro(&e, "reg-3", &tel(6));
    otra.marca_id = marca(&e, 2);
    assert_ne!(
        s.registrar(empresa_de(&e), otra).await.unwrap().oportunidad,
        uno.oportunidad
    );
    // Cerrada la primera, un registro nuevo crea otra.
    let mut tx = transaccion_de(&pool, empresa_de(&e)).await.unwrap();
    sqlx::query("UPDATE seguimiento.oportunidades SET etapa = 'perdido', motivo_perdida = 'No contesta' WHERE id = $1")
        .bind(uno.oportunidad.valor())
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let tras = s
        .registrar(empresa_de(&e), registro(&e, "reg-4", &tel(6)))
        .await
        .unwrap();
    assert_ne!(tras.oportunidad, uno.oportunidad);
    // Ocho a la vez de otra persona con claves distintas: ocho leads y una sola oportunidad abierta.
    let tareas: Vec<_> = (0..8)
        .map(|n| {
            let (s, e) = (Arc::clone(&s), e.clone());
            tokio::spawn(async move {
                s.registrar(empresa_de(&e), registro(&e, &format!("vivo-{n}"), &tel(7)))
                    .await
            })
        })
        .collect();
    let mut oportunidades = std::collections::HashSet::new();
    let mut ultimo = uno;
    for t in tareas {
        ultimo = t.await.unwrap().unwrap();
        oportunidades.insert(ultimo.oportunidad);
    }
    assert_eq!(oportunidades.len(), 1);
    assert_eq!(
        notas(&pool, &e, &ultimo).await,
        vec![nota; 7],
        "la primera crea; las otras siete dejan nota"
    );
    let mut tx = transaccion_de(&pool, empresa_de(&e)).await.unwrap();
    let (leads, abiertas): (i64, i64) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM seguimiento.leads WHERE id_externo LIKE 'vivo-%'),
                (SELECT count(*) FROM seguimiento.oportunidades o JOIN contactos.contacto_identidades i
                   ON i.contacto_id = o.contacto_id AND i.valor = $1 WHERE o.etapa NOT IN ('cliente', 'perdido'))",
    )
    .bind(tel(7))
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.rollback().await.unwrap();
    assert_eq!((leads, abiertas), (8, 1));
}

#[tokio::test]
async fn cada_empresa_ve_solo_lo_suyo_y_una_que_no_sirve_no_recibe_nada() {
    // Aceptación: 027-A6
    // Seguridad: aislamiento por empresa también directo en la base y empresas inexistentes o suspendidas.
    let Some((app, pool)) = app().await else { return };
    let (a, b) = (nueva_empresa(&app, &pool).await, nueva_empresa(&app, &pool).await);
    let s = servicio(&pool);
    let en_a = s
        .registrar(empresa_de(&a), registro(&a, "reg-1", &tel(8)))
        .await
        .unwrap();
    let en_b = s
        .registrar(empresa_de(&b), registro(&b, "reg-1", &tel(8)))
        .await
        .unwrap();
    assert_eq!(
        en_b.resultado,
        ResultadoRegistro::Creado { completo: true },
        "el mismo id_externo en otra empresa no choca"
    );
    assert_ne!(
        (en_a.contacto, en_a.lead, en_a.oportunidad),
        (en_b.contacto, en_b.lead, en_b.oportunidad)
    );
    // Directo en la base: con la empresa B fijada no se ve el lead de A ni se puede escribir uno de A.
    let mut tx = transaccion_de(&pool, empresa_de(&b)).await.unwrap();
    let ajeno: i64 = sqlx::query_scalar("SELECT count(*) FROM seguimiento.leads WHERE id = $1")
        .bind(en_a.lead.valor())
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    assert_eq!(ajeno, 0);
    let escribir = sqlx::query(
        "INSERT INTO seguimiento.leads (empresa_id, contacto_id, origen) VALUES ($1, $2, 'landing')",
    )
    .bind(uuid(&a))
    .bind(en_a.contacto.valor())
    .execute(&mut *tx)
    .await;
    assert_eq!(
        codigo(escribir).as_deref(),
        Some("42501"),
        "la seguridad por fila lo rechaza"
    );
    tx.rollback().await.unwrap();
    // Empresa que no existe y empresa suspendida.
    assert_eq!(
        s.registrar(EmpresaId::desde(Uuid::new_v4()), registro(&a, "reg-1", &tel(9)))
            .await
            .unwrap_err(),
        ErrorRegistro::EmpresaNoDisponible
    );
    let (st, _, _) = pedir(&app, Method::POST, &format!("/v1/empresas/{b}/suspender"), None).await;
    assert_eq!(st, StatusCode::OK);
    let antes = contar(&pool, &b, "seguimiento.leads").await;
    assert_eq!(
        s.registrar(empresa_de(&b), registro(&b, "reg-9", &tel(9)))
            .await
            .unwrap_err(),
        ErrorRegistro::EmpresaNoDisponible
    );
    assert_eq!(contar(&pool, &b, "seguimiento.leads").await, antes);
    assert_eq!(
        contar(&pool, &b, "contactos.contactos").await,
        1,
        "el de la persona de antes, ningún contacto nuevo"
    );
}

#[tokio::test]
async fn un_dato_malo_dice_su_campo_y_no_deja_nada() {
    // Aceptación: 027-A7
    // Seguridad: entradas hostiles (inyección, controles, valores gigantes) se rechazan o se guardan como texto, sin llegar sin
    // parametrizar al SQL.
    let Some((app, pool)) = app().await else { return };
    let e = nueva_empresa(&app, &pool).await;
    let s = servicio(&pool);
    let pregunta = PreguntaId::desde(id_de_prueba(&e, PREGUNTA_CIUDAD));
    let casos: Vec<(RegistroLanding, &str)> = vec![
        (registro(&e, "", &tel(10)), "id_externo"),
        (registro(&e, &"i".repeat(201), &tel(10)), "id_externo"),
        (
            RegistroLanding {
                nombre: "A".into(),
                ..registro(&e, "x", &tel(10))
            },
            "nombre",
        ),
        (
            RegistroLanding {
                nombre: "x".repeat(100_000),
                ..registro(&e, "x", &tel(10))
            },
            "nombre",
        ),
        (
            RegistroLanding {
                correo: Some("roto".into()),
                ..registro(&e, "x", &tel(10))
            },
            "correo",
        ),
        (registro(&e, "x", "987654321"), "telefono"),
        (registro(&e, "x", "+0123"), "telefono"),
        (
            RegistroLanding {
                codigo_campana: Some("a\u{0}b".into()),
                ..registro(&e, "x", &tel(10))
            },
            "codigo_campana",
        ),
        (
            RegistroLanding {
                respuestas: vec![
                    RespuestaLanding {
                        pregunta_id: pregunta,
                        valores: vec!["a".into()],
                    },
                    RespuestaLanding {
                        pregunta_id: pregunta,
                        valores: vec!["b".into()],
                    },
                ],
                ..registro(&e, "x", &tel(10))
            },
            "respuestas",
        ),
        (
            RegistroLanding {
                respuestas: vec![RespuestaLanding {
                    pregunta_id: pregunta,
                    valores: vec!["a\nb".into()],
                }],
                ..registro(&e, "x", &tel(10))
            },
            "respuestas",
        ),
        (
            {
                let mut r = registro(&e, "x", &tel(10));
                r.consentimiento.version = String::new();
                r
            },
            "version",
        ),
        (
            {
                let mut r = registro(&e, "x", &tel(10));
                r.consentimiento.texto = "x".repeat(2_001);
                r
            },
            "texto",
        ),
    ];
    for (r, campo) in casos {
        assert_eq!(
            s.registrar(empresa_de(&e), r).await.unwrap_err(),
            ErrorRegistro::DatoInvalido { campo },
            "{campo}"
        );
    }
    for tabla in [
        "contactos.contactos",
        "contactos.consentimientos",
        "seguimiento.leads",
        "seguimiento.oportunidades",
    ] {
        assert_eq!(contar(&pool, &e, tabla).await, 0, "{tabla}");
    }
    // Un texto con comillas, `%` y `_` es solo texto: se guarda tal cual.
    let hostil = RegistroLanding {
        nombre: "Robert'); DROP TABLE seguimiento.leads;-- 100%_".into(),
        ..registro(&e, "hostil", &tel(11))
    };
    s.registrar(empresa_de(&e), hostil).await.unwrap();
    let mut tx = transaccion_de(&pool, empresa_de(&e)).await.unwrap();
    let nombre: Option<String> = sqlx::query_scalar("SELECT nombre FROM contactos.contactos")
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    tx.rollback().await.unwrap();
    assert_eq!(
        nombre.as_deref(),
        Some("Robert'); DROP TABLE seguimiento.leads;-- 100%_")
    );
}

#[tokio::test]
async fn la_auditoria_es_del_sistema_y_no_lleva_datos_personales() {
    // Aceptación: 027-A8
    // Seguridad: nada de nombre, teléfono, correo, IP, texto del consentimiento, respuestas, clave externa ni publicidad en la
    // auditoría de seguimiento ni en la de contactos.
    let Some((app, pool)) = app().await else { return };
    let e = nueva_empresa(&app, &pool).await;
    let s = servicio(&pool);
    s.registrar(empresa_de(&e), registro(&e, "reg-secreto-77", &tel(12)))
        .await
        .unwrap();
    s.registrar(empresa_de(&e), registro(&e, "reg-secreto-78", &tel(12)))
        .await
        .unwrap();
    let t12 = tel(12);
    let codigo = codigo_campana(&e);
    let personales = [
        "Ana",
        "Pérez",
        "ana.perez",
        "correo.com",
        &t12,
        "9100",
        IP,
        "Autorizo",
        "BAJA",
        "Lima",
        "Ventas",
        "Marketing",
        "reg-secreto",
        "IwAR-abc",
        &codigo,
        "2026-11-v1",
    ];
    for esquema in ["seguimiento", "contactos"] {
        let filas = auditoria(&pool, &e, esquema).await;
        assert!(!filas.is_empty(), "{esquema} dejó auditoría");
        for (accion, entidad, actor, usuario, todo) in &filas {
            assert_eq!(
                (actor.as_str(), *usuario),
                ("sistema", None),
                "{esquema} {accion} {entidad}"
            );
            for dato in personales {
                assert!(
                    !todo.contains(dato),
                    "{esquema} {accion}: la fila trae «{dato}»: {todo}"
                );
            }
        }
    }
    let acciones: Vec<_> = auditoria(&pool, &e, "seguimiento")
        .await
        .into_iter()
        .map(|f| (f.0, f.1))
        .collect();
    assert!(acciones.contains(&("registrar_desde_landing".into(), "lead".into())));
    assert!(acciones.contains(&("crear".into(), "oportunidad".into())));
    let de_contactos: Vec<_> = auditoria(&pool, &e, "contactos")
        .await
        .into_iter()
        .map(|f| f.0)
        .collect();
    assert!(de_contactos.contains(&"aceptar_desde_landing".to_owned()));
}

#[tokio::test]
async fn la_landing_no_pisa_el_nombre_ni_el_correo_de_otro_contacto() {
    // Aceptación: 027-A9
    // Seguridad: quien llena una landing no puede cambiar el nombre de otra persona ni descubrir de quién es un correo.
    let Some((app, pool)) = app().await else { return };
    let e = nueva_empresa(&app, &pool).await;
    let s = servicio(&pool);
    let ana = s
        .registrar(empresa_de(&e), registro(&e, "reg-1", &tel(13)))
        .await
        .unwrap();
    // El mismo teléfono con otro nombre y un correo nuevo (así la sentencia que completa datos sí corre): el nombre no se pisa.
    let otro_nombre = RegistroLanding {
        nombre: "Alguien Más".into(),
        correo: Some("alguien.mas@correo.com".into()),
        ..registro(&e, "reg-2", &tel(13))
    };
    s.registrar(empresa_de(&e), otro_nombre).await.unwrap();
    // Otro teléfono con el correo de Ana: se registra sin error y sin ese correo.
    let beto = RegistroLanding {
        nombre: "Beto Ruiz".into(),
        ..registro(&e, "reg-3", &tel(14))
    };
    let beto = s.registrar(empresa_de(&e), beto).await.unwrap();
    assert_ne!(beto.contacto, ana.contacto);
    let mut tx = transaccion_de(&pool, empresa_de(&e)).await.unwrap();
    let nombres: Vec<(Uuid, Option<String>)> = sqlx::query_as("SELECT id, nombre FROM contactos.contactos")
        .fetch_all(&mut *tx)
        .await
        .unwrap();
    let nombre = |id: Uuid| nombres.iter().find(|(i, _)| *i == id).unwrap().1.clone();
    assert_eq!(nombre(ana.contacto.valor()).as_deref(), Some("Ana Pérez"));
    assert_eq!(nombre(beto.contacto.valor()).as_deref(), Some("Beto Ruiz"));
    let correos_de_beto: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM contactos.contacto_identidades WHERE contacto_id = $1 AND tipo = 'email'",
    )
    .bind(beto.contacto.valor())
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.rollback().await.unwrap();
    assert_eq!(correos_de_beto, 0);
}

#[tokio::test]
async fn crm_app_no_puede_corregir_ni_borrar_leads_respuestas_ni_consentimientos() {
    // Aceptación: 027-A10
    // Seguridad: lo que prueba un consentimiento o un registro solo se agrega: sin UPDATE ni DELETE para la app.
    let Some((app, pool)) = app().await else { return };
    let e = nueva_empresa(&app, &pool).await;
    servicio(&pool)
        .registrar(empresa_de(&e), registro(&e, "reg-1", &tel(15)))
        .await
        .unwrap();
    let sentencias = [
        "DELETE FROM seguimiento.leads",
        "UPDATE seguimiento.leads SET id_externo = 'otro'",
        "UPDATE seguimiento.leads SET contacto_id = gen_random_uuid()",
        "UPDATE seguimiento.leads SET marca_id = gen_random_uuid()",
        "UPDATE seguimiento.leads SET datos_originales = '{}'::jsonb",
        "UPDATE seguimiento.leads SET recibido_en = now()",
        "UPDATE seguimiento.leads SET origen = 'whatsapp'",
        "DELETE FROM seguimiento.lead_respuestas",
        "UPDATE seguimiento.lead_respuestas SET pregunta_id = gen_random_uuid()",
        "UPDATE seguimiento.lead_respuestas SET lead_id = gen_random_uuid()",
        "DELETE FROM contactos.consentimientos",
        "UPDATE contactos.consentimientos SET otorgado = false",
        "UPDATE contactos.consentimientos SET texto = 'otro texto'",
    ];
    for sql in sentencias {
        let mut tx = transaccion_de(&pool, empresa_de(&e)).await.unwrap();
        let r = sqlx::query(sql).execute(&mut *tx).await;
        assert_eq!(codigo(r).as_deref(), Some("42501"), "{sql}");
    }
}

/// Abre una transacción de la empresa y bloquea la fila del contacto, como lo hace un cambio en curso (un `UPDATE` de su nombre).
/// Mientras no se confirme, cualquier otra escritura del historial de ese contacto tiene que esperar el candado. Es `FOR NO KEY
/// UPDATE` a propósito: el `INSERT` de un consentimiento solo toma `FOR KEY SHARE` por su clave foránea, que no choca con este;
/// así la espera solo se explica si el código toma su propio `FOR UPDATE` (con `FOR UPDATE` aquí, la clave foránea esperaría sola
/// y la prueba pasaría aunque faltara el candado).
async fn tener_el_candado(
    pool: &PgPool,
    empresa: &str,
    contacto: Uuid,
) -> sqlx::Transaction<'static, sqlx::Postgres> {
    let mut tx = transaccion_de(pool, empresa_de(empresa)).await.unwrap();
    sqlx::query("SELECT 1 FROM contactos.contactos WHERE empresa_id = $1 AND id = $2 FOR NO KEY UPDATE")
        .bind(uuid(empresa))
        .bind(contacto)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    tx
}

/// ¿Sigue sin terminar la tarea después de darle medio segundo? Es como se ve que está esperando un candado.
async fn sigue_esperando<T>(tarea: &mut tokio::task::JoinHandle<T>) -> bool {
    tokio::time::timeout(std::time::Duration::from_millis(500), tarea)
        .await
        .is_err()
}

#[tokio::test]
async fn si_la_oportunidad_se_cierra_mientras_llega_el_registro_se_crea_otra() {
    // Aceptación: 027-A5
    // Quien cierra ya tiene el candado de la oportunidad y todavía no la cambió (`FOR NO KEY UPDATE`, como un `UPDATE` en curso). El
    // registro la encuentra abierta y tiene que esperar: sin su `FOR SHARE`, el lead y la nota quedarían en una ya cerrada.
    let Some((app, pool)) = app().await else { return };
    let e = nueva_empresa(&app, &pool).await;
    let s = servicio(&pool);
    let uno = s
        .registrar(empresa_de(&e), registro(&e, "reg-1", &tel(86)))
        .await
        .unwrap();
    let mut cierre = transaccion_de(&pool, empresa_de(&e)).await.unwrap();
    sqlx::query("SELECT 1 FROM seguimiento.oportunidades WHERE id = $1 FOR NO KEY UPDATE")
        .bind(uno.oportunidad.valor())
        .fetch_one(&mut *cierre)
        .await
        .unwrap();
    let mut tarea = tokio::spawn({
        let (s, e) = (Arc::clone(&s), e.clone());
        async move { s.registrar(empresa_de(&e), registro(&e, "reg-2", &tel(86))).await }
    });
    assert!(
        sigue_esperando(&mut tarea).await,
        "el registro espera a quien cierra"
    );
    sqlx::query("UPDATE seguimiento.oportunidades SET etapa = 'perdido', motivo_perdida = 'No contesta' WHERE id = $1")
        .bind(uno.oportunidad.valor())
        .execute(&mut *cierre)
        .await
        .unwrap();
    cierre.commit().await.unwrap();
    let dos = tarea.await.unwrap().unwrap();
    assert_ne!(dos.oportunidad, uno.oportunidad, "cerrada la anterior, crea otra");
    assert!(
        notas(&pool, &e, &uno).await.is_empty(),
        "la cerrada no recibe la nota"
    );
    assert_eq!(contar(&pool, &e, "seguimiento.leads").await, 2);
}

#[tokio::test]
async fn una_marca_archivada_todavia_recibe_registros() {
    // Aceptación: 024-A84
    // Aceptación: 027-A16
    // Decisión del dueño (2026-12-17): si una landing vieja sigue publicada, la persona no se pierde.
    let Some((app, pool)) = app().await else { return };
    let e = nueva_empresa(&app, &pool).await;
    let mut tx = transaccion_de(&pool, empresa_de(&e)).await.unwrap();
    let archivadas = sqlx::query("UPDATE empresas.marcas SET estado = 'archivada' WHERE id = $1")
        .bind(marca(&e, 1).valor())
        .execute(&mut *tx)
        .await
        .unwrap()
        .rows_affected();
    tx.commit().await.unwrap();
    assert_eq!(archivadas, 1);
    let r = servicio(&pool)
        .registrar(empresa_de(&e), registro(&e, "reg-1", &tel(87)))
        .await
        .unwrap();
    assert_eq!(r.resultado, ResultadoRegistro::Creado { completo: true });
}

#[tokio::test]
async fn una_baja_manual_espera_el_candado_del_contacto_y_queda_despues_de_la_aceptacion() {
    // Aceptación: 027-A13
    // Seguridad: la baja manual toma el mismo candado que la aceptación de la landing; sin él, la baja se colaría en medio de una
    // aceptación en curso y el historial quedaría en un orden que nadie decidió.
    let Some((app, pool)) = app().await else { return };
    let e = nueva_empresa(&app, &pool).await;
    let primero = servicio(&pool)
        .registrar(empresa_de(&e), registro(&e, "reg-1", &tel(40)))
        .await
        .unwrap();
    let contacto = primero.contacto.valor();
    let candado = tener_el_candado(&pool, &e, contacto).await;
    let ruta = format!("/v1/empresas/{e}/contactos/{contacto}/consentimiento");
    let mut baja = tokio::spawn({
        let app = app.clone();
        async move {
            pedir(
                &app,
                Method::POST,
                &ruta,
                Some(serde_json::json!({
                    "finalidad": "promociones", "canal": "whatsapp", "otorgado": false, "fuente": "manual"
                })),
            )
            .await
        }
    });
    assert!(
        sigue_esperando(&mut baja).await,
        "la baja manual no esperó el candado del contacto"
    );
    assert_eq!(
        contar(&pool, &e, "contactos.consentimientos").await,
        1,
        "sin candado, ya se habría colado"
    );
    candado.commit().await.unwrap();
    let (estado, _, _) = baja.await.unwrap();
    assert_eq!(estado, StatusCode::CREATED);
    assert_eq!(contar(&pool, &e, "contactos.consentimientos").await, 2);
}

#[tokio::test]
async fn una_aceptacion_de_landing_espera_el_candado_del_contacto() {
    // Aceptación: 027-A13
    // Seguridad: la aceptación de la landing y la baja manual se ordenan por el mismo candado.
    let Some((app, pool)) = app().await else { return };
    let e = nueva_empresa(&app, &pool).await;
    let s = servicio(&pool);
    let primero = s
        .registrar(empresa_de(&e), registro(&e, "reg-1", &tel(41)))
        .await
        .unwrap();
    let candado = tener_el_candado(&pool, &e, primero.contacto.valor()).await;
    let mut otra = tokio::spawn({
        let (s, e) = (Arc::clone(&s), e.clone());
        async move { s.registrar(empresa_de(&e), registro(&e, "reg-2", &tel(41))).await }
    });
    assert!(
        sigue_esperando(&mut otra).await,
        "la aceptación no esperó el candado del contacto"
    );
    assert_eq!(contar(&pool, &e, "seguimiento.leads").await, 1);
    candado.commit().await.unwrap();
    assert_eq!(
        otra.await.unwrap().unwrap().resultado,
        ResultadoRegistro::Creado { completo: true }
    );
    assert_eq!(contar(&pool, &e, "seguimiento.leads").await, 2);
}

#[tokio::test]
async fn la_aceptacion_cubre_lo_que_dice_el_texto_con_una_fila_por_cobertura() {
    // Aceptación: 027-A14
    // Seguridad: lo que el texto no dice no queda aceptado, y sin cobertura no se guarda ni el contacto.
    let Some((app, pool)) = app().await else { return };
    let e = nueva_empresa(&app, &pool).await;
    let s = servicio(&pool);
    let correo = CoberturaConsentimiento {
        finalidad: FinalidadConsentimiento::Promociones,
        canal: CanalConsentimiento::Email,
    };
    let recordatorios = CoberturaConsentimiento {
        finalidad: FinalidadConsentimiento::Recordatorios,
        canal: CanalConsentimiento::Whatsapp,
    };
    let con = |id: &str, version: &str| {
        let mut r = registro(&e, id, &tel(50));
        r.consentimiento.cubre = vec![WHATSAPP, correo, recordatorios, WHATSAPP];
        r.consentimiento.version = version.into();
        r
    };
    s.registrar(empresa_de(&e), con("reg-1", "2026-11-v1"))
        .await
        .unwrap();
    let filas = |pool: PgPool, e: String| async move {
        let mut tx = transaccion_de(&pool, empresa_de(&e)).await.unwrap();
        let f: Vec<FilaConsentimiento> =
            sqlx::query_as(
                "SELECT finalidad, canal, otorgado, fuente, version_texto, texto, host(ip) FROM contactos.consentimientos
                 ORDER BY finalidad, canal, registrado_en, id",
            )
            .fetch_all(&mut *tx)
            .await
            .unwrap();
        tx.rollback().await.unwrap();
        f
    };
    let primeras = filas(pool.clone(), e.clone()).await;
    let pruebas: Vec<(&str, &str)> = primeras.iter().map(|f| (f.0.as_str(), f.1.as_str())).collect();
    assert_eq!(
        pruebas,
        vec![
            ("promociones", "email"),
            ("promociones", "whatsapp"),
            ("recordatorios", "whatsapp")
        ],
        "una fila por cobertura y la repetida una sola vez"
    );
    for f in &primeras {
        assert_eq!(
            (f.2, f.3.as_str(), f.4.as_deref(), f.5.as_deref(), f.6.as_deref()),
            (true, "landing", Some("2026-11-v1"), Some(TEXTO), Some(IP)),
            "todas con la misma versión, texto e IP"
        );
    }
    // La misma prueba otra vez no repite filas; otra versión del texto sí las agrega, las tres.
    s.registrar(empresa_de(&e), con("reg-2", "2026-11-v1"))
        .await
        .unwrap();
    assert_eq!(filas(pool.clone(), e.clone()).await.len(), 3);
    s.registrar(empresa_de(&e), con("reg-3", "2026-12-v2"))
        .await
        .unwrap();
    assert_eq!(filas(pool.clone(), e.clone()).await.len(), 6);
    // Sin cobertura no se guarda nada, ni el contacto.
    let antes = contar(&pool, &e, "contactos.contactos").await;
    let mut vacia = registro(&e, "reg-4", &tel(51));
    vacia.consentimiento.cubre = vec![];
    assert_eq!(
        s.registrar(empresa_de(&e), vacia).await.unwrap_err(),
        ErrorRegistro::DatoInvalido { campo: "cubre" }
    );
    assert_eq!(contar(&pool, &e, "contactos.contactos").await, antes);
}

/// El almacén real de seguimiento, pero que falla UNA vez al guardar el lead (como una base que no responde justo ahí): sirve para
/// ver qué pasa cuando contactos ya terminó y seguimiento no.
struct LeadQueFallaUnaVez {
    real: seguimiento_outbound::EscrituraSeguimientoPg,
    falla: std::sync::atomic::AtomicBool,
}

use seguimiento_application::ports::outbound::GuardarLeadDeLanding;

impl GuardarLeadDeLanding for LeadQueFallaUnaVez {
    async fn buscar_registrado(
        &self,
        empresa: EmpresaId,
        origen: seguimiento_domain::Origen,
        id_externo: &str,
    ) -> Result<Option<seguimiento_application::ports::outbound::LeadGuardado>, kernel::ErrorAlmacen> {
        self.real.buscar_registrado(empresa, origen, id_externo).await
    }

    async fn registrar(
        &self,
        autor: &kernel::Autor,
        empresa: EmpresaId,
        contacto: kernel::ContactoId,
        nuevo: &seguimiento_domain::NuevoLead,
    ) -> Result<Option<seguimiento_application::ports::outbound::LeadGuardado>, kernel::ErrorAlmacen> {
        if self.falla.swap(false, std::sync::atomic::Ordering::SeqCst) {
            return Err(kernel::ErrorAlmacen::NoDisponible);
        }
        self.real.registrar(autor, empresa, contacto, nuevo).await
    }

    async fn completar(
        &self,
        autor: &kernel::Autor,
        empresa: EmpresaId,
        lead: kernel::LeadId,
        nuevo: &seguimiento_domain::NuevoLead,
    ) -> Result<Option<seguimiento_application::ports::outbound::LeadGuardado>, kernel::ErrorAlmacen> {
        self.real.completar(autor, empresa, lead, nuevo).await
    }
}

#[tokio::test]
async fn si_contactos_termina_y_falla_el_lead_un_reintento_completa_sin_duplicar_nada() {
    // Aceptación: 027-A15
    // Seguridad: un fallo a medias no deja datos huérfanos ni duplicados al reintentar con el mismo id_externo.
    let Some((app, pool)) = app().await else { return };
    let e = nueva_empresa(&app, &pool).await;
    let empresas = Arc::new(empresas_application::ServicioConsultasEmpresas::nuevo(
        empresas_outbound::LecturaEmpresasPg::nuevo(pool.clone()),
    ));
    let (cc, cq) = crm_api::servicios_de_contactos(&pool, &empresas);
    let usuarios = Arc::new(usuarios_application::ServicioConsultasUsuarios::nuevo(
        usuarios_outbound::LecturaUsuariosPg::nuevo(pool.clone()),
        usuarios_outbound::EmpresasPorApi(Arc::clone(&empresas)),
    ));
    let s = seguimiento_application::ServicioComandosSeguimiento::nuevo(
        LeadQueFallaUnaVez {
            real: seguimiento_outbound::EscrituraSeguimientoPg::nuevo(pool.clone()),
            falla: std::sync::atomic::AtomicBool::new(true),
        },
        seguimiento_outbound::EmpresasYMarcasPorApi(
            Arc::clone(&empresas),
            Arc::new(empresas_application::ServicioConsultasMarcas::nuevo(
                empresas_outbound::LecturaMarcasPg::nuevo(pool.clone()),
                empresas_outbound::LecturaEmpresasPg::nuevo(pool.clone()),
            )),
        ),
        seguimiento_outbound::RelojDelSistema,
        seguimiento_outbound::ContactosPorApi(cc, cq),
        seguimiento_outbound::AsesoresPorApi(usuarios),
        (),
    );
    let primero = s.registrar(empresa_de(&e), registro(&e, "reg-1", &tel(60))).await;
    assert!(matches!(primero, Err(ErrorRegistro::Almacen(_))), "{primero:?}");
    // Contactos terminó completo (contacto y aceptación); seguimiento no dejó nada.
    assert_eq!(contar(&pool, &e, "contactos.contactos").await, 1);
    assert_eq!(contar(&pool, &e, "contactos.consentimientos").await, 1);
    assert_eq!(contar(&pool, &e, "seguimiento.leads").await, 0);
    let ok = s
        .registrar(empresa_de(&e), registro(&e, "reg-1", &tel(60)))
        .await
        .unwrap();
    assert_eq!(ok.resultado, ResultadoRegistro::Creado { completo: true });
    for (tabla, cuantos) in [
        ("contactos.contactos", 1),
        ("contactos.consentimientos", 1),
        ("seguimiento.leads", 1),
        ("seguimiento.oportunidades", 1),
        ("seguimiento.tareas", 4),
    ] {
        assert_eq!(contar(&pool, &e, tabla).await, cuantos, "{tabla}");
    }
}

#[tokio::test]
async fn si_falla_la_aceptacion_no_queda_ni_el_contacto_nuevo() {
    // Aceptación: 027-A15
    // Seguridad: nunca hay un contacto sin su aceptación: el contacto y la aceptación son una sola transacción.
    use contactos_api::{AceptacionDeLanding, ErrorAceptacion, RegistrarAceptacionDeLanding};
    let Some((app, pool)) = app().await else { return };
    let e = nueva_empresa(&app, &pool).await;
    let empresas = Arc::new(empresas_application::ServicioConsultasEmpresas::nuevo(
        empresas_outbound::LecturaEmpresasPg::nuevo(pool.clone()),
    ));
    let (cc, _) = crm_api::servicios_de_contactos(&pool, &empresas);
    // Una restricción puesta a propósito por el dueño de las tablas: rechaza el consentimiento con ese texto, y solo ese.
    let dueno = plataforma::bd::conectar(&std::env::var("TEST_DATABASE_URL_MIGRACIONES").unwrap(), 1)
        .await
        .unwrap();
    sqlx::query(
        "CREATE OR REPLACE FUNCTION contactos.falla_a_proposito() RETURNS trigger LANGUAGE plpgsql AS
         $$ BEGIN RAISE EXCEPTION 'falla a proposito'; END $$",
    )
    .execute(&dueno)
    .await
    .unwrap();
    sqlx::query("DROP TRIGGER IF EXISTS falla_a_proposito ON contactos.consentimientos")
        .execute(&dueno)
        .await
        .unwrap();
    sqlx::query(
        "CREATE TRIGGER falla_a_proposito BEFORE INSERT ON contactos.consentimientos FOR EACH ROW
         WHEN (NEW.texto = 'FALLA-A-PROPOSITO') EXECUTE FUNCTION contactos.falla_a_proposito()",
    )
    .execute(&dueno)
    .await
    .unwrap();
    let r = cc
        .registrar_aceptacion_de_landing(
            empresa_de(&e),
            &tel(61),
            AceptacionDeLanding {
                nombre: Some("Ana Pérez".into()),
                correo: None,
                version: "v1".into(),
                texto: "FALLA-A-PROPOSITO".into(),
                ip: None,
                cubre: vec![WHATSAPP],
                contacto_esperado: None,
            },
        )
        .await;
    sqlx::query("DROP TRIGGER IF EXISTS falla_a_proposito ON contactos.consentimientos")
        .execute(&dueno)
        .await
        .unwrap();
    assert!(matches!(r, Err(ErrorAceptacion::Almacen(_))), "{r:?}");
    assert_eq!(
        contar(&pool, &e, "contactos.contactos").await,
        0,
        "ni el contacto nuevo"
    );
    assert_eq!(contar(&pool, &e, "contactos.contacto_identidades").await, 0);
    assert_eq!(contar(&pool, &e, "contactos.auditoria").await, 0);
}

#[tokio::test]
async fn una_marca_de_otra_empresa_o_inexistente_no_se_acepta_y_no_deja_nada() {
    // Aceptación: 024-A84
    // Aceptación: 027-A16
    // Seguridad: un registro con la marca de otra empresa no crea la oportunidad en ella ni deja contacto, consentimiento o lead.
    let Some((app, pool)) = app().await else { return };
    let (a, b) = (nueva_empresa(&app, &pool).await, nueva_empresa(&app, &pool).await);
    let s = servicio(&pool);
    for (nombre, marca_id) in [
        ("de otra empresa", marca(&b, 1)),
        ("inexistente", MarcaId::desde(Uuid::from_u128(0xdead))),
    ] {
        let mut r = registro(&a, "reg-1", &tel(70));
        r.marca_id = marca_id;
        assert_eq!(
            s.registrar(empresa_de(&a), r).await.unwrap_err(),
            ErrorRegistro::DatoInvalido { campo: "marca_id" },
            "{nombre}"
        );
    }
    for tabla in [
        "contactos.contactos",
        "contactos.consentimientos",
        "seguimiento.leads",
        "seguimiento.oportunidades",
    ] {
        assert_eq!(contar(&pool, &a, tabla).await, 0, "{tabla}");
        assert_eq!(contar(&pool, &b, tabla).await, 0, "{tabla} de la otra empresa");
    }
    // La de la propia empresa sí.
    s.registrar(empresa_de(&a), registro(&a, "reg-2", &tel(70)))
        .await
        .unwrap();
}

/// El mismo registro, pero de quien dejó sus datos y no terminó: sin respuestas ni lo calculado, y sin correo.
fn incompleto(e: &str, id: &str, telefono: &str) -> RegistroLanding {
    RegistroLanding {
        completo: false,
        respuestas: vec![RespuestaLanding {
            pregunta_id: PreguntaId::desde(id_de_prueba(e, PREGUNTA_CIUDAD)),
            valores: vec!["Cusco".into()],
        }],
        correo: None,
        calificado: None,
        puntaje: None,
        ..registro(e, id, telefono)
    }
}

/// Un lead tal como está: si está completo (`completado_en` no nulo), lo calculado y sus respuestas por pregunta.
type EstadoDelLead = (bool, Option<bool>, Option<i32>, Vec<(Uuid, String)>);

/// El estado del lead de la empresa.
async fn estado_del_lead(pool: &PgPool, e: &str, lead: Uuid) -> EstadoDelLead {
    let mut tx = transaccion_de(pool, empresa_de(e)).await.unwrap();
    let (completo, calificado, puntaje): (bool, Option<bool>, Option<i32>) = sqlx::query_as(
        "SELECT completado_en IS NOT NULL, calificado, puntaje FROM seguimiento.leads WHERE id = $1",
    )
    .bind(lead)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    let respuestas: Vec<(Uuid, String)> = sqlx::query_as(
        "SELECT pregunta_id, respuesta FROM seguimiento.lead_respuestas WHERE lead_id = $1 ORDER BY pregunta_id",
    )
    .bind(lead)
    .fetch_all(&mut *tx)
    .await
    .unwrap();
    tx.rollback().await.unwrap();
    (completo, calificado, puntaje, respuestas)
}

#[tokio::test]
async fn un_lead_incompleto_se_completa_con_el_mismo_id_externo_sin_duplicar_nada() {
    // Aceptación: 027-A17
    // Aceptación: 027-A18
    // Seguridad: completar no abre otro lead, otra oportunidad ni otra cadencia, y la última respuesta vale.
    let Some((app, pool)) = app().await else { return };
    let e = nueva_empresa(&app, &pool).await;
    let s = servicio(&pool);
    let primero = s
        .registrar(empresa_de(&e), incompleto(&e, "reg-1", &tel(80)))
        .await
        .unwrap();
    assert_eq!(primero.resultado, ResultadoRegistro::Creado { completo: false });
    let (completo, calificado, puntaje, respuestas) = estado_del_lead(&pool, &e, primero.lead.valor()).await;
    assert_eq!((completo, calificado, puntaje), (false, None, None));
    assert_eq!(respuestas.len(), 1, "las respuestas que alcanzó a dejar");
    assert_eq!(contar(&pool, &e, "seguimiento.tareas").await, 4);
    // Llega completo: más correo, otra cobertura, una respuesta repetida (vale la última) y otra nueva.
    let email = CoberturaConsentimiento {
        finalidad: FinalidadConsentimiento::Promociones,
        canal: CanalConsentimiento::Email,
    };
    let mut r = registro(&e, "reg-1", &tel(80));
    r.consentimiento.cubre = vec![WHATSAPP, email];
    let segundo = s.registrar(empresa_de(&e), r).await.unwrap();
    assert_eq!(segundo.resultado, ResultadoRegistro::Completado);
    assert_eq!(
        (segundo.contacto, segundo.lead, segundo.oportunidad),
        (primero.contacto, primero.lead, primero.oportunidad)
    );
    let (completo, calificado, puntaje, respuestas) = estado_del_lead(&pool, &e, primero.lead.valor()).await;
    assert_eq!((completo, calificado, puntaje), (true, Some(true), Some(8)));
    let por_pregunta: std::collections::HashMap<Uuid, String> = respuestas.into_iter().collect();
    assert_eq!(
        por_pregunta[&id_de_prueba(&e, PREGUNTA_CIUDAD)],
        "Lima",
        "la última respuesta vale"
    );
    assert_eq!(
        por_pregunta[&id_de_prueba(&e, PREGUNTA_INTERES)],
        "Ventas\nMarketing"
    );
    for (tabla, cuantos) in [
        ("seguimiento.leads", 1),
        ("seguimiento.oportunidades", 1),
        ("seguimiento.tareas", 4),
        ("contactos.contactos", 1),
        ("contactos.consentimientos", 2),
    ] {
        assert_eq!(contar(&pool, &e, tabla).await, cuantos, "{tabla}");
    }
    // El correo se sumó al contacto con las reglas de siempre.
    let mut tx = transaccion_de(&pool, empresa_de(&e)).await.unwrap();
    let correos: i64 =
        sqlx::query_scalar("SELECT count(*) FROM contactos.contacto_identidades WHERE tipo = 'email'")
            .fetch_one(&mut *tx)
            .await
            .unwrap();
    tx.rollback().await.unwrap();
    assert_eq!(correos, 1);
    // Un completo repetido y un incompleto tardío no cambian nada.
    for r in [registro(&e, "reg-1", &tel(80)), incompleto(&e, "reg-1", &tel(80))] {
        let otra = s.registrar(empresa_de(&e), r).await.unwrap();
        assert_eq!(otra.resultado, ResultadoRegistro::SinCambios);
        assert_eq!(otra.lead, primero.lead);
    }
    assert_eq!(contar(&pool, &e, "contactos.consentimientos").await, 2);
}

#[tokio::test]
async fn completar_con_otro_telefono_u_otra_marca_es_de_otro_registro_y_no_guarda_nada() {
    // Aceptación: 027-A18
    // Seguridad: un id_externo no sirve para tocar el lead de otra persona ni de otra marca; y no deja contacto ni consentimiento.
    let Some((app, pool)) = app().await else { return };
    let e = nueva_empresa(&app, &pool).await;
    let s = servicio(&pool);
    let primero = s
        .registrar(empresa_de(&e), incompleto(&e, "reg-1", &tel(81)))
        .await
        .unwrap();
    let tablas = [
        "contactos.contactos",
        "contactos.consentimientos",
        "contactos.contacto_identidades",
        "contactos.auditoria",
        "seguimiento.leads",
        "seguimiento.oportunidades",
        "seguimiento.auditoria",
    ];
    let mut antes = Vec::new();
    for t in tablas {
        antes.push(contar(&pool, &e, t).await);
    }
    let otro_telefono = registro(&e, "reg-1", &tel(82));
    assert_eq!(
        s.registrar(empresa_de(&e), otro_telefono).await.unwrap_err(),
        ErrorRegistro::IdExternoDeOtroRegistro
    );
    let mut otra_marca = registro(&e, "reg-1", &tel(81));
    otra_marca.marca_id = marca(&e, 2);
    assert_eq!(
        s.registrar(empresa_de(&e), otra_marca).await.unwrap_err(),
        ErrorRegistro::IdExternoDeOtroRegistro
    );
    let mut despues = Vec::new();
    for t in tablas {
        despues.push(contar(&pool, &e, t).await);
    }
    assert_eq!(
        antes, despues,
        "no se guardó nada, ni un contacto nuevo para el otro teléfono"
    );
    let (completo, ..) = estado_del_lead(&pool, &e, primero.lead.valor()).await;
    assert!(!completo, "el lead sigue incompleto");
}

#[tokio::test]
async fn con_pedidos_a_la_vez_queda_un_lead_una_oportunidad_y_un_solo_quedo_completo() {
    // Aceptación: 027-A19
    // Seguridad: el aviso a Meta y la inscripción salen una sola vez: de todos los pedidos con el mismo id_externo, uno solo dice
    // «quedó completo»; la base lo sostiene con el UPDATE ... WHERE completado_en IS NULL.
    let Some((app, pool)) = app().await else { return };
    let e = nueva_empresa(&app, &pool).await;
    let s = servicio(&pool);
    let correr = |s: Arc<crm_api::ComandosDeSeguimiento>,
                  e: String,
                  id: String,
                  incompletos: usize,
                  completos: usize| async move {
        let mut tareas = Vec::new();
        for n in 0..(incompletos + completos) {
            let (s, e, id) = (Arc::clone(&s), e.clone(), id.clone());
            let r = if n < incompletos {
                incompleto(&e, &id, &tel(90))
            } else {
                registro(&e, &id, &tel(90))
            };
            tareas.push(tokio::spawn(async move { s.registrar(empresa_de(&e), r).await }));
        }
        let mut resultados = Vec::new();
        for t in tareas {
            resultados.push(t.await.unwrap().unwrap());
        }
        resultados
    };
    // Varios completos a la vez sobre un id nuevo.
    let rs = correr(Arc::clone(&s), e.clone(), "solo-completos".into(), 0, 8).await;
    assert_eq!(
        rs.iter().filter(|r| r.resultado.quedo_completo()).count(),
        1,
        "{rs:?}"
    );
    assert!(
        rs.windows(2)
            .all(|p| p[0].lead == p[1].lead && p[0].oportunidad == p[1].oportunidad)
    );
    // Un incompleto y completos a la vez, varias veces (el que gana la carrera cambia).
    for ronda in 0..6 {
        let rs = correr(Arc::clone(&s), e.clone(), format!("mezcla-{ronda}"), 2, 6).await;
        assert_eq!(
            rs.iter().filter(|r| r.resultado.quedo_completo()).count(),
            1,
            "ronda {ronda}: {rs:?}"
        );
        assert!(
            rs.windows(2)
                .all(|p| p[0].lead == p[1].lead && p[0].oportunidad == p[1].oportunidad)
        );
        let (completo, ..) = estado_del_lead(&pool, &e, rs[0].lead.valor()).await;
        assert!(completo, "ronda {ronda}");
    }
    // Varios completos a la vez sobre un lead que ya estaba incompleto: solo uno lo completa.
    let primero = s
        .registrar(empresa_de(&e), incompleto(&e, "ya-incompleto", &tel(90)))
        .await
        .unwrap();
    let rs = correr(Arc::clone(&s), e.clone(), "ya-incompleto".into(), 0, 8).await;
    assert_eq!(
        rs.iter()
            .filter(|r| r.resultado == ResultadoRegistro::Completado)
            .count(),
        1,
        "{rs:?}"
    );
    assert!(rs.iter().all(|r| r.lead == primero.lead));
    // Un lead por id_externo y una sola oportunidad abierta para la persona y la marca.
    assert_eq!(contar(&pool, &e, "seguimiento.leads").await, 8);
    assert_eq!(contar(&pool, &e, "seguimiento.oportunidades").await, 1);
    assert_eq!(contar(&pool, &e, "seguimiento.tareas").await, 4);
}

#[tokio::test]
async fn la_auditoria_de_crear_y_completar_no_lleva_datos_personales_y_la_app_solo_completa() {
    // Aceptación: 027-A20
    // Seguridad: dos filas de auditoría del sistema sin datos personales; crm_app solo puede cambiar lo que completa un lead.
    let Some((app, pool)) = app().await else { return };
    let e = nueva_empresa(&app, &pool).await;
    let s = servicio(&pool);
    let r = s
        .registrar(empresa_de(&e), incompleto(&e, "reg-1", &tel(83)))
        .await
        .unwrap();
    s.registrar(empresa_de(&e), registro(&e, "reg-1", &tel(83)))
        .await
        .unwrap();
    let filas: Vec<FilaAuditoria> = auditoria(&pool, &e, "seguimiento")
        .await
        .into_iter()
        .filter(|f| f.1 == "lead")
        .collect();
    let acciones: Vec<&str> = filas.iter().map(|f| f.0.as_str()).collect();
    assert_eq!(
        acciones,
        vec!["registrar_desde_landing", "completar_desde_landing"]
    );
    for f in &filas {
        assert_eq!((f.2.as_str(), f.3), ("sistema", None));
        for dato in [
            "Ana",
            &tel(83),
            "reg-1",
            "ana.perez",
            "Lima",
            "Cusco",
            "Ventas",
            IP,
            "Autorizo",
        ] {
            assert!(!f.4.contains(dato), "{dato} salió en la auditoría: {}", f.4);
        }
    }
    // Lo único que la app puede cambiar de un lead: completar uno incompleto. Uno completo no se toca ni se reabre.
    let otro = s
        .registrar(empresa_de(&e), incompleto(&e, "reg-2", &tel(84)))
        .await
        .unwrap();
    let tocar = |sql: &'static str, lead: Uuid| {
        let (pool, e) = (pool.clone(), e.clone());
        async move {
            let mut tx = transaccion_de(&pool, empresa_de(&e)).await.unwrap();
            let filas = sqlx::query(sql)
                .bind(lead)
                .execute(&mut *tx)
                .await?
                .rows_affected();
            tx.commit().await?;
            Ok::<u64, sqlx::Error>(filas)
        }
    };
    let reabrir = "UPDATE seguimiento.leads SET completado_en = NULL WHERE id = $1";
    let cambiar = "UPDATE seguimiento.leads SET puntaje = 9, calificado = false WHERE id = $1";
    let completar = "UPDATE seguimiento.leads SET puntaje = 9, completado_en = now() WHERE id = $1";
    for sql in [reabrir, cambiar, completar] {
        assert_eq!(
            tocar(sql, r.lead.valor()).await.unwrap(),
            0,
            "un lead completo no cambia: {sql}"
        );
    }
    let (completo, _, puntaje, _) = estado_del_lead(&pool, &e, r.lead.valor()).await;
    assert_eq!((completo, puntaje), (true, Some(8)));
    assert_eq!(
        codigo(tocar(cambiar, otro.lead.valor()).await).as_deref(),
        Some("42501"),
        "solo para completarlo"
    );
    assert_eq!(tocar(completar, otro.lead.valor()).await.unwrap(), 1);
    let mut tx = transaccion_de(&pool, empresa_de(&e)).await.unwrap();
    sqlx::query("UPDATE seguimiento.lead_respuestas SET respuesta = 'otra'")
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.rollback().await.unwrap();
}

#[tokio::test]
async fn la_base_rechaza_un_lead_con_una_marca_que_no_existe_o_de_otra_empresa() {
    // Aceptación: 027-A16
    // Seguridad: la clave foránea compuesta `leads_marca` es la última defensa: aunque el servicio fallara, la base no deja un lead
    // con la marca de otra empresa ni con una inexistente.
    let Some((app, pool)) = app().await else { return };
    let (a, b) = (nueva_empresa(&app, &pool).await, nueva_empresa(&app, &pool).await);
    let contacto = servicio(&pool)
        .registrar(empresa_de(&a), registro(&a, "reg-1", &tel(75)))
        .await
        .unwrap()
        .contacto;
    for (nombre, marca_id) in [
        ("de otra empresa", marca(&b, 1).valor()),
        ("inexistente", Uuid::from_u128(0xdead)),
    ] {
        let mut tx = transaccion_de(&pool, empresa_de(&a)).await.unwrap();
        let r = sqlx::query(
            "INSERT INTO seguimiento.leads (empresa_id, contacto_id, origen, id_externo, marca_id)
             VALUES ($1, $2, 'landing', 'directo', $3)",
        )
        .bind(uuid(&a))
        .bind(contacto.valor())
        .bind(marca_id)
        .execute(&mut *tx)
        .await;
        assert_eq!(codigo(r).as_deref(), Some("23503"), "marca {nombre}");
    }
    // La propia sí, y sin marca (como los leads de «crear oportunidad») también.
    let mut tx = transaccion_de(&pool, empresa_de(&a)).await.unwrap();
    for (id, marca_id) in [("propia", Some(marca(&a, 2).valor())), ("sin-marca", None)] {
        sqlx::query(
            "INSERT INTO seguimiento.leads (empresa_id, contacto_id, origen, id_externo, marca_id)
             VALUES ($1, $2, 'landing', $3, $4)",
        )
        .bind(uuid(&a))
        .bind(contacto.valor())
        .bind(id)
        .bind(marca_id)
        .execute(&mut *tx)
        .await
        .unwrap();
    }
    tx.rollback().await.unwrap();
}

// Seguridad: incluso al escribir directamente como crm_app, las dos referencias del registro se limitan a su empresa.
#[tokio::test]
async fn la_base_rechaza_campanas_y_preguntas_ajenas_o_inexistentes() {
    let Some((app, pool)) = app().await else { return };
    let (a, b) = (nueva_empresa(&app, &pool).await, nueva_empresa(&app, &pool).await);
    let propio = servicio(&pool)
        .registrar(empresa_de(&a), registro(&a, "reg-1", &tel(76)))
        .await
        .unwrap();
    let inexistente = Uuid::from_u128(0xdead);
    for (origen, campana, pregunta) in [
        (
            "ajena",
            id_de_prueba(&b, CAMPANA),
            id_de_prueba(&b, PREGUNTA_CIUDAD),
        ),
        ("inexistente", inexistente, inexistente),
    ] {
        let mut tx = transaccion_de(&pool, empresa_de(&a)).await.unwrap();
        let lead = sqlx::query(
            "INSERT INTO seguimiento.leads (empresa_id, contacto_id, origen, campana_id)
             VALUES ($1, $2, 'landing', $3)",
        )
        .bind(uuid(&a))
        .bind(propio.contacto.valor())
        .bind(campana)
        .execute(&mut *tx)
        .await;
        assert_eq!(codigo(lead).as_deref(), Some("23503"), "campaña {origen}");
        tx.rollback().await.unwrap();

        let mut tx = transaccion_de(&pool, empresa_de(&a)).await.unwrap();
        let respuesta = sqlx::query(
            "INSERT INTO seguimiento.lead_respuestas (empresa_id, lead_id, pregunta_id, respuesta)
             VALUES ($1, $2, $3, 'Lima')",
        )
        .bind(uuid(&a))
        .bind(propio.lead.valor())
        .bind(pregunta)
        .execute(&mut *tx)
        .await;
        assert_eq!(codigo(respuesta).as_deref(), Some("23503"), "pregunta {origen}");
        tx.rollback().await.unwrap();
    }
}

#[test]
fn un_registro_en_una_traza_no_muestra_datos_personales() {
    // Aceptación: 027-A21
    // Seguridad: los tipos públicos y los del dominio se pueden imprimir con `{:?}` (una traza, un error) sin filtrar a la persona.
    let e = Uuid::from_u128(7).to_string();
    let mut r = registro(&e, "reg-secreto", &tel(90));
    r.origen.utm_term = Some("termino-buscado".into());
    r.origen.fbp = Some("fb.1.navegador".into());
    let c = &r.consentimiento;
    let aceptacion = contactos_api::AceptacionDeLanding {
        nombre: Some(r.nombre.clone()),
        correo: r.correo.clone(),
        version: c.version.clone(),
        texto: c.texto.clone(),
        ip: c.ip,
        cubre: c.cubre.clone(),
        contacto_esperado: None,
    };
    let valida = contactos_domain::AceptacionValida::validar(
        Some(&r.nombre),
        r.correo.as_deref(),
        &c.version,
        &c.texto,
        c.ip,
        &c.cubre,
    )
    .unwrap();
    let datos = seguimiento_domain::DatosDeLead {
        id_externo: &r.id_externo,
        origen: seguimiento_domain::Origen::Landing,
        marca: r.marca_id,
        campana: None,
        producto: None,
        codigo_campana: None,
        nombre: &r.nombre,
        telefono: &r.telefono,
        correo: r.correo.as_deref(),
        consentimiento_version: &c.version,
        consentimiento_texto: &c.texto,
        cubre: &c.cubre,
        publicidad: vec![("fbp", r.origen.fbp.as_deref())],
        respuestas: vec![(r.respuestas[0].pregunta_id, vec!["Lima"])],
        calificado: None,
        puntaje: None,
        completo: true,
    };
    let nuevo =
        seguimiento_domain::NuevoLead::validar(datos.clone(), time::OffsetDateTime::UNIX_EPOCH).unwrap();
    for impreso in [
        format!("{r:?}"),
        format!("{:?}", r.respuestas),
        format!("{:?}", r.origen),
        format!("{c:?}"),
        format!("{aceptacion:?}"),
        format!("{valida:?}"),
        format!("{datos:?}"),
        format!("{nuevo:?}"),
    ] {
        for dato in [
            "Ana",
            &tel(90),
            "ana.perez",
            "Lima",
            "Ventas",
            IP,
            "Autorizo",
            "reg-secreto",
            "IwAR",
            "fb.1",
        ] {
            assert!(!impreso.contains(dato), "{dato} salió en {impreso}");
        }
    }
}

#[tokio::test]
async fn los_leads_que_ya_existian_quedan_completos_con_la_hora_en_que_llegaron() {
    // Aceptación: 027-A22
    // La 0006 sobre una base con un lead viejo: su `completado_en` es su `recibido_en`, no la hora de la migración, y la tabla
    // sigue con la seguridad por fila forzada. Solo corre hasta la 0006: las siguientes apuntan a otros módulos.
    let Ok(url_dueno) = std::env::var("TEST_DATABASE_URL_MIGRACIONES") else {
        assert!(
            std::env::var("EXIGIR_BD").is_err(),
            "EXIGIR_BD=1 exige la base de prueba"
        );
        return;
    };
    let opciones: sqlx::postgres::PgConnectOptions = url_dueno.parse().unwrap();
    let nombre = format!("landing_vieja_{}", Uuid::new_v4().simple());
    let admin = PgPool::connect_with(opciones.clone()).await.unwrap();
    sqlx::query(sqlx::AssertSqlSafe(format!("CREATE DATABASE {nombre}")))
        .execute(&admin)
        .await
        .unwrap();
    let pool = PgPool::connect_with(opciones.database(&nombre)).await.unwrap();
    for (migraciones, esquema) in [
        (empresas_outbound::migraciones(), empresas_outbound::ESQUEMA),
        (usuarios_outbound::migraciones(), usuarios_outbound::ESQUEMA),
        (contactos_outbound::migraciones(), contactos_outbound::ESQUEMA),
    ] {
        plataforma::bd::migrar(&pool, migraciones, esquema).await.unwrap();
    }
    let mut seguimiento = seguimiento_outbound::migraciones();
    seguimiento.create_schema(seguimiento_outbound::ESQUEMA);
    seguimiento.dangerous_set_table_name(format!("{}._sqlx_migrations", seguimiento_outbound::ESQUEMA));
    seguimiento.run_to(5, &pool).await.unwrap();
    let empresa: Uuid = sqlx::query_scalar(
        "INSERT INTO empresas.empresas (nombre, slug) VALUES ('Vieja', 'vieja-landing') RETURNING id",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    let mut tx = transaccion_de(&pool, EmpresaId::desde(empresa)).await.unwrap();
    sqlx::query(
        "WITH c AS (INSERT INTO contactos.contactos (empresa_id) VALUES ($1) RETURNING id)
         INSERT INTO seguimiento.leads (empresa_id, contacto_id, origen, id_externo, recibido_en)
         SELECT $1, id, 'landing', 'viejo', '2026-11-01T10:00:00-05' FROM c",
    )
    .bind(empresa)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    seguimiento.run_to(6, &pool).await.unwrap();
    let mut tx = transaccion_de(&pool, EmpresaId::desde(empresa)).await.unwrap();
    let iguales: Vec<bool> = sqlx::query_scalar("SELECT completado_en = recibido_en FROM seguimiento.leads")
        .fetch_all(&mut *tx)
        .await
        .unwrap();
    let forzada: bool = sqlx::query_scalar(
        "SELECT relforcerowsecurity FROM pg_class WHERE oid = 'seguimiento.leads'::regclass",
    )
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.rollback().await.unwrap();
    pool.close().await;
    sqlx::query(sqlx::AssertSqlSafe(format!(
        "DROP DATABASE {nombre} WITH (FORCE)"
    )))
    .execute(&admin)
    .await
    .unwrap();
    assert_eq!(iguales, vec![true]);
    assert!(forzada, "la seguridad por fila sigue forzada");
}
