//! Contactos (spec 015) contra PostgreSQL de verdad: las rutas con la app completa, la seguridad por fila y los privilegios
//! de `crm_app` directo en la base, la API pública, la auditoría y la migración 0007 sobre empresas que ya existían. Cada
//! prueba lleva el id de su escenario (`015-A#`). Las de seguridad se demostraron rompiendo a propósito lo que protegen: la
//! evidencia está en la entrega de la pieza.
//!
//! Necesitan la base de prueba (`TEST_DATABASE_URL` y `TEST_DATABASE_URL_MIGRACIONES`); sin ella se saltan, salvo con
//! `EXIGIR_BD=1` (lo pone `scripts/verificar.sh`).
#![allow(clippy::unwrap_used)]

mod comun;

use axum::Router;
use axum::http::{Method, StatusCode};
use comun::{agregar, app_con, correo, crear_empresa, pedir, pedir_como};
use contactos_api::{
    BuscarOCrearContacto, ConsultaContactos, DocumentoContacto, ErrorBuscarContactos, ErrorBuscarOCrear,
    ErrorResumenes, MAX_RESUMENES,
};
use empresas_application::ServicioConsultasEmpresas;
use empresas_outbound::LecturaEmpresasPg;
use kernel::{ContactoId, EmpresaId};
use plataforma::bd::transaccion_de;
use serde_json::{Value, json};
use sqlx::PgPool;
use std::sync::Arc;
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

/// Una empresa con una persona de cada rol base. Cada campo es el token de esa persona.
struct Equipo {
    empresa: String,
    admin: String,
    admin_usuario: String,
    gerencia: String,
    marketing: String,
    coordinacion: String,
    atencion: String,
}

async fn equipo(app: &Router) -> Equipo {
    let empresa = crear_empresa(app).await["id"].as_str().unwrap().to_owned();
    let mut tokens = Vec::new();
    let mut admin_usuario = String::new();
    for rol in [
        "Administrador",
        "Gerencia",
        "Marketing",
        "Coordinación de marketing",
        "Atención al cliente",
    ] {
        let c = correo("persona");
        let usuario = agregar(app, &empresa, &c, rol).await;
        if rol == "Administrador" {
            admin_usuario = usuario;
        }
        tokens.push(format!("persona:{c}"));
    }
    let mut t = tokens.into_iter();
    Equipo {
        empresa,
        admin: t.next().unwrap(),
        admin_usuario,
        gerencia: t.next().unwrap(),
        marketing: t.next().unwrap(),
        coordinacion: t.next().unwrap(),
        atencion: t.next().unwrap(),
    }
}

fn ruta(empresa: &str) -> String {
    format!("/v1/empresas/{empresa}/contactos")
}

fn ruta_de(empresa: &str, contacto: &str) -> String {
    format!("/v1/empresas/{empresa}/contactos/{contacto}")
}

/// Las identidades de la respuesta sin su `id` (lo genera la base y cambia en cada corrida), para compararlas con lo esperado.
fn sin_ids(identidades: &Value) -> Value {
    let quitadas = identidades.as_array().unwrap().iter().map(|i| {
        let mut i = i.clone();
        i.as_object_mut().unwrap().remove("id");
        i
    });
    Value::Array(quitadas.collect())
}

/// Un teléfono E.164 distinto cada vez, para no chocar con otras pruebas en la misma empresa.
fn telefono(n: u32) -> String {
    format!("+5198{n:07}")
}

/// Crea un contacto como el token dado y devuelve su JSON; falla si no responde 201.
async fn crear(app: &Router, token: &str, empresa: &str, cuerpo: Value) -> Value {
    let (s, c, _) = pedir_como(app, Some(token), Method::POST, &ruta(empresa), Some(cuerpo)).await;
    assert_eq!(s, StatusCode::CREATED, "{c}");
    c
}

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

/// Las filas de auditoría de contactos de una empresa, de la más vieja a la más nueva:
/// `(accion, entidad_id, actor_tipo, usuario_id, id_pedido, cambios como texto)`.
type FilaAuditoria = (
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
        "SELECT accion, entidad_id, actor_tipo, usuario_id, id_pedido, cambios::text
         FROM contactos.auditoria WHERE empresa_id = $1 ORDER BY creado_en, id",
    )
    .bind(uuid(empresa))
    .fetch_all(&mut *tx)
    .await
    .unwrap();
    tx.rollback().await.unwrap();
    filas
}

// ---------------------------------------------------------------------------------------------------------------------
// Las rutas.

#[tokio::test]
async fn crear_responde_201_con_location_y_deja_sus_identidades_principales() {
    // Aceptación: 015-A1
    let Some((app, _)) = app().await else { return };
    let e = equipo(&app).await;
    let (s, c, _) = pedir_como(
        &app,
        Some(&e.admin),
        Method::POST,
        &ruta(&e.empresa),
        Some(
            json!({"nombre": "  Rosa   Quispe ", "telefono": "+51 987 654 321", "correo": "Rosa@Renaser.PE"}),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED, "{c}");
    let id = c["id"].as_str().unwrap();
    assert_eq!(c["version"], 1);
    assert_eq!(c["nombre"], "Rosa Quispe");
    assert_eq!(
        sin_ids(&c["identidades"]),
        json!([
            {"tipo": "email", "valor": "rosa@renaser.pe", "es_principal": true},
            {"tipo": "telefono", "valor": "+51987654321", "es_principal": true},
        ])
    );
    assert_eq!(c["consentimientos"], json!([]));
    // El Location lleva a lo creado.
    let (s, visto, _) = pedir_como(&app, Some(&e.admin), Method::GET, &ruta_de(&e.empresa, id), None).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(visto["id"], c["id"]);
}

#[tokio::test]
async fn un_telefono_o_correo_repetido_es_409_y_no_deja_ninguna_fila() {
    // Aceptación: 015-A2
    let Some((app, pool)) = app().await else { return };
    let e = equipo(&app).await;
    crear(
        &app,
        &e.admin,
        &e.empresa,
        json!({"telefono": "+51987654321", "correo": "a@renaser.pe"}),
    )
    .await;
    assert_eq!(contar(&pool, &e.empresa, "contactos.contactos").await, 1);
    assert_eq!(
        contar(&pool, &e.empresa, "contactos.contacto_identidades").await,
        2
    );
    for cuerpo in [
        json!({"telefono": "+51 987-654-321"}),
        json!({"correo": "A@RENASER.PE"}),
        // Una identidad nueva junto a una repetida: no queda ni el contacto ni la identidad nueva.
        json!({"telefono": "+51987654321", "correo": "nuevo@renaser.pe", "whatsapp_id": "wa-nuevo"}),
    ] {
        let (s, err, _) = pedir_como(
            &app,
            Some(&e.admin),
            Method::POST,
            &ruta(&e.empresa),
            Some(cuerpo),
        )
        .await;
        assert_eq!(
            (s, err["error"]["codigo"].as_str()),
            (StatusCode::CONFLICT, Some("ya_existe")),
            "{err}"
        );
    }
    assert_eq!(contar(&pool, &e.empresa, "contactos.contactos").await, 1);
    assert_eq!(
        contar(&pool, &e.empresa, "contactos.contacto_identidades").await,
        2
    );
    // Lo que no se guardó se puede usar después.
    crear(
        &app,
        &e.admin,
        &e.empresa,
        json!({"correo": "nuevo@renaser.pe", "whatsapp_id": "wa-nuevo"}),
    )
    .await;
    // En otra empresa, el mismo teléfono es otro contacto.
    let otra = crear_empresa(&app).await["id"].as_str().unwrap().to_owned();
    let (s, _, _) = pedir(
        &app,
        Method::POST,
        &ruta(&otra),
        Some(json!({"telefono": "+51987654321"})),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED);
}

#[tokio::test]
async fn el_mismo_telefono_a_la_vez_deja_un_solo_contacto() {
    // Aceptación: 015-A2
    // Si un pedido sale con 503, la salida de la prueba dice por qué (issue #70): con la base detenida más de 3 s es lo esperado.
    let _ = tracing_subscriber::fmt()
        .with_max_level(tracing_subscriber::filter::LevelFilter::WARN)
        .with_test_writer()
        .try_init();
    let Some((app, pool)) = app().await else { return };
    let e = equipo(&app).await;
    let mut tareas = tokio::task::JoinSet::new();
    for _ in 0..6 {
        let (app, token, empresa) = (app.clone(), e.admin.clone(), e.empresa.clone());
        tareas.spawn(async move {
            pedir_como(
                &app,
                Some(&token),
                Method::POST,
                &ruta(&empresa),
                Some(json!({"telefono": "+51987654321"})),
            )
            .await
            .0
        });
    }
    let mut estados = Vec::new();
    while let Some(s) = tareas.join_next().await {
        estados.push(s.unwrap());
    }
    assert_eq!(
        estados.iter().filter(|s| **s == StatusCode::CREATED).count(),
        1,
        "{estados:?}"
    );
    assert_eq!(
        estados.iter().filter(|s| **s == StatusCode::CONFLICT).count(),
        5,
        "{estados:?}"
    );
    assert_eq!(contar(&pool, &e.empresa, "contactos.contactos").await, 1);
    assert_eq!(
        contar(&pool, &e.empresa, "contactos.contacto_identidades").await,
        1
    );
}

#[tokio::test]
async fn un_dato_invalido_dice_su_campo_y_un_cuerpo_raro_es_400() {
    // Aceptación: 015-A3
    let Some((app, pool)) = app().await else { return };
    let e = equipo(&app).await;
    let invalidos = [
        (json!({"telefono": "987654321"}), "telefono"),
        (json!({"telefono": "+51 98765"}), "telefono"),
        (json!({"telefono": "+1234567890123456"}), "telefono"),
        (json!({"telefono": "+51abc654321"}), "telefono"),
        (
            json!({"telefono": "'; DROP TABLE contactos.contactos; --"}),
            "telefono",
        ),
        (json!({}), "identidades"),
        (json!({"nombre": "Rosa Quispe"}), "identidades"),
        (json!({"telefono": "+51987654321", "nombre": "R"}), "nombre"),
        (
            json!({"telefono": "+51987654321", "nombre": "Ro\u{7}sa"}),
            "nombre",
        ),
        (
            json!({"telefono": "+51987654321", "correo": "sin-arroba"}),
            "correo",
        ),
        (
            json!({"telefono": "+51987654321", "whatsapp_id": "con espacio"}),
            "whatsapp_id",
        ),
        (
            json!({"telefono": "+51987654321", "tipo_documento": "dni"}),
            "documento",
        ),
        (
            json!({"telefono": "+51987654321", "tipo_documento": "licencia", "numero_documento": "12345678"}),
            "tipo_documento",
        ),
        (
            json!({"telefono": "+51987654321", "tipo_documento": "dni", "numero_documento": "1"}),
            "numero_documento",
        ),
    ];
    for (cuerpo, campo) in invalidos {
        let (s, err, _) = pedir_como(
            &app,
            Some(&e.admin),
            Method::POST,
            &ruta(&e.empresa),
            Some(cuerpo.clone()),
        )
        .await;
        assert_eq!(
            (s, err["error"]["campo"].as_str()),
            (StatusCode::UNPROCESSABLE_ENTITY, Some(campo)),
            "{cuerpo}"
        );
    }
    for cuerpo in [
        json!({"telefono": 987654321}),
        json!({"telefono": "+51987654321", "propietario_id": null}),
        json!({"telefono": ["+51987654321"]}),
    ] {
        let (s, _, _) = pedir_como(
            &app,
            Some(&e.admin),
            Method::POST,
            &ruta(&e.empresa),
            Some(cuerpo.clone()),
        )
        .await;
        assert_eq!(s, StatusCode::BAD_REQUEST, "{cuerpo}");
    }
    assert_eq!(contar(&pool, &e.empresa, "contactos.contactos").await, 0);
    // Texto con comillas y unicode vale como texto.
    let c = crear(
        &app,
        &e.admin,
        &e.empresa,
        json!({"telefono": "+51987654321", "nombre": "O'Brien \"Ñandú\" 🙂"}),
    )
    .await;
    assert_eq!(c["nombre"], "O'Brien \"Ñandú\" 🙂");
}

#[tokio::test]
async fn el_documento_se_valida_por_su_tipo_y_no_se_repite_en_la_empresa() {
    // Aceptación: 015-A21
    let Some((app, pool)) = app().await else { return };
    let e = equipo(&app).await;
    let crear_con = |n: u32, tipo: &'static str, numero: &'static str| {
        let (app, token, empresa) = (app.clone(), e.admin.clone(), e.empresa.clone());
        async move {
            pedir_como(
                &app,
                Some(&token),
                Method::POST,
                &ruta(&empresa),
                Some(json!({"telefono": telefono(n), "tipo_documento": tipo, "numero_documento": numero})),
            )
            .await
        }
    };
    // Lo válido de cada tipo se acepta y el número sale en mayúsculas.
    for (n, tipo, numero, guardado) in [
        (1, "dni", "01234567", "01234567"),
        (2, "ruc", "20123456789", "20123456789"),
        (3, "ce", "a12345678", "A12345678"),
        (4, "pasaporte", "ab1234", "AB1234"),
    ] {
        let (s, c, _) = crear_con(n, tipo, numero).await;
        assert_eq!(s, StatusCode::CREATED, "{tipo} {numero}: {c}");
        assert_eq!(
            (c["tipo_documento"].as_str(), c["numero_documento"].as_str()),
            (Some(tipo), Some(guardado))
        );
    }
    // Lo que no cumple la regla de su tipo es 422 con su campo y no deja nada.
    let antes = contar(&pool, &e.empresa, "contactos.contactos").await;
    for (tipo, numero) in [
        ("dni", "1234567"),
        ("dni", "123456789"),
        ("dni", "1234567A"),
        ("ruc", "2012345678"),
        ("ruc", "201234567890"),
        ("ce", "12345678"),
        ("ce", "1234567890123"),
        ("pasaporte", "AB123"),
        ("pasaporte", "AB12345678901"),
        ("pasaporte", "AB-1234"),
    ] {
        let (s, err, _) = crear_con(9, tipo, numero).await;
        assert_eq!(
            (s, err["error"]["campo"].as_str()),
            (StatusCode::UNPROCESSABLE_ENTITY, Some("numero_documento")),
            "{tipo} {numero}"
        );
    }
    let (s, err, _) = crear_con(9, "licencia", "12345678").await;
    assert_eq!(
        (s, err["error"]["campo"].as_str()),
        (StatusCode::UNPROCESSABLE_ENTITY, Some("tipo_documento"))
    );
    assert_eq!(contar(&pool, &e.empresa, "contactos.contactos").await, antes);
    // El mismo documento (aunque el número venga en minúsculas) no se repite en la empresa; en otra empresa sí.
    let (s, err, _) = crear_con(9, "ce", "A12345678").await;
    assert_eq!(
        (s, err["error"]["codigo"].as_str()),
        (StatusCode::CONFLICT, Some("ya_existe"))
    );
    let otra = crear_empresa(&app).await["id"].as_str().unwrap().to_owned();
    let (s, _, _) = pedir(
        &app,
        Method::POST,
        &ruta(&otra),
        Some(json!({"telefono": telefono(1), "tipo_documento": "ce", "numero_documento": "A12345678"})),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED);
}

#[tokio::test]
async fn la_lista_pagina_por_cursor_sin_repetir_ni_saltar() {
    // Aceptación: 015-A4
    let Some((app, _)) = app().await else { return };
    let e = equipo(&app).await;
    let mut ids = Vec::new();
    for n in 1..=5 {
        ids.push(
            crear(&app, &e.admin, &e.empresa, json!({"telefono": telefono(n)})).await["id"]
                .as_str()
                .unwrap()
                .to_owned(),
        );
    }
    let mut vistos = Vec::new();
    let mut tamanos = Vec::new();
    let mut ruta_pagina = format!("{}?limite=2", ruta(&e.empresa));
    loop {
        let (s, p, _) = pedir_como(&app, Some(&e.gerencia), Method::GET, &ruta_pagina, None).await;
        assert_eq!(s, StatusCode::OK, "{p}");
        let datos = p["datos"].as_array().unwrap();
        tamanos.push(datos.len());
        vistos.extend(datos.iter().map(|c| c["id"].as_str().unwrap().to_owned()));
        match p["siguiente"].as_str() {
            Some(c) => ruta_pagina = format!("{}?limite=2&despues={c}", ruta(&e.empresa)),
            None => break,
        }
    }
    assert_eq!(tamanos, vec![2, 2, 1]);
    assert_eq!(vistos, ids);
    // El renglón trae lo justo para una lista.
    let (_, p, _) = pedir_como(
        &app,
        Some(&e.gerencia),
        Method::GET,
        &format!("{}?limite=1", ruta(&e.empresa)),
        None,
    )
    .await;
    assert_eq!(p["datos"][0]["telefono"], telefono(1));
    // Un cursor o un límite mal escritos son 400.
    for mala in ["?despues=nada", "?limite=-1", "?limite=abc", "?otro=1"] {
        let (s, _, _) = pedir_como(
            &app,
            Some(&e.gerencia),
            Method::GET,
            &format!("{}{mala}", ruta(&e.empresa)),
            None,
        )
        .await;
        assert_eq!(s, StatusCode::BAD_REQUEST, "{mala}");
    }
}

#[tokio::test]
async fn la_busqueda_encuentra_por_nombre_o_digitos_y_los_caracteres_especiales_son_texto() {
    // Aceptación: 015-A5
    let Some((app, _)) = app().await else { return };
    let e = equipo(&app).await;
    let rosa = crear(
        &app,
        &e.admin,
        &e.empresa,
        json!({"nombre": "Rosa Quispe", "telefono": "+51911111111"}),
    )
    .await;
    let luis = crear(
        &app,
        &e.admin,
        &e.empresa,
        json!({"nombre": "100% Luis_Paredes", "telefono": "+51987654321"}),
    )
    .await;
    let comillas = crear(
        &app,
        &e.admin,
        &e.empresa,
        json!({"nombre": "O'Brien", "telefono": "+51922222222"}),
    )
    .await;
    let buscar = |q: String| {
        let (app, token, empresa) = (app.clone(), e.gerencia.clone(), e.empresa.clone());
        async move {
            let ruta = format!("{}?q={}", ruta(&empresa), urlencoding(&q));
            let (s, p, _) = pedir_como(&app, Some(&token), Method::GET, &ruta, None).await;
            assert_eq!(s, StatusCode::OK, "{q}: {p}");
            p["datos"]
                .as_array()
                .unwrap()
                .iter()
                .map(|c| c["id"].clone())
                .collect::<Vec<_>>()
        }
    };
    assert_eq!(buscar("ROSA".into()).await, vec![rosa["id"].clone()]);
    assert_eq!(buscar("98765".into()).await, vec![luis["id"].clone()]);
    assert_eq!(buscar("+51 9876".into()).await, vec![luis["id"].clone()]);
    assert_eq!(buscar("zzz".into()).await, Vec::<Value>::new());
    // `%` y `_` no son comodines: solo encuentran el nombre que de verdad los trae.
    assert_eq!(buscar("100%".into()).await, vec![luis["id"].clone()]);
    assert_eq!(buscar("%".into()).await, vec![luis["id"].clone()]);
    assert_eq!(buscar("_".into()).await, vec![luis["id"].clone()]);
    assert_eq!(buscar("R_sa".into()).await, Vec::<Value>::new());
    assert_eq!(buscar("O'Brien".into()).await, vec![comillas["id"].clone()]);
    // SQL hostil: no devuelve todo ni rompe nada.
    for hostil in [
        "' OR '1'='1",
        "'; DROP TABLE contactos.contactos; --",
        "\\",
        "\" OR 1=1 --",
        "%' OR true --",
    ] {
        assert_eq!(buscar(hostil.into()).await, Vec::<Value>::new(), "{hostil}");
    }
    // Las tablas siguen ahí.
    assert_eq!(buscar(String::new()).await.len(), 3);
    // Un texto de más de 100 caracteres es 422 con su campo; con caracteres de control, también.
    for malo in ["a".repeat(101), "a\u{7}b".into()] {
        let ruta = format!("{}?q={}", ruta(&e.empresa), urlencoding(&malo));
        let (s, err, _) = pedir_como(&app, Some(&e.gerencia), Method::GET, &ruta, None).await;
        assert_eq!(
            (s, err["error"]["campo"].as_str()),
            (StatusCode::UNPROCESSABLE_ENTITY, Some("q"))
        );
    }
}

/// Codifica un texto para ponerlo en la URL (porcentaje): lo justo para estas pruebas, sin un crate nuevo.
fn urlencoding(texto: &str) -> String {
    texto
        .bytes()
        .map(|b| match b {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => char::from(b).to_string(),
            otro => format!("%{otro:02X}"),
        })
        .collect()
}

#[tokio::test]
async fn ver_trae_las_identidades_y_solo_el_consentimiento_vigente_de_cada_par() {
    // Aceptación: 015-A6
    let Some((app, _)) = app().await else { return };
    let e = equipo(&app).await;
    let c = crear(
        &app,
        &e.admin,
        &e.empresa,
        json!({"telefono": telefono(1), "whatsapp_id": "wa-1"}),
    )
    .await;
    let id = c["id"].as_str().unwrap();
    let ruta_consentimiento = format!("{}/consentimiento", ruta_de(&e.empresa, id));
    for (f, ca, o) in [
        ("promociones", "whatsapp", true),
        ("promociones", "whatsapp", false),
        ("recordatorios", "email", true),
    ] {
        let (s, k, _) = pedir_como(
            &app,
            Some(&e.admin),
            Method::POST,
            &ruta_consentimiento,
            Some(json!({"finalidad": f, "canal": ca, "otorgado": o, "fuente": "manual"})),
        )
        .await;
        assert_eq!(s, StatusCode::CREATED, "{k}");
        assert_eq!(k["otorgado"], o);
    }
    let (s, v, _) = pedir_como(
        &app,
        Some(&e.marketing),
        Method::GET,
        &ruta_de(&e.empresa, id),
        None,
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(v["identidades"].as_array().unwrap().len(), 2);
    let vigentes: Vec<(&str, &str, bool)> = v["consentimientos"]
        .as_array()
        .unwrap()
        .iter()
        .map(|k| {
            (
                k["finalidad"].as_str().unwrap(),
                k["canal"].as_str().unwrap(),
                k["otorgado"].as_bool().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        vigentes,
        vec![
            ("promociones", "whatsapp", false),
            ("recordatorios", "email", true)
        ]
    );
}

#[tokio::test]
async fn editar_exige_la_version_y_distingue_quitar_de_no_mandar() {
    // Aceptación: 015-A7
    let Some((app, _)) = app().await else { return };
    let e = equipo(&app).await;
    let c = crear(
        &app,
        &e.admin,
        &e.empresa,
        json!({"telefono": telefono(1), "nombre": "Rosa Quispe"}),
    )
    .await;
    let r = ruta_de(&e.empresa, c["id"].as_str().unwrap());
    let patch = |cuerpo: Value| {
        let (app, token, r) = (app.clone(), e.coordinacion.clone(), r.clone());
        async move { pedir_como(&app, Some(&token), Method::PATCH, &r, Some(cuerpo)).await }
    };
    let (s, v, _) =
        patch(json!({"version": 1, "tipo_documento": "ce", "numero_documento": "a12345678"})).await;
    assert_eq!(
        (
            s,
            v["version"].clone(),
            v["nombre"].clone(),
            v["numero_documento"].clone()
        ),
        (StatusCode::OK, json!(2), json!("Rosa Quispe"), json!("A12345678")),
        "{v}"
    );
    assert_eq!(v["tipo_documento"], "ce");
    let (s, err, _) = patch(json!({"version": 1, "nombre": "Otro Nombre"})).await;
    assert_eq!(
        (s, err["error"]["codigo"].as_str()),
        (StatusCode::CONFLICT, Some("conflicto_version"))
    );
    let (s, v, _) = patch(json!({"version": 2, "nombre": null})).await;
    assert_eq!(
        (s, v["version"].clone(), v["nombre"].clone()),
        (StatusCode::OK, json!(3), Value::Null)
    );
    assert_eq!(
        v["numero_documento"], "A12345678",
        "no mandar el documento lo deja igual"
    );
    let (s, v, _) = patch(json!({"version": 3, "tipo_documento": null, "numero_documento": null})).await;
    assert_eq!((s, v["tipo_documento"].clone()), (StatusCode::OK, Value::Null));
    // Un documento sin número, un patch vacío y un campo desconocido.
    let (s, err, _) = patch(json!({"version": 4, "tipo_documento": "dni"})).await;
    assert_eq!(
        (s, err["error"]["campo"].as_str()),
        (StatusCode::UNPROCESSABLE_ENTITY, Some("documento"))
    );
    let (s, err, _) = patch(json!({"version": 4})).await;
    assert_eq!(
        (s, err["error"]["campo"].as_str()),
        (StatusCode::UNPROCESSABLE_ENTITY, Some("cambios"))
    );
    let (s, _, _) = patch(json!({"version": 4, "telefono": "+51911111111"})).await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    let (s, _, _) = patch(json!({"nombre": "Sin versión"})).await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    // Un contacto que no existe.
    let (s, err, _) = pedir_como(
        &app,
        Some(&e.coordinacion),
        Method::PATCH,
        &ruta_de(&e.empresa, &Uuid::new_v4().to_string()),
        Some(json!({"version": 1, "nombre": null})),
    )
    .await;
    assert_eq!(
        (s, err["error"]["codigo"].as_str()),
        (StatusCode::NOT_FOUND, Some("no_existe"))
    );
}

#[tokio::test]
async fn dos_ediciones_a_la_vez_con_la_misma_version_una_gana_y_la_otra_es_conflicto() {
    // Aceptación: 015-A7
    let Some((app, _)) = app().await else { return };
    let e = equipo(&app).await;
    let c = crear(&app, &e.admin, &e.empresa, json!({"telefono": telefono(1)})).await;
    let r = ruta_de(&e.empresa, c["id"].as_str().unwrap());
    let mut tareas = tokio::task::JoinSet::new();
    for nombre in ["Primera Edición", "Segunda Edición", "Tercera Edición"] {
        let (app, token, r) = (app.clone(), e.admin.clone(), r.clone());
        tareas.spawn(async move {
            pedir_como(
                &app,
                Some(&token),
                Method::PATCH,
                &r,
                Some(json!({"version": 1, "nombre": nombre})),
            )
            .await
            .0
        });
    }
    let mut estados = Vec::new();
    while let Some(s) = tareas.join_next().await {
        estados.push(s.unwrap());
    }
    assert_eq!(
        estados.iter().filter(|s| **s == StatusCode::OK).count(),
        1,
        "{estados:?}"
    );
    assert_eq!(
        estados.iter().filter(|s| **s == StatusCode::CONFLICT).count(),
        2,
        "{estados:?}"
    );
    let (_, v, _) = pedir_como(&app, Some(&e.admin), Method::GET, &r, None).await;
    assert_eq!(v["version"], 2);
}

#[tokio::test]
async fn el_consentimiento_es_un_historial_y_nada_lo_cambia() {
    // Aceptación: 015-A8
    let Some((app, pool)) = app().await else { return };
    let e = equipo(&app).await;
    let c = crear(&app, &e.admin, &e.empresa, json!({"telefono": telefono(1)})).await;
    let id = c["id"].as_str().unwrap();
    let ruta_c = format!("{}/consentimiento", ruta_de(&e.empresa, id));
    let cuerpo = |otorgado: bool| json!({"finalidad": "promociones", "canal": "whatsapp", "otorgado": otorgado, "fuente": "formulario web"});
    let (s, acepta, _) = pedir_como(&app, Some(&e.atencion), Method::POST, &ruta_c, Some(cuerpo(true))).await;
    assert_eq!(s, StatusCode::CREATED);
    let (s, retira, _) = pedir_como(
        &app,
        Some(&e.atencion),
        Method::POST,
        &ruta_c,
        Some(cuerpo(false)),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED);
    assert!(retira["registrado_en"].as_str().unwrap() > acepta["registrado_en"].as_str().unwrap());
    assert_eq!(contar(&pool, &e.empresa, "contactos.consentimientos").await, 2);
    // La fila de la aceptación sigue intacta.
    let mut tx = transaccion_de(&pool, EmpresaId::desde(uuid(&e.empresa)))
        .await
        .unwrap();
    let filas: Vec<(bool, String)> =
        sqlx::query_as("SELECT otorgado, fuente FROM contactos.consentimientos ORDER BY registrado_en, id")
            .fetch_all(&mut *tx)
            .await
            .unwrap();
    tx.rollback().await.unwrap();
    assert_eq!(
        filas,
        vec![
            (true, "formulario web".to_owned()),
            (false, "formulario web".to_owned())
        ]
    );
    let (_, v, _) = pedir_como(&app, Some(&e.admin), Method::GET, &ruta_de(&e.empresa, id), None).await;
    assert_eq!(v["consentimientos"].as_array().unwrap().len(), 1);
    assert_eq!(v["consentimientos"][0]["otorgado"], false);
    // Fuera de las listas es 422; un contacto que no existe, 404; y nada de eso agrega filas.
    for (cuerpo, campo) in [
        (
            json!({"finalidad": "ofertas", "canal": "whatsapp", "otorgado": true, "fuente": "x"}),
            "finalidad",
        ),
        (
            json!({"finalidad": "promociones", "canal": "sms", "otorgado": true, "fuente": "x"}),
            "canal",
        ),
        (
            json!({"finalidad": "promociones", "canal": "email", "otorgado": true, "fuente": ""}),
            "fuente",
        ),
        (
            json!({"finalidad": "promociones", "canal": "email", "otorgado": true, "fuente": "x".repeat(61)}),
            "fuente",
        ),
    ] {
        let (s, err, _) = pedir_como(&app, Some(&e.admin), Method::POST, &ruta_c, Some(cuerpo)).await;
        assert_eq!(
            (s, err["error"]["campo"].as_str()),
            (StatusCode::UNPROCESSABLE_ENTITY, Some(campo))
        );
    }
    let inexistente = format!(
        "{}/consentimiento",
        ruta_de(&e.empresa, &Uuid::new_v4().to_string())
    );
    let (s, _, _) = pedir_como(
        &app,
        Some(&e.admin),
        Method::POST,
        &inexistente,
        Some(cuerpo(true)),
    )
    .await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    // `registrado_en` no lo manda quien pide.
    let (s, _, _) = pedir_como(
        &app,
        Some(&e.admin),
        Method::POST,
        &ruta_c,
        Some(json!({"finalidad": "promociones", "canal": "email", "otorgado": true, "fuente": "x", "registrado_en": "2020-01-01T00:00:00Z"})),
    )
    .await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    assert_eq!(contar(&pool, &e.empresa, "contactos.consentimientos").await, 2);
}

// ---------------------------------------------------------------------------------------------------------------------
// Seguridad: permisos, sesión y lo ajeno.

#[tokio::test]
async fn cada_rol_base_puede_lo_que_su_permiso_le_da() {
    // Aceptación: 015-A9
    let Some((app, pool)) = app().await else { return };
    let e = equipo(&app).await;
    let base = crear(&app, &e.admin, &e.empresa, json!({"telefono": telefono(1)})).await;
    let id = base["id"].as_str().unwrap().to_owned();
    // Todos ven.
    for token in [&e.admin, &e.gerencia, &e.marketing, &e.coordinacion, &e.atencion] {
        let (s, _, _) = pedir_como(&app, Some(token), Method::GET, &ruta(&e.empresa), None).await;
        assert_eq!(s, StatusCode::OK);
        let (s, _, _) = pedir_como(&app, Some(token), Method::GET, &ruta_de(&e.empresa, &id), None).await;
        assert_eq!(s, StatusCode::OK);
    }
    // Gerencia y Marketing no escriben: 403 en las tres rutas y no queda nada.
    let antes = (
        contar(&pool, &e.empresa, "contactos.contactos").await,
        contar(&pool, &e.empresa, "contactos.auditoria").await,
    );
    for token in [&e.gerencia, &e.marketing] {
        let intentos = [
            (Method::POST, ruta(&e.empresa), json!({"telefono": telefono(2)})),
            (
                Method::PATCH,
                ruta_de(&e.empresa, &id),
                json!({"version": 1, "nombre": null}),
            ),
            (
                Method::POST,
                format!("{}/consentimiento", ruta_de(&e.empresa, &id)),
                json!({"finalidad": "promociones", "canal": "email", "otorgado": true, "fuente": "x"}),
            ),
            (
                Method::POST,
                format!("{}/identidades", ruta_de(&e.empresa, &id)),
                json!({"version": 1, "tipo": "telefono", "valor": telefono(8)}),
            ),
            (
                Method::DELETE,
                format!(
                    "{}/identidades/{}?version=1",
                    ruta_de(&e.empresa, &id),
                    Uuid::new_v4()
                ),
                json!({}),
            ),
        ];
        for (metodo, r, cuerpo) in intentos {
            let (s, err, _) = pedir_como(&app, Some(token), metodo.clone(), &r, Some(cuerpo)).await;
            assert_eq!(
                (s, err["error"]["codigo"].as_str()),
                (StatusCode::FORBIDDEN, Some("sin_permiso")),
                "{metodo} {r}"
            );
        }
    }
    // Un 403 no revela el 422: aunque el cuerpo sea inválido, sin permiso es 403.
    let (s, _, _) = pedir_como(
        &app,
        Some(&e.gerencia),
        Method::POST,
        &ruta(&e.empresa),
        Some(json!({})),
    )
    .await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    let despues = (
        contar(&pool, &e.empresa, "contactos.contactos").await,
        contar(&pool, &e.empresa, "contactos.auditoria").await,
    );
    assert_eq!(antes, despues);
    // Atención al cliente, Coordinación y el Administrador sí escriben.
    for (n, token) in [(3, &e.atencion), (4, &e.coordinacion), (5, &e.admin)] {
        let c = crear(&app, token, &e.empresa, json!({"telefono": telefono(n)})).await;
        let r = ruta_de(&e.empresa, c["id"].as_str().unwrap());
        let (s, _, _) = pedir_como(
            &app,
            Some(token),
            Method::PATCH,
            &r,
            Some(json!({"version": 1, "nombre": "Con Nombre"})),
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        let (s, _, _) = pedir_como(
            &app,
            Some(token),
            Method::POST,
            &format!("{r}/consentimiento"),
            Some(json!({"finalidad": "recordatorios", "canal": "llamada", "otorgado": true, "fuente": "x"})),
        )
        .await;
        assert_eq!(s, StatusCode::CREATED);
    }
}

#[tokio::test]
async fn quitarle_contactos_ver_a_un_rol_le_corta_la_lectura_en_el_siguiente_pedido() {
    // Aceptación: 015-A9
    let Some((app, _)) = app().await else { return };
    let e = equipo(&app).await;
    let (_, roles, _) = pedir_como(
        &app,
        Some(&e.admin),
        Method::GET,
        &format!("/v1/empresas/{}/roles", e.empresa),
        None,
    )
    .await;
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
    let (s, p, _) = pedir_como(&app, Some(&e.admin), Method::GET, &ruta_permisos, None).await;
    assert_eq!(s, StatusCode::OK);
    assert!(
        p["permisos"]
            .as_array()
            .unwrap()
            .contains(&json!("contactos:ver"))
    );
    let (s, _, _) = pedir_como(
        &app,
        Some(&e.admin),
        Method::PUT,
        &ruta_permisos,
        Some(json!({"version": p["version"], "permisos": ["personas:ver"]})),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let (s, err, _) = pedir_como(&app, Some(&e.gerencia), Method::GET, &ruta(&e.empresa), None).await;
    assert_eq!(
        (s, err["error"]["codigo"].as_str()),
        (StatusCode::FORBIDDEN, Some("sin_permiso"))
    );
    // El catálogo trae los dos permisos nuevos.
    let (_, cat, _) = pedir_como(&app, Some(&e.admin), Method::GET, "/v1/permisos", None).await;
    let codigos: Vec<&str> = cat
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["codigo"].as_str().unwrap())
        .collect();
    assert!(
        codigos.contains(&"contactos:ver") && codigos.contains(&"contactos:manejar"),
        "{codigos:?}"
    );
}

#[tokio::test]
async fn sin_sesion_es_401_y_lo_ajeno_es_404_en_todas_las_rutas() {
    // Aceptación: 015-A10
    let Some((app, _)) = app().await else { return };
    let a = equipo(&app).await;
    let b = equipo(&app).await;
    let de_b = crear(&app, &b.admin, &b.empresa, json!({"telefono": telefono(1)})).await;
    let id_b = de_b["id"].as_str().unwrap().to_owned();
    let id_a = crear(&app, &a.admin, &a.empresa, json!({"telefono": telefono(1)})).await["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let consentimiento =
        json!({"finalidad": "promociones", "canal": "email", "otorgado": true, "fuente": "x"});
    let todas = |empresa: &str, contacto: &str| {
        [
            (Method::GET, ruta(empresa), None),
            (Method::GET, ruta_de(empresa, contacto), None),
            (
                Method::POST,
                ruta(empresa),
                Some(json!({"telefono": telefono(9)})),
            ),
            (
                Method::PATCH,
                ruta_de(empresa, contacto),
                Some(json!({"version": 1, "nombre": null})),
            ),
            (
                Method::POST,
                format!("{}/consentimiento", ruta_de(empresa, contacto)),
                Some(consentimiento.clone()),
            ),
            (
                Method::POST,
                format!("{}/identidades", ruta_de(empresa, contacto)),
                Some(json!({"version": 1, "tipo": "telefono", "valor": telefono(7)})),
            ),
            (
                Method::DELETE,
                format!(
                    "{}/identidades/{}?version=1",
                    ruta_de(empresa, contacto),
                    Uuid::new_v4()
                ),
                None,
            ),
        ]
    };
    // Sin token o con uno inválido: 401.
    for token in [None, Some("token-falso"), Some("roto")] {
        for (metodo, r, cuerpo) in todas(&a.empresa, &id_a) {
            let (s, err, _) = pedir_como(&app, token, metodo.clone(), &r, cuerpo).await;
            let esperado = if token == Some("roto") {
                StatusCode::SERVICE_UNAVAILABLE
            } else {
                StatusCode::UNAUTHORIZED
            };
            assert_eq!(s, esperado, "{token:?} {metodo} {r}: {err}");
        }
    }
    // Alguien de A pide la empresa B: 404 en todas, también admin de A (no es miembro de B).
    for (metodo, r, cuerpo) in todas(&b.empresa, &id_b) {
        let (s, err, _) = pedir_como(&app, Some(&a.admin), metodo.clone(), &r, cuerpo).await;
        assert_eq!(
            (s, err["error"]["codigo"].as_str()),
            (StatusCode::NOT_FOUND, Some("no_existe")),
            "{metodo} {r}"
        );
    }
    // Un contacto de B con la ruta de A: 404 (no existe en A), sin filtrar que existe en otra empresa.
    let (s, err, _) = pedir_como(
        &app,
        Some(&a.admin),
        Method::GET,
        &ruta_de(&a.empresa, &id_b),
        None,
    )
    .await;
    assert_eq!(
        (s, err["error"]["codigo"].as_str()),
        (StatusCode::NOT_FOUND, Some("no_existe"))
    );
    let (s, _, _) = pedir_como(
        &app,
        Some(&a.admin),
        Method::PATCH,
        &ruta_de(&a.empresa, &id_b),
        Some(json!({"version": 1, "nombre": "Intruso"})),
    )
    .await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    let (s, _, _) = pedir_como(
        &app,
        Some(&a.admin),
        Method::POST,
        &format!("{}/consentimiento", ruta_de(&a.empresa, &id_b)),
        Some(consentimiento),
    )
    .await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    // Lo de B no cambió y no aparece en la lista de A.
    let (_, visto, _) = pedir_como(
        &app,
        Some(&b.admin),
        Method::GET,
        &ruta_de(&b.empresa, &id_b),
        None,
    )
    .await;
    assert_eq!(
        (
            visto["version"].clone(),
            visto["nombre"].clone(),
            visto["consentimientos"].clone()
        ),
        (json!(1), Value::Null, json!([]))
    );
    let (_, lista, _) = pedir_como(&app, Some(&a.admin), Method::GET, &ruta(&a.empresa), None).await;
    let ids: Vec<&str> = lista["datos"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["id"].as_str().unwrap())
        .collect();
    assert_eq!(ids, vec![id_a.as_str()]);
    // Los ids mal escritos son 400.
    let (s, _, _) = pedir_como(
        &app,
        Some(&a.admin),
        Method::GET,
        &format!("{}/no-es-uuid", ruta(&a.empresa)),
        None,
    )
    .await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn una_empresa_suspendida_no_admite_cambios() {
    // Aceptación: 015-A11
    let Some((app, pool)) = app().await else { return };
    let e = equipo(&app).await;
    let c = crear(&app, &e.admin, &e.empresa, json!({"telefono": telefono(1)})).await;
    let (s, _, _) = pedir(
        &app,
        Method::POST,
        &format!("/v1/empresas/{}/suspender", e.empresa),
        None,
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    // Un miembro ya no ve la empresa suspendida (404); admin-plataforma la lee, pero no la cambia (409).
    let (s, _, _) = pedir_como(&app, Some(&e.admin), Method::GET, &ruta(&e.empresa), None).await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    let (s, lista, _) = pedir(&app, Method::GET, &ruta(&e.empresa), None).await;
    assert_eq!((s, lista["datos"].as_array().unwrap().len()), (StatusCode::OK, 1));
    let (s, err, _) = pedir(
        &app,
        Method::POST,
        &ruta(&e.empresa),
        Some(json!({"telefono": telefono(2)})),
    )
    .await;
    assert_eq!(
        (s, err["error"]["codigo"].as_str()),
        (StatusCode::CONFLICT, Some("empresa_suspendida"))
    );
    let (s, err, _) = pedir(
        &app,
        Method::PATCH,
        &ruta_de(&e.empresa, c["id"].as_str().unwrap()),
        Some(json!({"version": 1, "nombre": null})),
    )
    .await;
    assert_eq!(
        (s, err["error"]["codigo"].as_str()),
        (StatusCode::CONFLICT, Some("empresa_suspendida"))
    );
    assert_eq!(contar(&pool, &e.empresa, "contactos.contactos").await, 1);
}

// ---------------------------------------------------------------------------------------------------------------------
// Identidades editables (015-R17).

/// Las rutas de las identidades de un contacto.
fn ruta_identidades(empresa: &str, contacto: &str) -> String {
    format!("{}/identidades", ruta_de(empresa, contacto))
}

/// Agrega una identidad como el token dado y devuelve estado y cuerpo.
async fn agregar_identidad(
    app: &Router,
    token: &str,
    e: &Equipo,
    contacto: &str,
    cuerpo: Value,
) -> (StatusCode, Value) {
    let (s, c, _) = pedir_como(
        app,
        Some(token),
        Method::POST,
        &ruta_identidades(&e.empresa, contacto),
        Some(cuerpo),
    )
    .await;
    (s, c)
}

/// Quita una identidad como el token dado y devuelve estado y cuerpo.
async fn quitar_identidad(
    app: &Router,
    token: &str,
    e: &Equipo,
    contacto: &str,
    identidad: &str,
    version: i64,
) -> (StatusCode, Value) {
    let r = format!(
        "{}/{identidad}?version={version}",
        ruta_identidades(&e.empresa, contacto)
    );
    let (s, c, _) = pedir_como(app, Some(token), Method::DELETE, &r, None).await;
    (s, c)
}

/// (tipo, valor, principal) de cada identidad de la respuesta, en su orden.
fn resumen_identidades(c: &Value) -> Vec<(String, String, bool)> {
    c["identidades"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| {
            (
                i["tipo"].as_str().unwrap().to_owned(),
                i["valor"].as_str().unwrap().to_owned(),
                i["es_principal"].as_bool().unwrap(),
            )
        })
        .collect()
}

#[tokio::test]
async fn se_agregan_identidades_con_la_version_y_solo_la_primera_de_cada_tipo_es_principal() {
    // Aceptación: 015-A22
    let Some((app, _)) = app().await else { return };
    let e = equipo(&app).await;
    let c = crear(&app, &e.atencion, &e.empresa, json!({"telefono": "+51987654321"})).await;
    let id = c["id"].as_str().unwrap().to_owned();
    let (s, c) = agregar_identidad(
        &app,
        &e.atencion,
        &e,
        &id,
        json!({"version": 1, "tipo": "telefono", "valor": "+51 911-111-111"}),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED, "{c}");
    assert_eq!(c["version"], 2);
    assert_eq!(
        resumen_identidades(&c),
        vec![
            ("telefono".into(), "+51987654321".into(), true),
            ("telefono".into(), "+51911111111".into(), false)
        ]
    );
    let (s, c) = agregar_identidad(
        &app,
        &e.coordinacion,
        &e,
        &id,
        json!({"version": 2, "tipo": "email", "valor": "Rosa@Renaser.pe"}),
    )
    .await;
    assert_eq!((s, c["version"].clone()), (StatusCode::CREATED, json!(3)), "{c}");
    assert_eq!(
        resumen_identidades(&c)[0],
        ("email".into(), "rosa@renaser.pe".into(), true)
    );
    let (_, visto, _) = pedir_como(
        &app,
        Some(&e.gerencia),
        Method::GET,
        &ruta_de(&e.empresa, &id),
        None,
    )
    .await;
    assert_eq!(visto["version"], 3);
    assert_eq!(visto["identidades"].as_array().unwrap().len(), 3);
    // Datos malos: el campo que falla; versión vieja; contacto que no existe; cuerpo raro.
    for (cuerpo, campo) in [
        (
            json!({"version": 3, "tipo": "telefono", "valor": "987654321"}),
            "valor",
        ),
        (
            json!({"version": 3, "tipo": "email", "valor": "sin-arroba"}),
            "valor",
        ),
        (
            json!({"version": 3, "tipo": "whatsapp_id", "valor": "con espacio"}),
            "valor",
        ),
        (
            json!({"version": 3, "tipo": "correo", "valor": "a@renaser.pe"}),
            "tipo",
        ),
    ] {
        let (s, err) = agregar_identidad(&app, &e.atencion, &e, &id, cuerpo.clone()).await;
        assert_eq!(
            (s, err["error"]["campo"].as_str()),
            (StatusCode::UNPROCESSABLE_ENTITY, Some(campo)),
            "{cuerpo}"
        );
    }
    let (s, err) = agregar_identidad(
        &app,
        &e.atencion,
        &e,
        &id,
        json!({"version": 1, "tipo": "whatsapp_id", "valor": "wa-1"}),
    )
    .await;
    assert_eq!(
        (s, err["error"]["codigo"].as_str()),
        (StatusCode::CONFLICT, Some("conflicto_version"))
    );
    let (s, _) = agregar_identidad(
        &app,
        &e.atencion,
        &e,
        &Uuid::new_v4().to_string(),
        json!({"version": 1, "tipo": "whatsapp_id", "valor": "wa-1"}),
    )
    .await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    for cuerpo in [
        json!({"tipo": "telefono", "valor": "+51911111112"}),
        json!({"version": 3, "tipo": "telefono", "valor": "+51911111112", "es_principal": true}),
    ] {
        let (s, _) = agregar_identidad(&app, &e.atencion, &e, &id, cuerpo).await;
        assert_eq!(s, StatusCode::BAD_REQUEST);
    }
    // Nada de lo que falló subió la versión.
    let (_, visto, _) = pedir_como(
        &app,
        Some(&e.gerencia),
        Method::GET,
        &ruta_de(&e.empresa, &id),
        None,
    )
    .await;
    assert_eq!(visto["version"], 3);
}

#[tokio::test]
async fn un_valor_repetido_en_la_empresa_es_409_y_no_sube_la_version() {
    // Aceptación: 015-A23
    let Some((app, pool)) = app().await else { return };
    let e = equipo(&app).await;
    let a = crear(
        &app,
        &e.admin,
        &e.empresa,
        json!({"telefono": "+51987654321", "correo": "a@renaser.pe"}),
    )
    .await;
    let b = crear(&app, &e.admin, &e.empresa, json!({"telefono": "+51911111111"})).await;
    let (id_a, id_b) = (a["id"].as_str().unwrap(), b["id"].as_str().unwrap());
    for (contacto, tipo, valor) in [
        (id_b, "telefono", "+51 987 654 321"),
        (id_b, "email", "A@Renaser.pe"),
        (id_a, "telefono", "+51987654321"),
    ] {
        let (s, err) = agregar_identidad(
            &app,
            &e.admin,
            &e,
            contacto,
            json!({"version": 1, "tipo": tipo, "valor": valor}),
        )
        .await;
        assert_eq!(
            (s, err["error"]["codigo"].as_str()),
            (StatusCode::CONFLICT, Some("ya_existe")),
            "{tipo} {valor}"
        );
    }
    for id in [id_a, id_b] {
        let (_, v, _) = pedir_como(&app, Some(&e.admin), Method::GET, &ruta_de(&e.empresa, id), None).await;
        assert_eq!(v["version"], 1, "un 409 no sube la versión");
    }
    assert_eq!(
        contar(&pool, &e.empresa, "contactos.contacto_identidades").await,
        3
    );
    // En otra empresa el mismo teléfono es otro contacto: se puede.
    let otra = equipo(&app).await;
    let c = crear(
        &app,
        &otra.admin,
        &otra.empresa,
        json!({"telefono": "+51922222222"}),
    )
    .await;
    let (s, _) = agregar_identidad(
        &app,
        &otra.admin,
        &otra,
        c["id"].as_str().unwrap(),
        json!({"version": 1, "tipo": "telefono", "valor": "+51987654321"}),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED);
}

#[tokio::test]
async fn quitar_la_principal_promueve_la_mas_antigua_y_la_ultima_identidad_no_se_quita() {
    // Aceptación: 015-A24
    let Some((app, pool)) = app().await else { return };
    let e = equipo(&app).await;
    let c = crear(&app, &e.admin, &e.empresa, json!({"telefono": "+51987654321"})).await;
    let id = c["id"].as_str().unwrap().to_owned();
    let primera = c["identidades"][0]["id"].as_str().unwrap().to_owned();
    agregar_identidad(
        &app,
        &e.admin,
        &e,
        &id,
        json!({"version": 1, "tipo": "telefono", "valor": "+51911111111"}),
    )
    .await;
    let (_, c) = agregar_identidad(
        &app,
        &e.admin,
        &e,
        &id,
        json!({"version": 2, "tipo": "telefono", "valor": "+51922222222"}),
    )
    .await;
    assert_eq!(c["version"], 3);
    // Se quita la principal: la más antigua de las otras pasa a serlo.
    let (s, c) = quitar_identidad(&app, &e.atencion, &e, &id, &primera, 3).await;
    assert_eq!(s, StatusCode::OK, "{c}");
    assert_eq!(c["version"], 4);
    assert_eq!(
        resumen_identidades(&c),
        vec![
            ("telefono".into(), "+51911111111".into(), true),
            ("telefono".into(), "+51922222222".into(), false)
        ]
    );
    // Versión vieja, identidad que ya no está o de otro contacto, y un id mal escrito.
    let segunda = c["identidades"][1]["id"].as_str().unwrap().to_owned();
    let (s, err) = quitar_identidad(&app, &e.atencion, &e, &id, &segunda, 3).await;
    assert_eq!(
        (s, err["error"]["codigo"].as_str()),
        (StatusCode::CONFLICT, Some("conflicto_version"))
    );
    let (s, err) = quitar_identidad(&app, &e.atencion, &e, &id, &primera, 4).await;
    assert_eq!(
        (s, err["error"]["codigo"].as_str()),
        (StatusCode::NOT_FOUND, Some("no_existe"))
    );
    let otro = crear(&app, &e.admin, &e.empresa, json!({"telefono": "+51933333333"})).await;
    let ajena = otro["identidades"][0]["id"].as_str().unwrap();
    let (s, _) = quitar_identidad(&app, &e.atencion, &e, &id, ajena, 4).await;
    assert_eq!(
        s,
        StatusCode::NOT_FOUND,
        "una identidad de otro contacto no se quita por este"
    );
    let (s, _, _) = pedir_como(
        &app,
        Some(&e.admin),
        Method::DELETE,
        &format!("{}/{segunda}", ruta_identidades(&e.empresa, &id)),
        None,
    )
    .await;
    assert_eq!(s, StatusCode::BAD_REQUEST, "sin versión");
    // Se quita la otra y la última ya no se puede quitar: 422 y la versión no sube.
    let (s, c) = quitar_identidad(&app, &e.atencion, &e, &id, &segunda, 4).await;
    assert_eq!((s, c["version"].clone()), (StatusCode::OK, json!(5)));
    let ultima = c["identidades"][0]["id"].as_str().unwrap().to_owned();
    let (s, err) = quitar_identidad(&app, &e.atencion, &e, &id, &ultima, 5).await;
    assert_eq!(
        (s, err["error"]["codigo"].as_str()),
        (StatusCode::UNPROCESSABLE_ENTITY, Some("ultima_identidad")),
        "{err}"
    );
    let (_, visto, _) = pedir_como(&app, Some(&e.admin), Method::GET, &ruta_de(&e.empresa, &id), None).await;
    assert_eq!(
        (
            visto["version"].clone(),
            visto["identidades"].as_array().unwrap().len()
        ),
        (json!(5), 1)
    );
    // La principal de un tipo que se quita no promueve la de otro tipo.
    let (_, c) = agregar_identidad(
        &app,
        &e.admin,
        &e,
        &id,
        json!({"version": 5, "tipo": "email", "valor": "a@renaser.pe"}),
    )
    .await;
    let telefono = c["identidades"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["tipo"] == "telefono")
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let (s, c) = quitar_identidad(&app, &e.admin, &e, &id, &telefono, 6).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(
        resumen_identidades(&c),
        vec![("email".into(), "a@renaser.pe".into(), true)]
    );
    // En la base quedan exactamente las de los dos contactos.
    assert_eq!(
        contar(&pool, &e.empresa, "contactos.contacto_identidades").await,
        2
    );
}

#[tokio::test]
async fn dos_bajas_a_la_vez_nunca_dejan_al_contacto_sin_identidades() {
    // Aceptación: 015-A25
    let Some((app, pool)) = app().await else { return };
    let e = equipo(&app).await;
    let c = crear(
        &app,
        &e.admin,
        &e.empresa,
        json!({"telefono": "+51987654321", "correo": "a@renaser.pe"}),
    )
    .await;
    let id = c["id"].as_str().unwrap().to_owned();
    let ids: Vec<String> = c["identidades"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["id"].as_str().unwrap().to_owned())
        .collect();
    // Con la misma versión: una gana y la otra es conflicto.
    let mut tareas = tokio::task::JoinSet::new();
    for identidad in ids.clone() {
        let (app, token, empresa, id) = (app.clone(), e.admin.clone(), e.empresa.clone(), id.clone());
        tareas.spawn(async move {
            let r = format!("{}/identidades/{identidad}?version=1", ruta_de(&empresa, &id));
            pedir_como(&app, Some(&token), Method::DELETE, &r, None).await.0
        });
    }
    let mut estados = Vec::new();
    while let Some(s) = tareas.join_next().await {
        estados.push(s.unwrap());
    }
    assert_eq!(
        estados.iter().filter(|s| **s == StatusCode::OK).count(),
        1,
        "{estados:?}"
    );
    assert_eq!(
        estados.iter().filter(|s| **s == StatusCode::CONFLICT).count(),
        1,
        "{estados:?}"
    );
    assert_eq!(
        contar(&pool, &e.empresa, "contactos.contacto_identidades").await,
        1
    );
    // Con la versión nueva de cada uno (las dos leídas antes): tampoco quedan en cero.
    let (_, v, _) = pedir_como(&app, Some(&e.admin), Method::GET, &ruta_de(&e.empresa, &id), None).await;
    let (version, resto) = (
        v["version"].as_i64().unwrap(),
        v["identidades"][0]["id"].as_str().unwrap().to_owned(),
    );
    let (s, err) = quitar_identidad(&app, &e.admin, &e, &id, &resto, version).await;
    assert_eq!(
        (s, err["error"]["codigo"].as_str()),
        (StatusCode::UNPROCESSABLE_ENTITY, Some("ultima_identidad"))
    );
}

#[tokio::test]
async fn las_identidades_piden_contactos_manejar_y_cada_cambio_anota_etiquetas_sin_valores() {
    // Aceptación: 015-A22, 015-A20
    let Some((app, pool)) = app().await else { return };
    let e = equipo(&app).await;
    let c = crear(&app, &e.admin, &e.empresa, json!({"telefono": "+51987654321"})).await;
    let id = c["id"].as_str().unwrap().to_owned();
    let primera = c["identidades"][0]["id"].as_str().unwrap().to_owned();
    // Quien solo ve, 403; sin sesión, 401; una empresa ajena, 404 (todas las rutas están en la prueba de 401 y 404).
    for token in [&e.gerencia, &e.marketing] {
        let (s, _) = agregar_identidad(
            &app,
            token,
            &e,
            &id,
            json!({"version": 1, "tipo": "telefono", "valor": "+51911111111"}),
        )
        .await;
        assert_eq!(s, StatusCode::FORBIDDEN);
        let (s, _) = quitar_identidad(&app, token, &e, &id, &primera, 1).await;
        assert_eq!(s, StatusCode::FORBIDDEN);
    }
    assert_eq!(auditoria(&pool, &e.empresa).await.len(), 1);
    let (s, _, pedido_agregar) = pedir_como(
        &app,
        Some(&e.atencion),
        Method::POST,
        &ruta_identidades(&e.empresa, &id),
        Some(json!({"version": 1, "tipo": "telefono", "valor": "+51911111111"})),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED);
    let (s, _) = quitar_identidad(&app, &e.coordinacion, &e, &id, &primera, 2).await;
    assert_eq!(s, StatusCode::OK);
    // Lo que falla no deja fila: repetido, versión vieja y la última.
    agregar_identidad(
        &app,
        &e.admin,
        &e,
        &id,
        json!({"version": 3, "tipo": "telefono", "valor": "+51911111111"}),
    )
    .await;
    agregar_identidad(
        &app,
        &e.admin,
        &e,
        &id,
        json!({"version": 1, "tipo": "telefono", "valor": "+51944444444"}),
    )
    .await;
    let filas = auditoria(&pool, &e.empresa).await;
    let acciones: Vec<&str> = filas.iter().map(|f| f.0.as_str()).collect();
    assert_eq!(acciones, vec!["crear", "agregar_identidad", "quitar_identidad"]);
    assert_eq!(filas[1].4, pedido_agregar);
    assert_eq!((filas[1].1, filas[1].2.as_str()), (Some(uuid(&id)), "equipo"));
    let cambios: Vec<Value> = filas
        .iter()
        .map(|f| serde_json::from_str(f.5.as_deref().unwrap()).unwrap())
        .collect();
    assert_eq!(
        cambios[1],
        json!({"antes": null, "despues": {"tipo": "telefono", "es_principal": false}})
    );
    assert_eq!(
        cambios[2],
        json!({"antes": {"tipo": "telefono", "es_principal": true}, "despues": null})
    );
    let todo = format!("{cambios:?}");
    for dato in ["987654321", "911111111", "+51"] {
        assert!(!todo.contains(dato), "la auditoría no debe llevar {dato}: {todo}");
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// Seguridad en la base: seguridad por fila, privilegios y restricciones, como `crm_app`.

/// Dos empresas con un contacto cada una (con identidad y consentimiento): devuelve (empresa, contacto) de cada una.
async fn dos_empresas_con_contacto(app: &Router) -> [(String, String); 2] {
    let mut v = Vec::new();
    for n in 1..=2 {
        let e = equipo(app).await;
        let c = crear(
            app,
            &e.admin,
            &e.empresa,
            json!({"telefono": telefono(n), "nombre": "Persona Uno"}),
        )
        .await;
        let id = c["id"].as_str().unwrap().to_owned();
        let (s, _, _) = pedir_como(
            app,
            Some(&e.admin),
            Method::POST,
            &format!("{}/consentimiento", ruta_de(&e.empresa, &id)),
            Some(json!({"finalidad": "promociones", "canal": "email", "otorgado": true, "fuente": "x"})),
        )
        .await;
        assert_eq!(s, StatusCode::CREATED);
        v.push((e.empresa, id));
    }
    let b = v.pop().unwrap();
    let a = v.pop().unwrap();
    [a, b]
}

const TABLAS: [&str; 4] = [
    "contactos.contactos",
    "contactos.contacto_identidades",
    "contactos.consentimientos",
    "contactos.auditoria",
];

#[tokio::test]
async fn la_seguridad_por_fila_solo_deja_ver_la_empresa_fijada() {
    // Aceptación: 015-A12
    let Some((app, pool)) = app().await else { return };
    let [(a, id_a), (b, _)] = dos_empresas_con_contacto(&app).await;
    for tabla in TABLAS {
        // Sin empresa fijada, nada.
        let n: i64 = sqlx::query_scalar(sqlx::AssertSqlSafe(format!("SELECT count(*) FROM {tabla}")))
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(n, 0, "{tabla} sin empresa fijada");
        // Con la empresa A fijada, solo filas de A.
        let mut tx = transaccion_de(&pool, EmpresaId::desde(uuid(&a))).await.unwrap();
        let ajenas: i64 = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
            "SELECT count(*) FROM {tabla} WHERE empresa_id <> $1"
        )))
        .bind(uuid(&a))
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        let propias: i64 = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
            "SELECT count(*) FROM {tabla} WHERE empresa_id = $1"
        )))
        .bind(uuid(&a))
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        tx.rollback().await.unwrap();
        assert_eq!((ajenas, propias > 0), (0, true), "{tabla}");
    }
    // Con A fijada, no se puede escribir una fila de B, ni con un `UPDATE` ni con un `INSERT`.
    let mut tx = transaccion_de(&pool, EmpresaId::desde(uuid(&a))).await.unwrap();
    let r = sqlx::query("INSERT INTO contactos.contactos (empresa_id, nombre) VALUES ($1, 'Intruso Uno')")
        .bind(uuid(&b))
        .execute(&mut *tx)
        .await;
    assert_eq!(
        codigo(r).as_deref(),
        Some("42501"),
        "insertar una fila de B con A fijada"
    );
    drop(tx);
    let mut tx = transaccion_de(&pool, EmpresaId::desde(uuid(&a))).await.unwrap();
    let r = sqlx::query("INSERT INTO contactos.consentimientos (empresa_id, contacto_id, finalidad, canal, otorgado, fuente) VALUES ($1, $2, 'promociones', 'email', true, 'x')")
        .bind(uuid(&b))
        .bind(uuid(&id_a))
        .execute(&mut *tx)
        .await;
    assert_eq!(
        codigo(r).as_deref(),
        Some("42501"),
        "consentimiento de B con A fijada"
    );
    drop(tx);
    // Un `UPDATE` sobre filas de B no toca ninguna.
    let mut tx = transaccion_de(&pool, EmpresaId::desde(uuid(&a))).await.unwrap();
    let tocadas = sqlx::query("UPDATE contactos.contactos SET nombre = 'Cambiado Ya' WHERE empresa_id = $1")
        .bind(uuid(&b))
        .execute(&mut *tx)
        .await
        .unwrap()
        .rows_affected();
    tx.rollback().await.unwrap();
    assert_eq!(tocadas, 0);
}

#[tokio::test]
async fn una_clave_foranea_rechaza_el_contacto_de_otra_empresa() {
    // Aceptación: 015-A12
    let Some((app, pool)) = app().await else { return };
    let [(a, id_a), (b, id_b)] = dos_empresas_con_contacto(&app).await;
    // Con A fijada, una identidad y un consentimiento de A que apuntan al contacto de B: la clave foránea compuesta
    // (empresa_id, contacto_id) no lo encuentra.
    let mut tx = transaccion_de(&pool, EmpresaId::desde(uuid(&a))).await.unwrap();
    let r = sqlx::query("INSERT INTO contactos.contacto_identidades (empresa_id, contacto_id, tipo, valor, es_principal) VALUES ($1, $2, 'telefono', '+51900000001', false)")
        .bind(uuid(&a))
        .bind(uuid(&id_b))
        .execute(&mut *tx)
        .await;
    assert_eq!(codigo(r).as_deref(), Some("23503"));
    drop(tx);
    let mut tx = transaccion_de(&pool, EmpresaId::desde(uuid(&a))).await.unwrap();
    let r = sqlx::query("INSERT INTO contactos.consentimientos (empresa_id, contacto_id, finalidad, canal, otorgado, fuente) VALUES ($1, $2, 'promociones', 'email', true, 'x')")
        .bind(uuid(&a))
        .bind(uuid(&id_b))
        .execute(&mut *tx)
        .await;
    assert_eq!(codigo(r).as_deref(), Some("23503"));
    drop(tx);
    // Lo mismo desde B hacia el contacto de A.
    let mut tx = transaccion_de(&pool, EmpresaId::desde(uuid(&b))).await.unwrap();
    let r = sqlx::query("INSERT INTO contactos.contacto_identidades (empresa_id, contacto_id, tipo, valor, es_principal) VALUES ($1, $2, 'email', 'x@renaser.pe', false)")
        .bind(uuid(&b))
        .bind(uuid(&id_a))
        .execute(&mut *tx)
        .await;
    assert_eq!(codigo(r).as_deref(), Some("23503"));
}

#[tokio::test]
async fn crm_app_no_borra_nada_y_solo_actualiza_contactos() {
    // Aceptación: 015-A13
    let Some((app, pool)) = app().await else { return };
    let [(a, _), _] = dos_empresas_con_contacto(&app).await;
    for tabla in TABLAS {
        // Solo las identidades se borran (015-R17): su `DELETE` se prueba aparte, con la seguridad por fila.
        if tabla != "contactos.contacto_identidades" {
            let mut tx = transaccion_de(&pool, EmpresaId::desde(uuid(&a))).await.unwrap();
            let r = sqlx::query(sqlx::AssertSqlSafe(format!("DELETE FROM {tabla}")))
                .execute(&mut *tx)
                .await;
            assert_eq!(codigo(r).as_deref(), Some("42501"), "DELETE en {tabla}");
            drop(tx);
        }
        let mut tx = transaccion_de(&pool, EmpresaId::desde(uuid(&a))).await.unwrap();
        let r = sqlx::query(sqlx::AssertSqlSafe(format!("TRUNCATE {tabla}")))
            .execute(&mut *tx)
            .await;
        assert_eq!(codigo(r).as_deref(), Some("42501"), "TRUNCATE en {tabla}");
    }
    for (tabla, columna) in [
        ("contactos.contacto_identidades", "valor"),
        ("contactos.consentimientos", "otorgado"),
        ("contactos.auditoria", "accion"),
    ] {
        let mut tx = transaccion_de(&pool, EmpresaId::desde(uuid(&a))).await.unwrap();
        let valor = if columna == "otorgado" {
            "NOT otorgado"
        } else {
            columna
        };
        let r = sqlx::query(sqlx::AssertSqlSafe(format!(
            "UPDATE {tabla} SET {columna} = {valor}"
        )))
        .execute(&mut *tx)
        .await;
        assert_eq!(codigo(r).as_deref(), Some("42501"), "UPDATE en {tabla}");
    }
    // `contactos` solo se actualiza en lo que se edita (nombre, documento, versión y fecha de cambio).
    let mut tx = transaccion_de(&pool, EmpresaId::desde(uuid(&a))).await.unwrap();
    let tocadas = sqlx::query(
        "UPDATE contactos.contactos SET nombre = 'Cambiado Ya', tipo_documento = 'dni', numero_documento = '12345678',
             version = version + 1, actualizado_en = now()",
    )
    .execute(&mut *tx)
    .await
    .unwrap()
    .rows_affected();
    tx.rollback().await.unwrap();
    assert_eq!(tocadas, 1);
    // Cualquier otra columna da «permiso denegado»: el id, la empresa y la fecha de creación no se tocan.
    for columna in ["id = uuidv7()", "empresa_id = empresa_id", "creado_en = now()"] {
        let mut tx = transaccion_de(&pool, EmpresaId::desde(uuid(&a))).await.unwrap();
        let r = sqlx::query(sqlx::AssertSqlSafe(format!(
            "UPDATE contactos.contactos SET {columna}"
        )))
        .execute(&mut *tx)
        .await;
        assert_eq!(codigo(r).as_deref(), Some("42501"), "UPDATE de {columna}");
    }
    // `crm_app` no es dueño: no puede apagar la seguridad por fila ni cambiar la estructura.
    for sql in [
        "ALTER TABLE contactos.contactos DISABLE ROW LEVEL SECURITY",
        "ALTER TABLE contactos.contactos NO FORCE ROW LEVEL SECURITY",
        "DROP POLICY por_empresa ON contactos.contactos",
        "ALTER TABLE contactos.contactos ADD COLUMN espia text",
    ] {
        let r = sqlx::query(sqlx::AssertSqlSafe(sql.to_owned()))
            .execute(&pool)
            .await;
        assert!(codigo(r).is_some(), "{sql} no debió poder");
    }
    // Darse permisos no da error (PostgreSQL solo avisa) pero tampoco da nada: quien no es dueño no puede.
    let _ = sqlx::query("GRANT DELETE ON contactos.contactos TO crm_app")
        .execute(&pool)
        .await;
    for (tabla, privilegio, esperado) in [
        ("contactos.contactos", "DELETE", false),
        ("contactos.contacto_identidades", "DELETE", true),
        ("contactos.contacto_identidades", "UPDATE", false),
        ("contactos.consentimientos", "UPDATE", false),
        ("contactos.auditoria", "DELETE", false),
        ("contactos.auditoria", "INSERT", true),
    ] {
        let tiene: bool = sqlx::query_scalar("SELECT has_table_privilege('crm_app', $1, $2)")
            .bind(tabla)
            .bind(privilegio)
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(tiene, esperado, "{privilegio} en {tabla}");
    }
    for (columna, esperado) in [
        ("nombre", true),
        ("tipo_documento", true),
        ("numero_documento", true),
        ("version", true),
        ("actualizado_en", true),
        ("id", false),
        ("empresa_id", false),
        ("creado_en", false),
    ] {
        let tiene: bool =
            sqlx::query_scalar("SELECT has_column_privilege('crm_app', 'contactos.contactos', $1, 'UPDATE')")
                .bind(columna)
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(tiene, esperado, "UPDATE de contactos.{columna}");
    }
}

#[tokio::test]
async fn el_delete_de_identidades_solo_toca_la_empresa_fijada_y_solo_se_cambia_es_principal() {
    // Aceptación: 015-A26
    let Some((app, pool)) = app().await else { return };
    let [(a, _), (b, _)] = dos_empresas_con_contacto(&app).await;
    // Solo `es_principal` se actualiza; el valor, el tipo, el contacto y la empresa no.
    for columna in [
        "valor = valor",
        "tipo = tipo",
        "contacto_id = contacto_id",
        "empresa_id = empresa_id",
        "creado_en = now()",
    ] {
        let mut tx = transaccion_de(&pool, EmpresaId::desde(uuid(&a))).await.unwrap();
        let r = sqlx::query(sqlx::AssertSqlSafe(format!(
            "UPDATE contactos.contacto_identidades SET {columna}"
        )))
        .execute(&mut *tx)
        .await;
        assert_eq!(codigo(r).as_deref(), Some("42501"), "UPDATE de {columna}");
    }
    for (columna, esperado) in [
        ("es_principal", true),
        ("valor", false),
        ("tipo", false),
        ("contacto_id", false),
    ] {
        let tiene: bool = sqlx::query_scalar(
            "SELECT has_column_privilege('crm_app', 'contactos.contacto_identidades', $1, 'UPDATE')",
        )
        .bind(columna)
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(tiene, esperado, "UPDATE de contacto_identidades.{columna}");
    }
    // El `DELETE` sin empresa fijada no borra nada; con la empresa A fijada no borra las de B, ni nombrándolas.
    let sin_fijar = sqlx::query("DELETE FROM contactos.contacto_identidades")
        .execute(&pool)
        .await
        .unwrap()
        .rows_affected();
    assert_eq!(sin_fijar, 0, "sin empresa fijada");
    let mut tx = transaccion_de(&pool, EmpresaId::desde(uuid(&a))).await.unwrap();
    let ajenas = sqlx::query("DELETE FROM contactos.contacto_identidades WHERE empresa_id = $1")
        .bind(uuid(&b))
        .execute(&mut *tx)
        .await
        .unwrap()
        .rows_affected();
    let cambiadas = sqlx::query(
        "UPDATE contactos.contacto_identidades SET es_principal = NOT es_principal WHERE empresa_id = $1",
    )
    .bind(uuid(&b))
    .execute(&mut *tx)
    .await
    .unwrap()
    .rows_affected();
    let propias = sqlx::query("DELETE FROM contactos.contacto_identidades")
        .execute(&mut *tx)
        .await
        .unwrap()
        .rows_affected();
    tx.commit().await.unwrap();
    assert_eq!((ajenas, cambiadas, propias), (0, 0, 1), "solo la empresa fijada");
    // Las de B siguen ahí; las de A se borraron de verdad (es lo que esta prueba hizo).
    assert_eq!(contar(&pool, &b, "contactos.contacto_identidades").await, 1);
    assert_eq!(contar(&pool, &a, "contactos.contacto_identidades").await, 0);
    // Contactos, consentimientos y auditoría siguen sin `DELETE`.
    for tabla in [
        "contactos.contactos",
        "contactos.consentimientos",
        "contactos.auditoria",
    ] {
        let mut tx = transaccion_de(&pool, EmpresaId::desde(uuid(&b))).await.unwrap();
        let r = sqlx::query(sqlx::AssertSqlSafe(format!("DELETE FROM {tabla}")))
            .execute(&mut *tx)
            .await;
        assert_eq!(codigo(r).as_deref(), Some("42501"), "DELETE en {tabla}");
    }
}

#[tokio::test]
async fn la_base_tambien_exige_telefono_e164_correo_en_minusculas_y_un_principal_por_tipo() {
    // Aceptación: 015-A3 y 015-A13
    let Some((app, pool)) = app().await else { return };
    let [(a, id_a), _] = dos_empresas_con_contacto(&app).await;
    let casos = [
        ("telefono", "987654321", false, "23514"),
        ("telefono", "+051987654321", false, "23514"),
        ("telefono", "+51 987654321", false, "23514"),
        ("email", "Mayusculas@Renaser.pe", false, "23514"),
        ("whatsapp_id", "", false, "23514"),
        ("otro", "x", false, "23514"),
        // Ya hay un teléfono principal: otro principal del mismo tipo choca.
        ("telefono", "+51900000002", true, "23505"),
    ];
    for (tipo, valor, principal, esperado) in casos {
        let mut tx = transaccion_de(&pool, EmpresaId::desde(uuid(&a))).await.unwrap();
        let r = sqlx::query("INSERT INTO contactos.contacto_identidades (empresa_id, contacto_id, tipo, valor, es_principal) VALUES ($1, $2, $3, $4, $5)")
            .bind(uuid(&a))
            .bind(uuid(&id_a))
            .bind(tipo)
            .bind(valor)
            .bind(principal)
            .execute(&mut *tx)
            .await;
        assert_eq!(codigo(r).as_deref(), Some(esperado), "{tipo} {valor:?}");
    }
    // El documento por tipo, también en la base (015-A21): cada uno con su caso válido y con los que deben fallar.
    for (tipo, numero, esperado) in [
        ("dni", "12345678", None),
        ("ruc", "20123456789", None),
        ("ce", "A12345678", None),
        ("pasaporte", "AB1234", None),
        ("dni", "1234567", Some("23514")),
        ("dni", "123456789", Some("23514")),
        ("dni", "1234567A", Some("23514")),
        ("ruc", "2012345678", Some("23514")),
        ("ruc", "2012345678A", Some("23514")),
        ("ce", "12345678", Some("23514")),
        ("ce", "1234567890123", Some("23514")),
        ("pasaporte", "AB123", Some("23514")),
        ("pasaporte", "ab1234", Some("23514")),
        ("licencia", "12345678", Some("23514")),
    ] {
        let mut tx = transaccion_de(&pool, EmpresaId::desde(uuid(&a))).await.unwrap();
        let r = sqlx::query("UPDATE contactos.contactos SET tipo_documento = $1, numero_documento = $2")
            .bind(tipo)
            .bind(numero)
            .execute(&mut *tx)
            .await;
        assert_eq!(codigo(r).as_deref(), esperado, "{tipo} {numero}");
    }
    // Documento a medias, número en minúsculas, nombre de un carácter y versión 0.
    for (sql, esperado) in [
        ("UPDATE contactos.contactos SET tipo_documento = 'dni'", "23514"),
        (
            "UPDATE contactos.contactos SET tipo_documento = 'dni', numero_documento = 'abc12345'",
            "23514",
        ),
        ("UPDATE contactos.contactos SET nombre = 'R'", "23514"),
        ("UPDATE contactos.contactos SET version = 0", "23514"),
    ] {
        let mut tx = transaccion_de(&pool, EmpresaId::desde(uuid(&a))).await.unwrap();
        let r = sqlx::query(sqlx::AssertSqlSafe(sql.to_owned()))
            .execute(&mut *tx)
            .await;
        assert_eq!(codigo(r).as_deref(), Some(esperado), "{sql}");
    }
}

#[tokio::test]
async fn las_cuatro_tablas_tienen_la_seguridad_por_fila_activa_forzada_y_con_su_politica() {
    // Aceptación: 015-A12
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
        let nombre = tabla.trim_start_matches("contactos.");
        let politicas: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM pg_policies WHERE schemaname = 'contactos' AND tablename = $1
               AND policyname = 'por_empresa' AND qual LIKE '%app.empresa_id%' AND with_check LIKE '%app.empresa_id%'",
        )
        .bind(nombre)
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(politicas, 1, "{tabla} necesita su política por_empresa");
    }
    // La app no es superusuario ni se salta la seguridad por fila: si lo fuera, nada de lo anterior la protegería.
    let (super_, salta): (bool, bool) =
        sqlx::query_as("SELECT rolsuper, rolbypassrls FROM pg_roles WHERE rolname = current_user")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!((super_, salta), (false, false));
}

#[tokio::test]
async fn si_la_fila_de_auditoria_falla_el_cambio_no_se_guarda() {
    // Aceptación: 015-A20
    use contactos_application::{ComandosContactos, CrearContacto, EditarContacto, RegistrarConsentimiento};
    use kernel::{Actor, Version};
    let Some((app, pool)) = app().await else { return };
    let e = equipo(&app).await;
    let (comandos, _) = servicios(&pool);
    let empresa = EmpresaId::desde(uuid(&e.empresa));
    let admin = Actor {
        usuario: None,
        admin_plataforma: true,
        membresias: vec![],
    };
    let existente = crear(&app, &e.admin, &e.empresa, json!({"telefono": telefono(1)})).await;
    let existente = ContactoId::desde(uuid(existente["id"].as_str().unwrap()));
    // La fila de auditoría no admite un id de pedido de más de 100 caracteres (la tabla lo exige): con uno así, la fila
    // falla en cada cambio y, como va en la misma transacción, el cambio también.
    let largo = "x".repeat(101);
    let falla = plataforma::auditoria::con_id_de_pedido(largo, async {
        let crear = comandos
            .crear(
                &admin,
                empresa,
                CrearContacto {
                    telefono: Some("+51911111111".into()),
                    ..CrearContacto::default()
                },
            )
            .await;
        let editar = comandos
            .editar(
                &admin,
                empresa,
                existente,
                EditarContacto {
                    version: Version(1),
                    nombre: Some(Some("Nombre Nuevo".into())),
                    tipo_documento: None,
                    numero_documento: None,
                },
            )
            .await;
        let consentir = comandos
            .registrar_consentimiento(
                &admin,
                empresa,
                existente,
                RegistrarConsentimiento {
                    finalidad: "promociones".into(),
                    canal: "email".into(),
                    otorgado: true,
                    fuente: "x".into(),
                },
            )
            .await;
        let publica = comandos
            .buscar_o_crear_por_telefono(empresa, "+51922222222")
            .await;
        (
            crear.is_err(),
            editar.is_err(),
            consentir.is_err(),
            publica.is_err(),
        )
    })
    .await;
    assert_eq!(
        falla,
        (true, true, true, true),
        "si la fila falla, el cambio falla"
    );
    // Nada se guardó: un solo contacto, sin nombre, en la versión 1, sin consentimientos ni filas de auditoría de más.
    assert_eq!(contar(&pool, &e.empresa, "contactos.contactos").await, 1);
    assert_eq!(contar(&pool, &e.empresa, "contactos.consentimientos").await, 0);
    assert_eq!(auditoria(&pool, &e.empresa).await.len(), 1);
    let (_, v, _) = pedir_como(
        &app,
        Some(&e.admin),
        Method::GET,
        &ruta_de(&e.empresa, &existente.to_string()),
        None,
    )
    .await;
    assert_eq!(
        (v["version"].clone(), v["nombre"].clone()),
        (json!(1), Value::Null)
    );
}

// ---------------------------------------------------------------------------------------------------------------------
// La API pública.

/// Los servicios de contactos que se darían a chats y seguimiento, sobre el mismo pool que la app.
fn servicios(
    pool: &PgPool,
) -> (
    Arc<crm_api::ComandosDeContactos>,
    Arc<crm_api::ConsultasDeContactos>,
) {
    let empresas = Arc::new(ServicioConsultasEmpresas::nuevo(LecturaEmpresasPg::nuevo(
        pool.clone(),
    )));
    crm_api::servicios_de_contactos(pool, &empresas)
}

#[tokio::test]
async fn buscar_o_crear_por_telefono_es_idempotente_y_el_resumen_solo_ve_su_empresa() {
    // Aceptación: 015-A16 y 015-A17
    let Some((app, pool)) = app().await else { return };
    let e = equipo(&app).await;
    let otra = equipo(&app).await;
    let (comandos, consultas) = servicios(&pool);
    let empresa = EmpresaId::desde(uuid(&e.empresa));
    let primero = comandos
        .buscar_o_crear_por_telefono(empresa, "+51 987 654 321")
        .await
        .unwrap();
    assert!(primero.creado);
    assert_eq!(primero.contacto.telefono.as_deref(), Some("+51987654321"));
    assert_eq!(primero.contacto.nombre, None);
    let segundo = comandos
        .buscar_o_crear_por_telefono(empresa, "+51987654321")
        .await
        .unwrap();
    assert!(!segundo.creado);
    assert_eq!(segundo.contacto.id, primero.contacto.id);
    assert_eq!(contar(&pool, &e.empresa, "contactos.contactos").await, 1);
    // Lo ve la API HTTP, con el teléfono como identidad principal.
    let (s, c, _) = pedir_como(
        &app,
        Some(&e.gerencia),
        Method::GET,
        &ruta_de(&e.empresa, &primero.contacto.id.to_string()),
        None,
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(
        sin_ids(&c["identidades"]),
        json!([{"tipo": "telefono", "valor": "+51987654321", "es_principal": true}])
    );
    // Y un contacto creado por HTTP lo encuentra la API pública.
    let por_http = crear(
        &app,
        &e.admin,
        &e.empresa,
        json!({"telefono": "+51911111111", "correo": "a@renaser.pe", "nombre": "Ana Ríos"}),
    )
    .await;
    let hallado = comandos
        .buscar_o_crear_por_telefono(empresa, "+51911111111")
        .await
        .unwrap();
    assert!(!hallado.creado);
    assert_eq!(hallado.contacto.id.to_string(), por_http["id"].as_str().unwrap());
    assert_eq!(hallado.contacto.correo.as_deref(), Some("a@renaser.pe"));
    // El resumen: el de la propia empresa existe; el mismo id pedido con otra empresa, no.
    let r = consultas
        .resumen(empresa, hallado.contacto.id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(r.nombre.as_deref(), Some("Ana Ríos"));
    assert_eq!(r.telefono.as_deref(), Some("+51911111111"));
    assert_eq!(
        consultas
            .resumen(EmpresaId::desde(uuid(&otra.empresa)), hallado.contacto.id)
            .await
            .unwrap(),
        None
    );
    assert_eq!(
        consultas
            .resumen(empresa, ContactoId::desde(Uuid::new_v4()))
            .await
            .unwrap(),
        None
    );
    // El mismo teléfono en otra empresa es otro contacto.
    let en_otra = comandos
        .buscar_o_crear_por_telefono(EmpresaId::desde(uuid(&otra.empresa)), "+51987654321")
        .await
        .unwrap();
    assert!(en_otra.creado);
    assert_ne!(en_otra.contacto.id, primero.contacto.id);
}

#[tokio::test]
async fn los_resumenes_por_lotes_traen_los_de_la_empresa_y_nada_de_las_demas() {
    // Aceptación: 015-A27
    let Some((app, pool)) = app().await else { return };
    let e = equipo(&app).await;
    let otra = equipo(&app).await;
    let (_, consultas) = servicios(&pool);
    let empresa = EmpresaId::desde(uuid(&e.empresa));
    let uno = crear(
        &app,
        &e.admin,
        &e.empresa,
        json!({"telefono": telefono(1), "nombre": "Rosa Quispe"}),
    )
    .await;
    let dos = crear(
        &app,
        &e.admin,
        &e.empresa,
        json!({"correo": "a@renaser.pe", "whatsapp_id": "wa-2"}),
    )
    .await;
    let ajeno = crear(&app, &otra.admin, &otra.empresa, json!({"telefono": telefono(3)})).await;
    let id = |c: &Value| ContactoId::desde(uuid(c["id"].as_str().unwrap()));
    let r = consultas
        .resumenes(
            empresa,
            &[
                id(&dos),
                id(&ajeno),
                ContactoId::desde(Uuid::new_v4()),
                id(&uno),
                id(&dos),
            ],
        )
        .await
        .unwrap();
    assert_eq!(
        r.iter().map(|x| x.id).collect::<Vec<_>>(),
        vec![id(&uno), id(&dos)]
    );
    assert_eq!(
        (r[0].nombre.as_deref(), r[0].telefono.as_deref()),
        (Some("Rosa Quispe"), Some(telefono(1).as_str()))
    );
    assert_eq!(
        (
            r[1].correo.as_deref(),
            r[1].whatsapp_id.as_deref(),
            r[1].telefono.as_deref()
        ),
        (Some("a@renaser.pe"), Some("wa-2"), None)
    );
    // La principal de cada tipo, no una cualquiera: con dos teléfonos sale el primero.
    agregar_identidad(
        &app,
        &e.admin,
        &e,
        uno["id"].as_str().unwrap(),
        json!({"version": 1, "tipo": "telefono", "valor": "+51900000009"}),
    )
    .await;
    let r = consultas.resumenes(empresa, &[id(&uno)]).await.unwrap();
    assert_eq!(r[0].telefono.as_deref(), Some(telefono(1).as_str()));
    // Lo de la otra empresa solo se ve con la otra empresa; el tope y la lista vacía.
    assert!(
        consultas
            .resumenes(empresa, &[id(&ajeno)])
            .await
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        consultas
            .resumenes(EmpresaId::desde(uuid(&otra.empresa)), &[id(&ajeno)])
            .await
            .unwrap()
            .len(),
        1
    );
    assert!(consultas.resumenes(empresa, &[]).await.unwrap().is_empty());
    let tope: Vec<ContactoId> = (0..MAX_RESUMENES)
        .map(|_| ContactoId::desde(Uuid::new_v4()))
        .collect();
    assert!(consultas.resumenes(empresa, &tope).await.unwrap().is_empty());
    let pasado: Vec<ContactoId> = (0..=MAX_RESUMENES)
        .map(|_| ContactoId::desde(Uuid::new_v4()))
        .collect();
    assert_eq!(
        consultas.resumenes(empresa, &pasado).await.unwrap_err(),
        ErrorResumenes::Demasiados
    );
}

#[tokio::test]
async fn buscar_o_crear_por_telefono_a_la_vez_deja_un_solo_contacto() {
    // Aceptación: 015-A16
    let Some((app, pool)) = app().await else { return };
    let e = equipo(&app).await;
    let (comandos, _) = servicios(&pool);
    let empresa = EmpresaId::desde(uuid(&e.empresa));
    let mut tareas = tokio::task::JoinSet::new();
    for _ in 0..8 {
        let comandos = Arc::clone(&comandos);
        tareas.spawn(async move {
            comandos
                .buscar_o_crear_por_telefono(empresa, "+51987654321")
                .await
                .unwrap()
        });
    }
    let mut ids = Vec::new();
    let mut creados = 0;
    while let Some(r) = tareas.join_next().await {
        let r = r.unwrap();
        creados += usize::from(r.creado);
        ids.push(r.contacto.id);
    }
    ids.dedup();
    assert_eq!((ids.len(), creados), (1, 1));
    assert_eq!(contar(&pool, &e.empresa, "contactos.contactos").await, 1);
    assert_eq!(
        contar(&pool, &e.empresa, "contactos.contacto_identidades").await,
        1
    );
    // Un solo alta en la auditoría (la del que creó), hecha por el sistema.
    let filas = auditoria(&pool, &e.empresa).await;
    assert_eq!(filas.len(), 1);
    assert_eq!(
        (filas[0].0.as_str(), filas[0].2.as_str(), filas[0].3),
        ("crear", "sistema", None)
    );
}

#[tokio::test]
async fn buscar_o_crear_rechaza_un_telefono_malo_y_una_empresa_suspendida_o_inexistente() {
    // Aceptación: 015-A16
    let Some((app, pool)) = app().await else { return };
    let e = equipo(&app).await;
    let (comandos, _) = servicios(&pool);
    let empresa = EmpresaId::desde(uuid(&e.empresa));
    for malo in ["987654321", "", "+51abc", "'; DROP TABLE contactos.contactos; --"] {
        assert_eq!(
            comandos
                .buscar_o_crear_por_telefono(empresa, malo)
                .await
                .unwrap_err(),
            ErrorBuscarOCrear::TelefonoInvalido,
            "{malo:?}"
        );
    }
    assert_eq!(
        comandos
            .buscar_o_crear_por_telefono(EmpresaId::desde(Uuid::new_v4()), "+51987654321")
            .await
            .unwrap_err(),
        ErrorBuscarOCrear::EmpresaNoExiste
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
            .buscar_o_crear_por_telefono(empresa, "+51987654321")
            .await
            .unwrap_err(),
        ErrorBuscarOCrear::EmpresaSuspendida
    );
    assert_eq!(contar(&pool, &e.empresa, "contactos.contactos").await, 0);
}

// ---------------------------------------------------------------------------------------------------------------------
// Auditoría.

#[tokio::test]
async fn cada_cambio_deja_su_fila_con_quien_lo_hizo_y_un_cambio_que_falla_no_deja_ninguna() {
    // Aceptación: 015-A20
    let Some((app, pool)) = app().await else { return };
    let e = equipo(&app).await;
    let (s, c, pedido_crear) = pedir_como(
        &app,
        Some(&e.admin),
        Method::POST,
        &ruta(&e.empresa),
        Some(json!({"nombre": "Rosa Quispe", "telefono": "+51987654321", "correo": "rosa@renaser.pe"})),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED);
    let id = c["id"].as_str().unwrap().to_owned();
    let (_, _, pedido_editar) = pedir_como(
        &app,
        Some(&e.atencion),
        Method::PATCH,
        &ruta_de(&e.empresa, &id),
        Some(json!({"version": 1, "nombre": "Rosa Quispe de Ríos"})),
    )
    .await;
    let (_, _, pedido_consentimiento) = pedir_como(
        &app,
        Some(&e.coordinacion),
        Method::POST,
        &format!("{}/consentimiento", ruta_de(&e.empresa, &id)),
        Some(json!({"finalidad": "promociones", "canal": "whatsapp", "otorgado": true, "fuente": "formulario"})),
    )
    .await;
    // Lo que falla no deja fila: teléfono repetido, versión vieja, contacto inexistente, 403 y 422.
    let antes = auditoria(&pool, &e.empresa).await.len();
    pedir_como(
        &app,
        Some(&e.admin),
        Method::POST,
        &ruta(&e.empresa),
        Some(json!({"telefono": "+51987654321"})),
    )
    .await;
    pedir_como(
        &app,
        Some(&e.admin),
        Method::PATCH,
        &ruta_de(&e.empresa, &id),
        Some(json!({"version": 1, "nombre": null})),
    )
    .await;
    pedir_como(
        &app,
        Some(&e.admin),
        Method::POST,
        &format!(
            "{}/consentimiento",
            ruta_de(&e.empresa, &Uuid::new_v4().to_string())
        ),
        Some(json!({"finalidad": "promociones", "canal": "email", "otorgado": true, "fuente": "x"})),
    )
    .await;
    pedir_como(
        &app,
        Some(&e.gerencia),
        Method::POST,
        &ruta(&e.empresa),
        Some(json!({"telefono": telefono(7)})),
    )
    .await;
    pedir_como(
        &app,
        Some(&e.admin),
        Method::POST,
        &ruta(&e.empresa),
        Some(json!({"telefono": "mal"})),
    )
    .await;
    let filas = auditoria(&pool, &e.empresa).await;
    assert_eq!(filas.len(), antes, "lo que falla no deja fila");
    assert_eq!(filas.len(), 3);
    let acciones: Vec<&str> = filas.iter().map(|f| f.0.as_str()).collect();
    assert_eq!(acciones, vec!["crear", "editar", "registrar_consentimiento"]);
    // Todas sobre el contacto, del equipo y con el id del pedido que las causó.
    for f in &filas {
        assert_eq!((f.1, f.2.as_str()), (Some(uuid(&id)), "equipo"));
    }
    assert_eq!(filas[0].3, Some(uuid(&e.admin_usuario)));
    assert_eq!(filas[0].4, pedido_crear);
    assert_eq!(filas[1].4, pedido_editar);
    assert_eq!(filas[2].4, pedido_consentimiento);
    // Lo anotado son etiquetas: nada de nombres, teléfonos ni correos.
    let todo: String = filas.iter().filter_map(|f| f.5.clone()).collect();
    for dato in ["Rosa", "Quispe", "987654321", "rosa@renaser.pe"] {
        assert!(!todo.contains(dato), "la auditoría no debe llevar {dato}: {todo}");
    }
    let cambios: Vec<Value> = filas
        .iter()
        .map(|f| serde_json::from_str(f.5.as_deref().unwrap()).unwrap())
        .collect();
    assert_eq!(
        cambios[0],
        json!({"antes": null, "despues": {"identidades": ["email", "telefono"], "con_nombre": true, "con_documento": false}})
    );
    assert_eq!(
        cambios[1],
        json!({"antes": {"nombre": "con_valor"}, "despues": {"nombre": "otro_valor"}})
    );
    // El consentimiento anota finalidad, canal y si acepta; la `fuente` (texto libre) nunca va a la auditoría (015-R20).
    assert_eq!(
        cambios[2],
        json!({"antes": null, "despues": {"finalidad": "promociones", "canal": "whatsapp", "otorgado": true}})
    );
    assert!(
        !todo.contains("formulario"),
        "la fuente no debe estar en la auditoría: {todo}"
    );
    // El Administrador la ve junta con las de los demás módulos.
    let (s, p, _) = pedir_como(
        &app,
        Some(&e.admin),
        Method::GET,
        &format!("/v1/empresas/{}/auditoria?limite=100", e.empresa),
        None,
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{p}");
    let de_contacto = p["datos"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|f| f["entidad"] == "contacto")
        .count();
    assert_eq!(de_contacto, 3);
    // Quien no tiene `auditoria:ver` no la ve.
    let (s, _, _) = pedir_como(
        &app,
        Some(&e.atencion),
        Method::GET,
        &format!("/v1/empresas/{}/auditoria", e.empresa),
        None,
    )
    .await;
    assert_eq!(s, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn editar_con_los_mismos_valores_sube_la_version_pero_no_anota() {
    // Aceptación: 015-A20
    let Some((app, pool)) = app().await else { return };
    let e = equipo(&app).await;
    let c = crear(
        &app,
        &e.admin,
        &e.empresa,
        json!({"telefono": telefono(1), "nombre": "Rosa Quispe"}),
    )
    .await;
    let (s, v, _) = pedir_como(
        &app,
        Some(&e.admin),
        Method::PATCH,
        &ruta_de(&e.empresa, c["id"].as_str().unwrap()),
        Some(json!({"version": 1, "nombre": "Rosa Quispe"})),
    )
    .await;
    assert_eq!((s, v["version"].clone()), (StatusCode::OK, json!(2)));
    assert_eq!(auditoria(&pool, &e.empresa).await.len(), 1);
}

// ---------------------------------------------------------------------------------------------------------------------
// La migración 0007 de usuarios sobre empresas que ya existían.

/// Una base aparte (creada y borrada por la prueba), con `usuarios` migrado hasta la 0005, dos empresas «viejas» con sus 5
/// roles base y un rol propio, y después todas las migraciones de usuarios (la 0006 y la 0007 son las que se prueban).
/// Devuelve los permisos de contactos de cada rol de cada empresa.
async fn aplicar_la_0007_a_empresas_viejas(url_dueno: &str) -> (Vec<Vec<(String, String)>>, bool) {
    use sqlx::postgres::{PgConnectOptions, PgPoolOptions};
    use std::str::FromStr;
    let nombre = format!("crm_mig0007_{}", &Uuid::new_v4().simple().to_string()[..12]);
    let general = plataforma::bd::conectar_para_migrar(url_dueno).await.unwrap();
    // El dueño de las tablas puede crear bases (scripts/bd-prueba.sh); sigue sin ser superusuario.
    // El nombre lo genera la prueba (letras y dígitos), no viene de fuera.
    sqlx::query(sqlx::AssertSqlSafe(format!("CREATE DATABASE {nombre}")))
        .execute(&general)
        .await
        .unwrap();
    let pool = PgPoolOptions::new()
        .max_connections(2)
        .connect_with(PgConnectOptions::from_str(url_dueno).unwrap().database(&nombre))
        .await
        .unwrap();
    let resultado = async {
        plataforma::bd::migrar(&pool, empresas_outbound::migraciones(), empresas_outbound::ESQUEMA)
            .await
            .unwrap();
        let mut hasta_la_0005 = usuarios_outbound::migraciones();
        hasta_la_0005.create_schema(usuarios_outbound::ESQUEMA);
        hasta_la_0005.dangerous_set_table_name(format!("{}._sqlx_migrations", usuarios_outbound::ESQUEMA));
        hasta_la_0005.run_to(5, &pool).await.unwrap();
        let mut empresas = Vec::new();
        for slug in ["vieja-uno", "vieja-dos"] {
            let id: Uuid = sqlx::query_scalar("INSERT INTO empresas.empresas (nombre, slug) VALUES ($1, $2) RETURNING id")
                .bind("Empresa vieja")
                .bind(slug)
                .fetch_one(&pool)
                .await
                .unwrap();
            let mut tx = transaccion_de(&pool, EmpresaId::desde(id)).await.unwrap();
            let base = [
                "Gerencia",
                "Marketing",
                "Coordinación de marketing",
                "Atención al cliente",
                "Administrador",
            ]
            .map(String::from)
            .to_vec();
            sqlx::query("INSERT INTO usuarios.roles (empresa_id, nombre, es_sistema) SELECT $1, n, true FROM unnest($2::text[]) AS n")
                .bind(id)
                .bind(base)
                .execute(&mut *tx)
                .await
                .unwrap();
            // Un rol propio de la empresa (no del sistema) y uno del sistema con otro nombre: no deben recibir nada.
            sqlx::query("INSERT INTO usuarios.roles (empresa_id, nombre, es_sistema) VALUES ($1, 'Propio', false), ($1, 'Gerencia 2', true)")
                .bind(id)
                .execute(&mut *tx)
                .await
                .unwrap();
            tx.commit().await.unwrap();
            empresas.push(id);
        }
        plataforma::bd::migrar(&pool, usuarios_outbound::migraciones(), usuarios_outbound::ESQUEMA)
            .await
            .unwrap();
        let mut por_empresa = Vec::new();
        for id in &empresas {
            let mut tx = transaccion_de(&pool, EmpresaId::desde(*id)).await.unwrap();
            let filas: Vec<(String, String)> = sqlx::query_as(
                "SELECT r.nombre, rp.permiso_codigo FROM usuarios.roles r
                 JOIN usuarios.rol_permisos rp ON rp.empresa_id = r.empresa_id AND rp.rol_id = r.id
                 WHERE rp.permiso_codigo LIKE 'contactos:%' ORDER BY r.nombre, rp.permiso_codigo",
            )
            .fetch_all(&mut *tx)
            .await
            .unwrap();
            tx.rollback().await.unwrap();
            por_empresa.push(filas);
        }
        let forzadas: bool = sqlx::query_scalar(
            "SELECT bool_and(relforcerowsecurity) FROM pg_class
             WHERE oid IN ('usuarios.roles'::regclass, 'usuarios.membresias'::regclass, 'usuarios.rol_permisos'::regclass)",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        (por_empresa, forzadas)
    }
    .await;
    pool.close().await;
    sqlx::query(sqlx::AssertSqlSafe(format!(
        "DROP DATABASE {nombre} WITH (FORCE)"
    )))
    .execute(&general)
    .await
    .unwrap();
    general.close().await;
    resultado
}

#[tokio::test]
async fn la_migracion_0007_da_los_permisos_de_contactos_a_las_empresas_que_ya_existian() {
    // Aceptación: 015-A15
    let Ok(url_dueno) = std::env::var("TEST_DATABASE_URL_MIGRACIONES") else {
        assert!(
            std::env::var("EXIGIR_BD").is_err(),
            "EXIGIR_BD=1 exige la base de prueba"
        );
        return;
    };
    let (por_empresa, forzadas) = aplicar_la_0007_a_empresas_viejas(&url_dueno).await;
    let par = |rol: &str, permiso: &str| (rol.to_owned(), permiso.to_owned());
    let esperado = vec![
        par("Administrador", "contactos:manejar"),
        par("Administrador", "contactos:ver"),
        par("Atención al cliente", "contactos:manejar"),
        par("Atención al cliente", "contactos:ver"),
        par("Coordinación de marketing", "contactos:manejar"),
        par("Coordinación de marketing", "contactos:ver"),
        par("Gerencia", "contactos:ver"),
        par("Marketing", "contactos:ver"),
    ];
    assert_eq!(por_empresa, vec![esperado.clone(), esperado]);
    assert!(
        forzadas,
        "la 0007 dejó sin FORCE la seguridad por fila de alguna tabla"
    );
}

#[tokio::test]
async fn buscar_encuentra_por_nombre_sin_tildes_por_documento_y_por_los_ultimos_digitos() {
    // Aceptación: 015-A28
    let Some((app, pool)) = app().await else { return };
    let e = equipo(&app).await;
    let otra = equipo(&app).await;
    let (_, consultas) = servicios(&pool);
    let empresa = EmpresaId::desde(uuid(&e.empresa));
    let rosa = crear(
        &app,
        &e.admin,
        &e.empresa,
        json!({"nombre": "Rosa María Quispe", "telefono": telefono(4321), "tipo_documento": "dni", "numero_documento": "45671234"}),
    )
    .await;
    let ana = crear(
        &app,
        &e.admin,
        &e.empresa,
        json!({"nombre": "Ana Ríos", "telefono": telefono(8765)}),
    )
    .await;
    crear(
        &app,
        &otra.admin,
        &otra.empresa,
        json!({"nombre": "Rosa María Ajena", "telefono": telefono(4321)}),
    )
    .await;
    let ids = |r: Vec<contactos_api::ContactoResumen>| {
        r.into_iter()
            .map(|x| x.id.valor().to_string())
            .collect::<Vec<_>>()
    };
    let id = |c: &Value| c["id"].as_str().unwrap().to_owned();
    for (texto, esperado) in [
        ("rosa maria", vec![id(&rosa)]),
        ("  QUISPE ", vec![id(&rosa)]),
        ("ríos", vec![id(&ana)]),
        ("4567 1234", vec![id(&rosa)]),
        ("4321", vec![id(&rosa)]),
        ("8765", vec![id(&ana)]),
        ("+51 98 000 4321", vec![id(&rosa)]),
        ("98 7", vec![]),
        ("%", vec![]),
        ("' OR 1=1 --", vec![]),
    ] {
        assert_eq!(
            ids(consultas.buscar(empresa, texto, 10).await.unwrap()),
            esperado,
            "{texto}"
        );
    }
    let r = consultas.buscar(empresa, "45671234", 10).await.unwrap();
    assert_eq!(
        r[0].documento,
        Some(DocumentoContacto {
            tipo: "dni".into(),
            numero: "45671234".into()
        }),
        "el resumen trae el documento"
    );
    assert_eq!(
        consultas.resumenes(empresa, &[r[0].id]).await.unwrap()[0].documento,
        r[0].documento
    );
}

#[tokio::test]
async fn buscar_respeta_su_tope_su_orden_y_rechaza_un_texto_que_no_sirve() {
    // Aceptación: 015-A29
    // Seguridad: la búsqueda no trae más de su tope ni acepta caracteres de control.
    let Some((app, pool)) = app().await else { return };
    let e = equipo(&app).await;
    let (_, consultas) = servicios(&pool);
    let empresa = EmpresaId::desde(uuid(&e.empresa));
    for (n, nombre) in ["Carla Vega", "Beto Vega", "Ana Vega"].into_iter().enumerate() {
        crear(
            &app,
            &e.admin,
            &e.empresa,
            json!({"nombre": nombre, "telefono": telefono(100 + n as u32)}),
        )
        .await;
    }
    let nombres =
        |r: Vec<contactos_api::ContactoResumen>| r.into_iter().filter_map(|x| x.nombre).collect::<Vec<_>>();
    assert_eq!(
        nombres(consultas.buscar(empresa, "vega", 2).await.unwrap()),
        vec!["Ana Vega", "Beto Vega"]
    );
    assert_eq!(
        consultas.buscar(empresa, "vega", u16::MAX).await.unwrap().len(),
        3
    );
    assert!(consultas.buscar(empresa, "vega", 0).await.unwrap().is_empty());
    assert!(
        consultas.buscar(empresa, "v", 10).await.unwrap().is_empty(),
        "una sola letra no busca"
    );
    assert_eq!(
        consultas.buscar(empresa, "ve\u{0}ga", 10).await.unwrap_err(),
        ErrorBuscarContactos::TextoInvalido
    );
    assert_eq!(
        consultas.buscar(empresa, &"a".repeat(101), 10).await.unwrap_err(),
        ErrorBuscarContactos::TextoInvalido
    );
}
