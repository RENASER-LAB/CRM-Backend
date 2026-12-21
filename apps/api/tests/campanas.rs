//! Campañas y el receptor único de registro (spec 024, B1) por HTTP contra PostgreSQL 18 y los servicios reales de seguimiento,
//! chats y archivos: crear la campaña, su landing y cuestionario, recorrer los seis pasos con la marca de prueba, publicar,
//! servir `/l/{codigo}/` y registrarse (parcial, completo y repetido) hasta ver el lead en seguimiento. También el acceso: sin
//! sesión, sin permiso y de otra empresa. Necesitan la base de prueba; sin ella se saltan, salvo con `EXIGIR_BD=1`.
#![allow(clippy::unwrap_used)]

mod comun;
mod comun_fase5;
#[path = "campanas/disenos.rs"]
mod disenos;
#[path = "campanas/dominios.rs"]
mod dominios;
#[path = "campanas/editor_local.rs"]
mod editor_local;
#[path = "campanas/importadas.rs"]
mod importadas;
#[path = "sentencias/registro.rs"]
mod registro;
#[path = "comun/render.rs"]
mod render;

use axum::Router;
use axum::body::Body;
use axum::http::{Method, Request, StatusCode};
use comun::{pedir_como, slug};
use comun_fase5::{Equipo, app_con_capturas, equipo};
use serde_json::{Value, json};
use sqlx::PgPool;
use tower::ServiceExt;
use uuid::Uuid;

/// La fecha de la prueba es el día local del taller creado por base.
fn pagina_de_prueba() -> String {
    let dia = (time::OffsetDateTime::now_utc() + time::Duration::days(30) - time::Duration::hours(5)).date();
    format!(
        r#"<!doctype html><html lang="es"><head><title>Taller</title></head><body><h1>Taller {dia}</h1>
    <form action="/externo"><input name="nombre"><input type="tel" name="telefono">
    <select name="¿Vienes?"><option>Sí</option><option>No</option></select><button>Enviar</button></form></body></html>"#
    )
}

/// Un número que no choca con otras pruebas (para ids de Meta, que son únicos en todo el servicio).
fn digitos() -> String {
    (Uuid::now_v7().as_u128() % 1_000_000_000_000_000).to_string()
}

/// Un pedido crudo (sin JSON o a una ruta pública): estado, cabeceras y cuerpo en texto.
async fn crudo(
    app: &Router,
    metodo: Method,
    ruta: &str,
    tipo: Option<&str>,
    token: Option<&str>,
    cuerpo: Vec<u8>,
) -> (StatusCode, String) {
    let mut req = Request::builder().method(metodo).uri(ruta);
    if let Some(t) = tipo {
        req = req.header("content-type", t);
    }
    if let Some(t) = token {
        req = req.header("authorization", format!("Bearer {t}"));
    }
    let r = app
        .clone()
        .oneshot(req.body(Body::from(cuerpo)).unwrap())
        .await
        .unwrap();
    let s = r.status();
    let b = axum::body::to_bytes(r.into_body(), 1 << 22).await.unwrap();
    (s, String::from_utf8_lossy(&b).into_owned())
}

/// Lo que arma cada prueba: el equipo, el producto, la cuenta con su Pixel y una campaña en borrador.
struct Base {
    e: Equipo,
    campana: Value,
}

async fn base(app: &Router) -> Base {
    let e = equipo(app).await;
    let emp = &e.empresa;
    let inicia = time::OffsetDateTime::now_utc() + time::Duration::days(30);
    let fecha = inicia
        .format(&time::format_description::well_known::Rfc3339)
        .unwrap();
    let (s, p, _) = pedir_como(app, Some(&e.gerencia), Method::POST, &format!("/v1/empresas/{emp}/eventos"),
        Some(json!({"marca_id": e.marca, "nombre": "Taller", "precio_centimos": 5000, "moneda": "PEN",
            "porcentaje_separacion":50, "fecha":{"inicia_en":fecha,"modalidad":"presencial","lugar":"Lima","cupos":10}}))).await;
    assert_eq!(s, StatusCode::CREATED, "{p}");
    let (s, px, _) = pedir_como(app, Some(&e.admin), Method::POST, &format!("/v1/empresas/{emp}/marcas/{}/recursos", e.marca),
        Some(json!({"tipo": "pixel_meta", "nombre": "pixel", "texto": digitos(), "detalle": "Pixel de prueba"}))).await;
    assert_eq!(s, StatusCode::CREATED, "{px}");
    let (s, cuenta, _) = pedir_como(app, Some(&e.admin), Method::POST, &format!("/v1/empresas/{emp}/anuncios/cuentas"),
        Some(json!({"plataforma": "meta", "nombre": "Cuenta", "id_externo": format!("act_{}", digitos()), "pixel_recurso_id": px["id"]}))).await;
    assert_eq!(s, StatusCode::CREATED, "{cuenta}");
    let (s, campana, _) = pedir_como(app, Some(&e.admin), Method::POST, &format!("/v1/empresas/{emp}/campanas"),
        Some(json!({"producto_id": p["producto_id"], "fecha_evento_id":p["fechas"][0]["id"], "cuenta_anuncios_id": cuenta["id"], "nombre": format!("Taller {}", slug()),
            "frase": "Hola, quiero el taller", "plantilla_confirmacion": "seguimiento"}))).await;
    assert_eq!(s, StatusCode::CREATED, "{campana}");
    Base { e, campana }
}

/// Usa la línea local sin conexión a WhatsApp de las pruebas de chats. La empresa y la marca son las del evento.
async fn preparar_confirmacion(e: &Equipo) {
    let dueno =
        plataforma::bd::conectar_para_migrar(&std::env::var("TEST_DATABASE_URL_MIGRACIONES").unwrap())
            .await
            .unwrap();
    let linea = Uuid::now_v7();
    comun::chats::sembrar_numero(
        &dueno,
        &e.empresa,
        linea,
        &comun::chats::telefono(),
        Uuid::now_v7(),
        Uuid::now_v7(),
    )
    .await;
    let mut tx = plataforma::bd::transaccion_de(&dueno, kernel::EmpresaId::desde(e.empresa.parse().unwrap()))
        .await
        .unwrap();
    sqlx::query("UPDATE conversaciones.canales SET marca_id = $1 WHERE id = $2")
        .bind(e.marca.parse::<Uuid>().unwrap())
        .bind(linea)
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    dueno.close().await;
}

/// Contrasta el lead con la inscripción y las cuatro variables del mensaje de confirmación, aún sin intentar enviar.
async fn comprobar_inscripcion(pool: &PgPool, emp: &str, registro: Uuid) {
    let e = kernel::EmpresaId::desde(emp.parse().unwrap());
    let mut tx = plataforma::bd::transaccion_de(pool, e).await.unwrap();
    let filas: Vec<(String, bool)> = sqlx::query_as(
        "SELECT m.variables::text, s.estado = 'pendiente' AND s.intentos = 0
         FROM seguimiento.leads l
         JOIN eventos.inscripciones i ON i.empresa_id = l.empresa_id AND i.lead_id = l.id AND i.contacto_id = l.contacto_id
         JOIN conversaciones.mensajes m ON m.empresa_id = l.empresa_id AND m.clave_sistema = 'confirmacion:' || l.id::text
         JOIN conversaciones.salidas s ON s.empresa_id = l.empresa_id AND s.mensaje_id = m.id
         WHERE l.empresa_id = $1 AND l.id_externo = $2 AND m.autor_tipo = 'sistema'"
    ).bind(e.valor()).bind(registro.to_string()).fetch_all(&mut *tx).await.unwrap();
    assert_eq!(filas.len(), 1, "una inscripción y una salida por lead");
    let variables: Value = serde_json::from_str(&filas[0].0).unwrap();
    assert_eq!(variables[0], "Ana");
    assert_eq!(variables[1], "Taller");
    assert!(variables[2].as_str().is_some_and(|f| !f.is_empty()));
    assert_eq!(variables[3], "Lima");
    assert!(filas[0].1);
}

/// Reproduce otro canal de la misma campaña para un contacto ya captado en la landing.
async fn repetir_por_meta(pool: &PgPool, emp: &str, registro: Uuid) {
    let empresa = kernel::EmpresaId::desde(Uuid::parse_str(emp).unwrap());
    let mut tx = plataforma::bd::transaccion_de(pool, empresa).await.unwrap();
    let filas = sqlx::query(
        "INSERT INTO seguimiento.leads (empresa_id, contacto_id, marca_id, campana_id, origen, id_externo)
         SELECT empresa_id, contacto_id, marca_id, campana_id, 'formulario_meta', $3
         FROM seguimiento.leads WHERE empresa_id = $1 AND id_externo = $2 AND origen = 'landing'",
    )
    .bind(empresa.valor())
    .bind(registro.to_string())
    .bind(Uuid::now_v7().to_string())
    .execute(&mut *tx)
    .await
    .unwrap();
    assert_eq!(filas.rows_affected(), 1);
    tx.commit().await.unwrap();
}

/// Dos envíos completos a la vez deben compartir lead, oportunidad y efectos de salida.
async fn comprobar_concurrencia(app: &Router, pool: &PgPool, emp: &str, codigo: &str, ficha: &Value) {
    let registro_id = Uuid::now_v7();
    let mut body = registro(ficha, registro_id, true, "900000011", "Sí");
    body["ctwa_clid"] = json!("clic-local-whatsapp");
    let ruta = format!("/l/{codigo}/registro");
    let enviar = || pedir_como(app, None, Method::POST, &ruta, Some(body.clone()));
    let (a, b) = tokio::join!(enviar(), enviar());
    for (s, cuerpo, _) in [a, b] {
        assert_eq!(s, StatusCode::ACCEPTED, "{cuerpo}");
    }
    assert_eq!(leads(pool, emp, registro_id).await, vec![true]);
    let e = kernel::EmpresaId::desde(Uuid::parse_str(emp).unwrap());
    let mut tx = plataforma::bd::transaccion_de(pool, e).await.unwrap();
    let clic: Option<String> = sqlx::query_scalar(
        "SELECT datos_originales->'origen'->>'ctwa_clid' FROM seguimiento.leads WHERE empresa_id = $1 AND id_externo = $2"
    ).bind(e.valor()).bind(registro_id.to_string()).fetch_one(&mut *tx).await.unwrap();
    assert_eq!(clic.as_deref(), Some("clic-local-whatsapp"));
    let total: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM seguimiento.oportunidades o JOIN seguimiento.leads l
         ON o.empresa_id = l.empresa_id AND o.contacto_id = l.contacto_id AND o.marca_id = l.marca_id
         WHERE l.empresa_id = $1 AND l.id_externo = $2",
    )
    .bind(e.valor())
    .bind(registro_id.to_string())
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    assert_eq!(total, 1);
    let efectos: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM webhooks.eventos_salida s JOIN seguimiento.leads l
         ON s.empresa_id = l.empresa_id AND s.entidad_id = l.id
         WHERE l.empresa_id = $1 AND l.id_externo = $2 AND s.tipo IN ('meta_lead','meta_registro_completo')",
    )
    .bind(e.valor())
    .bind(registro_id.to_string())
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    assert_eq!(efectos, 2);
    tx.commit().await.unwrap();
    comprobar_inscripcion(pool, emp, registro_id).await;
}

/// La landing con un cuestionario de dos pasos (nombre y WhatsApp en el 1; una opción que descalifica en el 2).
fn landing(version: i64, preguntas: Value) -> Value {
    json!({
        "version": version, "titular": "Taller de prueba", "descripcion": "Un taller", "registro": "cuestionario",
        "prefijo_eventos": "Taller", "etapas": [{"nombre": "Entro", "disparador": "entro"}], "filtro": true,
        "consentimiento": {"version": "v1", "texto": "Acepto que me escriban por WhatsApp.",
            "cubre": [{"finalidad": "promociones", "canal": "whatsapp"}]},
        "preguntas": preguntas
    })
}

fn preguntas_iniciales() -> Value {
    json!([
        {"paso": 1, "orden": 1, "etiqueta": "Nombre", "tipo": "nombre"},
        {"paso": 1, "orden": 2, "etiqueta": "WhatsApp", "tipo": "whatsapp"},
        {"paso": 2, "orden": 3, "etiqueta": "¿Vienes?", "tipo": "opcion_unica",
         "opciones": [{"texto": "Sí", "puntos": 1}, {"texto": "No", "descalifica": true}]}
    ])
}

/// El id de la pregunta de ese tipo en la ficha.
fn id_de(ficha: &Value, tipo: &str) -> String {
    ficha["landing"]["preguntas"]
        .as_array()
        .unwrap()
        .iter()
        .find(|q| q["tipo"] == tipo)
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .into()
}

/// Un envío del receptor.
fn registro(ficha: &Value, id: Uuid, completo: bool, telefono: &str, vienes: &str) -> Value {
    let mut r = json!({id_de(ficha, "nombre"): "Ana Pérez", id_de(ficha, "whatsapp"): telefono});
    if completo {
        r[id_de(ficha, "opcion_unica")] = json!(vienes);
    }
    json!({"registro_id": id, "paso": if completo { 2 } else { 1 }, "completo": completo, "respuestas": r,
        "consentimiento_version": "v1", "acepta_privacidad": true, "utm": {"source": "meta"},
        "event_ids": {"lead": "ev-1", "complete_registration": "ev-2"}})
}

async fn leads(pool: &PgPool, empresa: &str, registro: Uuid) -> Vec<bool> {
    let e = kernel::EmpresaId::desde(Uuid::parse_str(empresa).unwrap());
    let mut tx = plataforma::bd::transaccion_de(pool, e).await.unwrap();
    let filas: Vec<(bool,)> = sqlx::query_as(
        "SELECT completado_en IS NOT NULL FROM seguimiento.leads WHERE empresa_id = $1 AND id_externo = $2",
    )
    .bind(e.valor())
    .bind(registro.to_string())
    .fetch_all(&mut *tx)
    .await
    .unwrap();
    filas.into_iter().map(|(c,)| c).collect()
}

async fn salida(pool: &PgPool, empresa: &str) -> Vec<(String, bool, String)> {
    let e = kernel::EmpresaId::desde(Uuid::parse_str(empresa).unwrap());
    let mut tx = plataforma::bd::transaccion_de(pool, e).await.unwrap();
    sqlx::query_as("SELECT tipo, enviado_en IS NOT NULL, contenido::text FROM webhooks.eventos_salida WHERE empresa_id = $1 ORDER BY tipo")
        .bind(e.valor())
        .fetch_all(&mut *tx)
        .await
        .unwrap()
}

/// Comprueba por HTTP que la campaña sigue en borrador antes y después de subir la página sin aprobar.
async fn exigir_landing_publicada(app: &Router, admin: &str, ruta: &str) {
    let (s, r, _) = pedir_como(app, Some(admin), Method::POST, &format!("{ruta}/publicar"), None).await;
    assert_eq!(
        (s, r["error"]["codigo"].as_str()),
        (StatusCode::CONFLICT, Some("falta_para_publicar")),
        "{r}"
    );
    let (s, ficha, _) = pedir_como(app, Some(admin), Method::GET, ruta, None).await;
    assert_eq!(s, StatusCode::OK, "{ficha}");
    assert_eq!(ficha["estado"], "borrador");
}

/// Cambia el Pixel predeterminado después del registro y comprueba qué destino conservaron las dos conversiones.
async fn comprobar_pixel_del_registro(app: &Router, pool: &PgPool, e: &Equipo, cuenta: &str) {
    let base = format!("/v1/empresas/{}", e.empresa);
    let (s, cuentas, _) = pedir_como(
        app,
        Some(&e.admin),
        Method::GET,
        &format!("{base}/anuncios/cuentas"),
        None,
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(cuentas["datos"][0]["id"], cuenta);
    let inicial = &cuentas["datos"][0]["pixel_recurso_id"];
    assert!(inicial.is_string());
    let otro = json!({"tipo":"pixel_meta","nombre":"Otro Pixel","texto":digitos(),"detalle":"Otro Pixel"});
    let (s, recurso, _) = pedir_como(
        app,
        Some(&e.admin),
        Method::POST,
        &format!("{base}/marcas/{}/recursos", e.marca),
        Some(otro),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED, "{recurso}");
    let (s, nueva, _) = pedir_como(
        app,
        Some(&e.admin),
        Method::PATCH,
        &format!("{base}/anuncios/cuentas/{cuenta}"),
        Some(json!({"pixel_recurso_id":recurso["id"]})),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{nueva}");
    assert_eq!(nueva["pixel_recurso_id"], recurso["id"]);
    assert_ne!(*inicial, recurso["id"]);
    for (tipo, _, contenido) in salida(pool, &e.empresa).await {
        if tipo.starts_with("meta_") {
            let fila: Value = serde_json::from_str(&contenido).unwrap();
            assert_eq!(fila["cuenta"], cuenta);
            assert_eq!(fila["pixel"], *inicial);
        }
    }
}

/// Recorre la landing del cuestionario y comprueba que los reintentos conservan un solo registro.
#[tokio::test]
async fn la_campana_recorre_sus_seis_pasos_se_publica_y_registra_parcial_completo_y_repetido() {
    let Some((app, pool)) = app_con_capturas().await else {
        return;
    };
    let Base { e, campana } = base(&app).await;
    preparar_confirmacion(&e).await;
    let (emp, id) = (e.empresa.clone(), campana["id"].as_str().unwrap().to_owned());
    let ruta = format!("/v1/empresas/{emp}/campanas/{id}");
    let codigo = campana["codigo"].as_str().unwrap().to_owned();
    let pedir = |m: Method, sufijo: &str, cuerpo: Option<Value>| {
        let (app, admin, ruta) = (app.clone(), e.admin.clone(), format!("{ruta}{sufijo}"));
        async move { pedir_como(&app, Some(&admin), m, &ruta, cuerpo).await }
    };
    // Aceptación: 024-A1
    assert_eq!(campana["estado"], "borrador");
    assert!(
        codigo.len() == 8
            && codigo
                .bytes()
                .all(|b| b"0123456789abcdefghjkmnpqrstvwxyz".contains(&b))
    );
    let editar = json!({"version": 99, "producto_id": campana["producto_id"], "nombre": "Otro"});
    let (s, r, _) = pedir(Method::PATCH, "", Some(editar)).await;
    assert_eq!(
        (s, r["error"]["codigo"].as_str()),
        (StatusCode::CONFLICT, Some("conflicto_version"))
    );

    // Aceptación: 024-A70
    // Seguridad: no basta un id cualquiera para suplantar el Pixel de la cuenta.
    let mut otra = landing(1, preguntas_iniciales());
    otra["pixel_recurso_id"] = campana["producto_id"].clone();
    let (s, err, _) = pedir(Method::PUT, "/landing", Some(otra)).await;
    assert_eq!(
        (s, err["error"]["campo"].as_str()),
        (StatusCode::UNPROCESSABLE_ENTITY, Some("pixel_recurso_id")),
        "{err}"
    );
    let (s, ficha, _) = pedir(Method::PUT, "/landing", Some(landing(1, preguntas_iniciales()))).await;
    assert_eq!(s, StatusCode::OK, "{ficha}");
    // Aceptación: 024-A3
    // El cuestionario necesita los seis pasos incluso antes de subir el primer archivo (#104).
    exigir_landing_publicada(&app, &e.admin, &ruta).await;
    // Aceptación: 024-A4
    let (s, r, _) = pedir(Method::POST, "/pasos/aprobar", None).await;
    assert_eq!(
        (s, r["error"]["codigo"].as_str()),
        (StatusCode::CONFLICT, Some("paso_fuera_de_orden"))
    );
    let (s, _) = crudo(
        &app,
        Method::POST,
        &format!("{ruta}/landing/pagina"),
        Some("text/html"),
        Some(&e.admin),
        pagina_de_prueba().into(),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    exigir_landing_publicada(&app, &e.admin, &ruta).await;
    let (s, ficha, _) = pedir(Method::POST, "/landing/revision", None).await;
    assert_eq!(
        (s, ficha["pasos"]["actual"].as_u64()),
        (StatusCode::OK, Some(4)),
        "{ficha}"
    );
    pedir(Method::POST, "/pasos/enlace", None).await;
    let (_, ficha, _) = pedir(Method::POST, "/pasos/aprobar", None).await;
    assert_eq!(ficha["pasos"]["actual"], 6);
    // Aceptación: 032-R4
    // Seguridad: incluso con una sesión autorizada y página aprobada el comando exige simulador.
    let (estado, _, _) = pedir(Method::POST, "/pixel/actualizar", None).await;
    assert_eq!(estado, StatusCode::SERVICE_UNAVAILABLE);
    // Aceptación: 024-A22 (en borrador, el mismo 404 que un código que no existe)
    let (s, cuerpo_borrador) = crudo(&app, Method::GET, &format!("/l/{codigo}/"), None, None, vec![]).await;
    let (s2, cuerpo_inexistente) = crudo(&app, Method::GET, "/l/zzzzzzzz/", None, None, vec![]).await;
    assert_eq!((s, s2), (StatusCode::NOT_FOUND, StatusCode::NOT_FOUND));
    assert_eq!(cuerpo_borrador, cuerpo_inexistente);
    let (_, prueba, _) = pedir(Method::POST, "/prueba", None).await;
    let marca = prueba["marca_prueba"].as_str().unwrap().to_owned();
    // Issue #99: «Se abrió» no se acredita sin abrir la página con el enlace de prueba.
    let (s, sin_visita, _) = pedir(Method::POST, "/comprobaciones/abrio", None).await;
    assert_eq!(
        (s, sin_visita["error"]["codigo"].as_str()),
        (StatusCode::CONFLICT, Some("no_se_puede_comprobar")),
        "{sin_visita}"
    );
    // En borrador, solo la marca firmada de esta campaña activa la medición de prueba.
    let guion = format!("/l/{codigo}/medicion.js");
    let (s, apagado) = crudo(&app, Method::GET, &guion, None, None, vec![]).await;
    assert_eq!(s, StatusCode::OK);
    assert!(!apagado.contains("fbq"));
    let (s, ensayo) = crudo(
        &app,
        Method::GET,
        &format!("{guion}?prueba={marca}"),
        None,
        None,
        vec![],
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert!(ensayo.contains("Etapa_Taller_Entro") && ensayo.contains(r#""prueba":true"#));
    assert!(!ensayo.contains(&marca));
    let (s, html) = crudo(
        &app,
        Method::GET,
        &format!("/l/{codigo}/?prueba={marca}"),
        None,
        None,
        vec![],
    )
    .await;
    // Aceptación: 035-R5
    let descargar = |formato: &str| {
        let (app, admin, url) = (
            app.clone(),
            e.admin.clone(),
            format!("{ruta}/landing/html-final?formato={formato}"),
        );
        async move {
            let (s, cuerpo) = crudo(&app, Method::GET, &url, None, Some(&admin), vec![]).await;
            assert_eq!(s, StatusCode::OK, "{cuerpo}");
            cuerpo
        }
    };
    let aprobada = descargar("html").await;
    let fragmento = descargar("fragmento").await;
    assert_eq!(aprobada, descargar("html").await);
    assert_eq!(fragmento, descargar("fragmento").await);
    assert!(
        fragmento.contains("montaje.js") && fragmento.contains("checkbox") && !fragmento.contains("checked")
    );
    assert_eq!(aprobada.replacen(&fragmento, "", 1), pagina_de_prueba());
    assert_eq!(
        (s, html.as_str()),
        (StatusCode::OK, aprobada.as_str()),
        "con la marca de prueba se abre antes de publicar"
    );
    // Volver a abrirla no repite la anotación.
    let otra = format!("/l/{codigo}/?prueba={marca}");
    assert_eq!(
        crudo(&app, Method::GET, &otra, None, None, vec![]).await.0,
        StatusCode::OK
    );
    let mut tx = plataforma::bd::transaccion_de(&pool, kernel::EmpresaId::desde(e.empresa.parse().unwrap()))
        .await
        .unwrap();
    let aperturas: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM campanas.auditoria WHERE accion = 'comprobar' AND cambios->'despues'->>'clave' = 'abrio'",
    )
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(aperturas, 1, "una sola apertura anotada");
    let (s, _, _) = pedir(Method::POST, "/comprobaciones/abrio", None).await;
    assert_eq!(s, StatusCode::OK, "tras la visita el botón solo la confirma");
    let (_, ficha, _) = pedir(Method::POST, "/comprobaciones/meta", None).await;
    // Aceptación: 024-A5
    assert_eq!(ficha["pasos"]["etiqueta"], "Aprobada · falta comprobar");
    // Aceptación: 024-A6
    let mut de_prueba = registro(&ficha, Uuid::now_v7(), true, "987654321", "Sí");
    de_prueba["marca_prueba"] = json!(marca);
    let (s, r, _) = pedir_como(
        &app,
        None,
        Method::POST,
        &format!("/l/{codigo}/registro"),
        Some(de_prueba.clone()),
    )
    .await;
    assert_eq!(
        (s, r.clone()),
        (StatusCode::ACCEPTED, json!({"estado": "recibido"}))
    );
    assert!(
        leads(
            &pool,
            &emp,
            Uuid::parse_str(de_prueba["registro_id"].as_str().unwrap()).unwrap()
        )
        .await
        .is_empty()
    );
    let (_, ficha, _) = pedir(Method::GET, "", None).await;
    assert_eq!(
        (
            ficha["pasos"]["etiqueta"].as_str(),
            ficha["landing"]["publicada_en"].is_string()
        ),
        (Some("Publicada"), true)
    );
    // El servidor acredita al solicitante de la marca firmada, sin copiar las respuestas en la auditoría.
    {
        let empresa = kernel::EmpresaId::desde(emp.parse().unwrap());
        let mut tx = plataforma::bd::transaccion_de(&pool, empresa).await.unwrap();
        let (solicitante, detalle): (Option<String>, String) = sqlx::query_as(
            "SELECT a.cambios->'despues'->>'solicitado_por', a.cambios::text FROM campanas.auditoria a
             WHERE a.empresa_id = $1 AND a.entidad_id = $2 AND a.accion = 'prueba_recibida'",
        )
        .bind(empresa.valor())
        .bind(id.parse::<Uuid>().unwrap())
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        let creador: Uuid =
            sqlx::query_scalar("SELECT creado_por FROM campanas.campanas WHERE empresa_id = $1 AND id = $2")
                .bind(empresa.valor())
                .bind(id.parse::<Uuid>().unwrap())
                .fetch_one(&mut *tx)
                .await
                .unwrap();
        assert_eq!(solicitante, Some(creador.to_string()));
        assert!(!detalle.contains("987654321") && !detalle.contains("Ana") && !detalle.contains(&marca));
    }
    // Aceptación: 024-A44
    let (s, ficha, _) = pedir(Method::POST, "/publicar", None).await;
    assert_eq!(
        (s, ficha["estado"].as_str()),
        (StatusCode::OK, Some("publicada")),
        "{ficha}"
    );
    // La ficha y los filtros de la lista reflejan el mismo avance sin incluir otras cuentas.
    let cuenta = ficha["cuenta_anuncios_id"].as_str().unwrap();
    let lista = format!("/v1/empresas/{emp}/campanas");
    let filtro = format!(
        "{lista}?buscar=tAlLeR&estado=publicada&marca_id={}&cuenta_id={cuenta}",
        e.marca
    );
    let (s, pagina, _) = pedir_como(&app, Some(&e.admin), Method::GET, &filtro, None).await;
    assert_eq!(s, StatusCode::OK, "{pagina}");
    assert_eq!(pagina["datos"][0]["id"], id);
    assert_eq!(pagina["datos"][0]["pasos_hechos"], 6);
    assert_eq!(pagina["datos"][0]["accion_pendiente"], Value::Null);
    for otro in [
        "buscar=%25".to_owned(),
        format!("marca_id={}", Uuid::now_v7()),
        format!("cuenta_id={}", Uuid::now_v7()),
    ] {
        let (s, r, _) = pedir_como(
            &app,
            Some(&e.admin),
            Method::GET,
            &format!("{lista}?{otro}"),
            None,
        )
        .await;
        assert_eq!(s, StatusCode::OK, "{r}");
        assert_eq!(r["datos"], json!([]));
    }
    // Aceptación: 024-A31 (el guion público no recibe datos del registro ni reporta etapas al CRM).
    let (s, js) = crudo(&app, Method::GET, &guion, None, None, vec![]).await;
    assert_eq!(s, StatusCode::OK);
    assert!(js.contains("Etapa_Taller_Entro"), "{js}");
    assert!(js.contains(r#""prueba":false"#));
    for secreto in [&marca, &emp, &id] {
        assert!(!js.contains(secreto));
    }
    assert!(!js.contains("/etapas") && !js.contains("/*CONFIG*/null"));
    let (s, vacio) = crudo(&app, Method::GET, "/l/no-existe/medicion.js", None, None, vec![]).await;
    assert_eq!(s, StatusCode::OK);
    assert!(!vacio.contains("fbq"));
    let (s, falsa) = crudo(
        &app,
        Method::GET,
        &format!("{guion}?prueba=falsa"),
        None,
        None,
        vec![],
    )
    .await;
    assert_eq!((s, falsa), (StatusCode::OK, vacio));
    let (s, html) = crudo(&app, Method::GET, &format!("/l/{codigo}/"), None, None, vec![]).await;
    assert_eq!((s, html.as_str()), (StatusCode::OK, aprobada.as_str()));

    let (s, pagina) = crudo(
        &app,
        Method::GET,
        &format!("/l/{codigo}/index.html"),
        None,
        None,
        vec![],
    )
    .await;
    assert_eq!((s, pagina.as_str()), (StatusCode::OK, aprobada.as_str()));
    let (s, extra) = crudo(
        &app,
        Method::GET,
        &format!("/l/{codigo}/privado/otro.html"),
        None,
        None,
        vec![],
    )
    .await;
    assert_eq!((s, extra), (StatusCode::NOT_FOUND, cuerpo_inexistente));

    // Aceptación: 024-A58
    let r_id = Uuid::now_v7();
    let mut sin = registro(&ficha, r_id, false, "987654321", "Sí");
    sin["acepta_privacidad"] = json!(false);
    let (s, r, _) = pedir_como(
        &app,
        None,
        Method::POST,
        &format!("/l/{codigo}/registro"),
        Some(sin),
    )
    .await;
    assert_eq!(
        (s, r["error"]["campo"].as_str()),
        (StatusCode::UNPROCESSABLE_ENTITY, Some("acepta_privacidad"))
    );
    assert!(leads(&pool, &emp, r_id).await.is_empty());
    // Aceptación: 024-A76
    // Seguridad: los ids del navegador no sustituyen los que resuelve el código público.
    for campo in ["campana_id", "producto_id", "marca_id"] {
        let mut ajeno = registro(&ficha, r_id, true, "987654321", "Sí");
        ajeno[campo] = json!(Uuid::now_v7());
        let (s, _, _) = pedir_como(
            &app,
            None,
            Method::POST,
            &format!("/l/{codigo}/registro"),
            Some(ajeno),
        )
        .await;
        assert!(matches!(
            s,
            StatusCode::UNPROCESSABLE_ENTITY | StatusCode::BAD_REQUEST
        ));
    }
    assert!(leads(&pool, &emp, r_id).await.is_empty());
    // Aceptación: 024-A25
    let (s, _, _) = pedir_como(
        &app,
        None,
        Method::POST,
        &format!("/l/{codigo}/registro"),
        Some(registro(&ficha, r_id, false, "987654321", "Sí")),
    )
    .await;
    assert_eq!(s, StatusCode::ACCEPTED);
    assert_eq!(leads(&pool, &emp, r_id).await, vec![false]);
    assert!(
        salida(&pool, &emp).await.is_empty(),
        "un parcial no deja filas en la cola de salida"
    );
    // Aceptación: 024-A59 (un intento con otro teléfono no bloquea al titular del parcial).
    let (s, otro, _) = pedir_como(
        &app,
        None,
        Method::POST,
        &format!("/l/{codigo}/registro"),
        Some(registro(&ficha, r_id, true, "912345678", "Sí")),
    )
    .await;
    assert_eq!(s, StatusCode::CONFLICT, "{otro}");
    assert_eq!(otro["error"]["codigo"], "registro_nuevo");
    assert_eq!(leads(&pool, &emp, r_id).await, vec![false]);
    // Aceptación: 024-A24
    // Aceptación: 024-A54
    let (s, _, _) = pedir_como(
        &app,
        None,
        Method::POST,
        &format!("/l/{codigo}/registro"),
        Some(registro(&ficha, r_id, true, "987654321", "Sí")),
    )
    .await;
    assert_eq!(s, StatusCode::ACCEPTED);
    assert_eq!(
        leads(&pool, &emp, r_id).await,
        vec![true],
        "el mismo registro_id completa el mismo lead"
    );
    // Aceptación: 024-A56
    let (s, _, _) = pedir_como(
        &app,
        None,
        Method::POST,
        &format!("/l/{codigo}/registro"),
        Some(registro(&ficha, r_id, true, "987654321", "Sí")),
    )
    .await;
    assert_eq!(s, StatusCode::ACCEPTED);
    assert_eq!(leads(&pool, &emp, r_id).await, vec![true]);
    let filas = salida(&pool, &emp).await;
    let tipos: Vec<&str> = filas.iter().map(|(t, _, _)| t.as_str()).collect();
    assert_eq!(
        tipos,
        vec!["meta_lead", "meta_registro_completo", "registro_completo"],
        "una sola pareja de filas"
    );
    // Aceptación: 024-A38
    // Seguridad: un cambio de Pixel de cuenta no redirige las conversiones que ya están en cola.
    comprobar_pixel_del_registro(&app, &pool, &e, cuenta).await;
    let (_, cerrada, contenido) = filas.iter().find(|(t, _, _)| t == "registro_completo").unwrap();
    assert!(
        *cerrada && !contenido.contains("987654321") && !contenido.contains("Ana"),
        "{contenido}"
    );
    // Aceptación: 024-A59
    let (s, r, _) = pedir_como(
        &app,
        None,
        Method::POST,
        &format!("/l/{codigo}/registro"),
        Some(registro(&ficha, r_id, true, "912345678", "Sí")),
    )
    .await;
    assert_eq!(
        (s, r["error"]["codigo"].as_str()),
        (StatusCode::CONFLICT, Some("registro_nuevo"))
    );
    // Aceptación: 024-A29 024-A30 024-A53
    comprobar_inscripcion(&pool, &emp, r_id).await;
    comprobar_concurrencia(&app, &pool, &emp, &codigo, &ficha).await;
    // Aceptación: 024-A33 (tres leads, dos contactos distintos).
    repetir_por_meta(&pool, &emp, r_id).await;
    let (estado, total, _) = pedir(Method::GET, "", None).await;
    assert_eq!(estado, StatusCode::OK, "{total}");
    assert_eq!(total["contactos_unicos"], 2);
    // Aceptación: 024-A2
    let (s, r, _) = pedir(
        Method::PATCH,
        "",
        Some(json!({"version": ficha["version"], "producto_id": ficha["producto_id"], "nombre": "Otro"})),
    )
    .await;
    assert_eq!(
        (s, r["error"]["codigo"].as_str()),
        (StatusCode::CONFLICT, Some("campana_publicada"))
    );
    // Aceptación: 024-A47 (publicada: editar la pregunta la retira y crea otra)
    let mut cambiadas = preguntas_iniciales();
    for (i, q) in cambiadas.as_array_mut().unwrap().iter_mut().enumerate() {
        q["id"] = ficha["landing"]["preguntas"][i]["id"].clone();
    }
    cambiadas[2]["etiqueta"] = json!("¿Vienes al taller?");
    let (s, nueva, _) = pedir(
        Method::PUT,
        "/landing",
        Some(landing(ficha["version"].as_i64().unwrap(), cambiadas)),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{nueva}");
    assert_ne!(
        id_de(&nueva, "opcion_unica"),
        id_de(&ficha, "opcion_unica"),
        "es otra fila"
    );
    // Aceptación: 024-A50 (la revisión quedó vieja y se sigue sirviendo la aprobada)
    assert_eq!(nueva["pasos"]["actual"], 2);
    let (s, _) = crudo(&app, Method::GET, &format!("/l/{codigo}/"), None, None, vec![]).await;
    assert_eq!(s, StatusCode::OK);
    // Aceptación: 024-A49 (un envío de la página anterior, con la pregunta retirada, se acepta)
    let viejo = Uuid::now_v7();
    let (s, r, _) = pedir_como(
        &app,
        None,
        Method::POST,
        &format!("/l/{codigo}/registro"),
        Some(registro(&ficha, viejo, true, "955555555", "Sí")),
    )
    .await;
    assert_eq!(s, StatusCode::ACCEPTED, "{r}");
    assert_eq!(leads(&pool, &emp, viejo).await, vec![true]);
    // Aceptación: 034-R5 024-A49 024-A50
    editor_local::copiar_publicada(&app, &pool, &e, &ruta, &ficha, &nueva, &aprobada).await;
    // Aceptación: 024-A46
    // La nueva página todavía no pasó por la aprobación. Aunque se suba dos veces se sigue sirviendo la anterior.
    // Aceptación: 035-R6
    let otra = pagina_de_prueba().replace("Taller", "Nuevo taller");
    for _ in 0..2 {
        let (s, _) = crudo(
            &app,
            Method::POST,
            &format!("{ruta}/landing/pagina"),
            Some("text/html"),
            Some(&e.admin),
            otra.as_bytes().to_vec(),
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        assert_eq!(aprobada, descargar("html").await);
        let (s, html) = crudo(&app, Method::GET, &format!("/l/{codigo}/"), None, None, vec![]).await;
        assert_eq!((s, html.as_str()), (StatusCode::OK, aprobada.as_str()));
    }
    let mut tx = plataforma::bd::transaccion_de(&pool, kernel::EmpresaId::desde(emp.parse().unwrap()))
        .await
        .unwrap();
    let subidas: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM campanas.auditoria WHERE accion = 'subir_version' AND entidad_id = $1",
    )
    .bind(id.parse::<Uuid>().unwrap())
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    assert_eq!(subidas, 2, "una por cada contenido distinto");
    tx.commit().await.unwrap();
    // Seguridad: suspender la empresa también retira la página y el enlace de prueba ya firmado.
    let (s, _, _) = comun::pedir(&app, Method::POST, &format!("/v1/empresas/{emp}/suspender"), None).await;
    assert_eq!(s, StatusCode::OK);
    for sufijo in [String::new(), format!("?prueba={marca}")] {
        let (s, cuerpo) = crudo(
            &app,
            Method::GET,
            &format!("/l/{codigo}/{sufijo}"),
            None,
            None,
            vec![],
        )
        .await;
        assert_eq!((s, cuerpo), (StatusCode::NOT_FOUND, cuerpo_borrador.clone()));
    }
    let (s, _, _) = comun::pedir(&app, Method::POST, &format!("/v1/empresas/{emp}/activar"), None).await;
    assert_eq!(s, StatusCode::OK);
    let (s, ficha, _) = pedir(Method::POST, "/terminar", None).await;
    assert_eq!((s, ficha["estado"].as_str()), (StatusCode::OK, Some("terminada")));
    let (s, _) = crudo(&app, Method::GET, &format!("/l/{codigo}/"), None, None, vec![]).await;
    assert_eq!(s, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn sin_sesion_sin_permiso_o_de_otra_empresa_no_se_ve_ni_se_cambia() {
    // Aceptación: 024-A8
    // Seguridad: sin sesión 401, sin campanas:manejar 403, campaña de otra empresa 404.
    let Some((app, _)) = app_con_capturas().await else {
        return;
    };
    let Base { e, campana } = base(&app).await;
    let lista = format!("/v1/empresas/{}/campanas", e.empresa);
    let (s, _, _) = pedir_como(&app, None, Method::GET, &lista, None).await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);
    let (s, l, _) = pedir_como(&app, Some(&e.marketing), Method::GET, &lista, None).await;
    assert_eq!(s, StatusCode::OK, "Marketing ve las campañas: {l}");
    let nueva = json!({"producto_id": campana["producto_id"], "nombre": "X"});
    let (s, _, _) = pedir_como(&app, Some(&e.marketing), Method::POST, &lista, Some(nueva)).await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    let (s, _, _) = pedir_como(&app, Some(&e.atencion), Method::GET, &lista, None).await;
    assert_eq!(
        s,
        StatusCode::FORBIDDEN,
        "Atención al cliente no tiene campanas:ver"
    );
    let otra = equipo(&app).await;
    let ajena = format!(
        "/v1/empresas/{}/campanas/{}",
        otra.empresa,
        campana["id"].as_str().unwrap()
    );
    let (s, _, _) = pedir_como(&app, Some(&otra.admin), Method::GET, &ajena, None).await;
    assert_eq!(
        s,
        StatusCode::NOT_FOUND,
        "la campaña de otra empresa no existe para ella"
    );
    let (s, _, _) = pedir_como(
        &app,
        Some(&otra.admin),
        Method::GET,
        &format!(
            "/v1/empresas/{}/campanas/{}",
            e.empresa,
            campana["id"].as_str().unwrap()
        ),
        None,
    )
    .await;
    assert_eq!(s, StatusCode::NOT_FOUND, "ni entrando por la empresa ajena");
    let (s, _, _) = pedir_como(
        &app,
        Some(&e.gerencia),
        Method::POST,
        &format!("/v1/empresas/{}/anuncios/cuentas", e.empresa),
        Some(json!({"plataforma": "meta", "nombre": "X", "id_externo": "act_9"})),
    )
    .await;
    assert_eq!(s, StatusCode::FORBIDDEN, "solo el Administrador maneja cuentas");
}

#[tokio::test]
async fn el_receptor_responde_404_uniforme_413_y_422_sin_revelar_nada() {
    // Aceptación: 024-A28
    // Aceptación: 024-A31
    let Some((app, _)) = app_con_capturas().await else {
        return;
    };
    let cuerpo = json!({"registro_id": Uuid::now_v7(), "paso": 1, "completo": false, "respuestas": {},
        "consentimiento_version": "v1", "acepta_privacidad": true});
    let (s, a, _) = pedir_como(
        &app,
        None,
        Method::POST,
        "/l/zzzzzzzz/registro",
        Some(cuerpo.clone()),
    )
    .await;
    let (s2, b, _) = pedir_como(&app, None, Method::POST, "/l/abc%25def/registro", Some(cuerpo)).await;
    assert_eq!((s, s2), (StatusCode::NOT_FOUND, StatusCode::NOT_FOUND));
    assert_eq!(a, b, "el mismo cuerpo para todo lo que no existe");
    let grande = vec![b'a'; 17 * 1024];
    let (s, _) = crudo(
        &app,
        Method::POST,
        "/l/zzzzzzzz/registro",
        Some("application/json"),
        None,
        grande,
    )
    .await;
    assert_eq!(s, StatusCode::PAYLOAD_TOO_LARGE);
    let (s, _) = crudo(
        &app,
        Method::POST,
        "/l/zzzzzzzz/etapas",
        Some("application/json"),
        None,
        b"{}".to_vec(),
    )
    .await;
    assert_eq!(s, StatusCode::NOT_FOUND, "no existe POST /l/{{codigo}}/etapas");
}

/// Representa el formulario de Meta de A83, con sus preguntas en un paso y sin archivo de página.
fn formulario_meta(version: i64, mut preguntas: Value) -> Value {
    preguntas[2]["paso"] = json!(1);
    let mut datos = landing(version, preguntas);
    datos["registro"] = json!("formulario");
    datos["filtro"] = json!(false);
    datos
}

/// El bloqueo de la campaña serializa publicar y editar. Reintentar tras un conflicto ya debe retirar la pregunta.
#[tokio::test]
async fn publicar_y_editar_a_la_vez_conserva_la_historia_de_la_pregunta() {
    // Aceptación: 024-A62 024-A83
    let Some((app, pool)) = app_con_capturas().await else {
        return;
    };
    let Base { e, campana } = base(&app).await;
    let ruta = format!(
        "/v1/empresas/{}/campanas/{}",
        e.empresa,
        campana["id"].as_str().unwrap()
    );
    let ruta_landing = format!("{ruta}/landing");
    let publicar = format!("{ruta}/publicar");
    let (s, ficha, _) = pedir_como(
        &app,
        Some(&e.admin),
        Method::PUT,
        &ruta_landing,
        Some(formulario_meta(1, preguntas_iniciales())),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{ficha}");
    let original = id_de(&ficha, "opcion_unica");
    let mut preguntas = preguntas_iniciales();
    for (i, q) in preguntas.as_array_mut().unwrap().iter_mut().enumerate() {
        q["id"] = ficha["landing"]["preguntas"][i]["id"].clone();
    }
    preguntas[2]["etiqueta"] = json!("¿Asistes?");
    let editar = |v| {
        pedir_como(
            &app,
            Some(&e.admin),
            Method::PUT,
            &ruta_landing,
            Some(formulario_meta(v, preguntas.clone())),
        )
    };
    let (alta, edicion) = tokio::join!(
        pedir_como(&app, Some(&e.admin), Method::POST, &publicar, None),
        editar(ficha["version"].as_i64().unwrap())
    );
    assert_eq!(alta.0, StatusCode::OK, "{}", alta.1);
    let gano_publicar = edicion.0 == StatusCode::CONFLICT;
    let actual = if gano_publicar {
        assert_eq!(edicion.1["error"]["codigo"], "conflicto_version");
        editar(alta.1["version"].as_i64().unwrap()).await
    } else {
        edicion
    };
    assert_eq!(actual.0, StatusCode::OK, "{}", actual.1);
    assert_eq!(original != id_de(&actual.1, "opcion_unica"), gano_publicar);
    let mut tx = plataforma::bd::transaccion_de(&pool, kernel::EmpresaId::desde(e.empresa.parse().unwrap()))
        .await
        .unwrap();
    let (texto, retirada): (String, bool) = sqlx::query_as(
        "SELECT pregunta, retirada_en IS NOT NULL FROM campanas.formulario_preguntas WHERE id = $1",
    )
    .bind(original.parse::<Uuid>().unwrap())
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    assert_eq!(retirada, gano_publicar);
    assert_eq!(texto, if gano_publicar { "¿Vienes?" } else { "¿Asistes?" });
    let url = format!("/l/{}/", campana["codigo"].as_str().unwrap());
    assert_eq!(
        crudo(&app, Method::GET, &url, None, None, vec![]).await.0,
        StatusCode::NOT_FOUND
    );
}

/// Dos campañas recientes de otra marca no deben ocultar páginas anteriores de la marca asignada.
#[tokio::test]
async fn la_pagina_cuenta_solo_campanas_visibles() {
    // Seguridad: el cursor de la lista solo identifica campañas que la persona puede ver.
    let Some((app, _)) = app_con_capturas().await else {
        return;
    };
    let Base { e, campana } = base(&app).await;
    let base = format!("/v1/empresas/{}", e.empresa);
    let correo = comun::correo("lector");
    let usuario = comun::agregar(&app, &e.empresa, &correo, "Marketing").await;
    let token = format!("persona:{correo}");
    let (s, r, _) = comun::pedir(
        &app,
        Method::PUT,
        &format!("{base}/usuarios/{usuario}/marcas"),
        Some(json!({"marcas":[e.marca]})),
    )
    .await;
    assert!(s.is_success(), "{s} {r}");
    let (s, m, _) = comun::pedir(
        &app,
        Method::POST,
        &format!("{base}/marcas"),
        Some(json!({"nombre":"Privada","nombre_corto":"Privada","color":"#112233"})),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED, "{m}");
    let inicia = (time::OffsetDateTime::now_utc() + time::Duration::days(30))
        .format(&time::format_description::well_known::Rfc3339)
        .unwrap();
    let (s,p,_) = pedir_como(&app,Some(&e.gerencia),Method::POST,&format!("{base}/eventos"),
        Some(json!({"marca_id":m["id"],"nombre":"Evento privado","precio_centimos":5000,"moneda":"PEN",
                    "porcentaje_separacion":50,"fecha":{"inicia_en":inicia,"modalidad":"presencial","lugar":"Lima","cupos":10}}))).await;
    assert_eq!(s, StatusCode::CREATED, "{p}");
    let mut visible = Value::Null;
    for (nombre, producto) in [
        ("Otra visible", &campana["producto_id"]),
        ("Oculta A", &p["producto_id"]),
        ("Oculta B", &p["producto_id"]),
    ] {
        let (s, nueva, _) = pedir_como(
            &app,
            Some(&e.admin),
            Method::POST,
            &format!("{base}/campanas"),
            Some(json!({"nombre":nombre,"producto_id":producto})),
        )
        .await;
        assert_eq!(s, StatusCode::CREATED, "{nueva}");
        if nombre == "Otra visible" {
            visible = nueva["id"].clone();
        } else {
            // Seguridad: el historial de diseños tampoco revela campañas de otra marca de la misma empresa.
            let ruta = format!(
                "{base}/campanas/{}/landing/disenos",
                nueva["id"].as_str().unwrap()
            );
            assert_eq!(
                pedir_como(&app, Some(&token), Method::GET, &ruta, None).await.0,
                StatusCode::NOT_FOUND
            );
        }
    }
    let ruta = format!("{base}/campanas?limite=1");
    let (s, primera, _) = pedir_como(&app, Some(&token), Method::GET, &ruta, None).await;
    assert_eq!(s, StatusCode::OK, "{primera}");
    assert_eq!(primera["datos"][0]["id"], visible, "{primera}");
    assert_eq!(primera["siguiente"], visible);
    assert_eq!(primera["datos"][0]["pasos_hechos"], 0);
    assert_eq!(primera["datos"][0]["accion_pendiente"], "pagina");
    let privada = m["id"].as_str().unwrap();
    let (s, ocultas, _) = pedir_como(
        &app,
        Some(&token),
        Method::GET,
        &format!("{ruta}&marca_id={privada}"),
        None,
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(ocultas["datos"], json!([]));
    let ruta = format!("{ruta}&cursor={}", visible.as_str().unwrap());
    let (s, segunda, _) = pedir_como(&app, Some(&token), Method::GET, &ruta, None).await;
    assert_eq!(s, StatusCode::OK, "{segunda}");
    assert_eq!(segunda["datos"][0]["id"], campana["id"]);
    assert!(segunda["siguiente"].is_null());
}

/// Una segunda página en borrador exige aprobar y comprobar esa versión antes de ponerla en línea.
#[tokio::test]
async fn cambiar_el_html_no_hereda_la_publicacion_de_la_primera_version() {
    // Aceptación: 024-A4
    let Some((app, pool)) = app_con_capturas().await else {
        return;
    };
    let Base { e, campana } = base(&app).await;
    let ruta = format!(
        "/v1/empresas/{}/campanas/{}",
        e.empresa,
        campana["id"].as_str().unwrap()
    );
    let pagina = format!("{ruta}/landing/pagina");
    let subir = |html| {
        crudo(
            &app,
            Method::POST,
            &pagina,
            Some("text/html"),
            Some(&e.admin),
            html,
        )
    };
    let (s, mut ficha, _) = pedir_como(
        &app,
        Some(&e.admin),
        Method::PUT,
        &format!("{ruta}/landing"),
        Some(landing(1, preguntas_iniciales())),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{ficha}");
    assert_eq!(subir(pagina_de_prueba().into()).await.0, StatusCode::OK);
    for paso in [
        "landing/revision",
        "pasos/enlace",
        "pasos/aprobar",
        "abrir",
        "comprobaciones/abrio",
        "comprobaciones/meta",
        "prueba",
    ] {
        if paso == "abrir" {
            // Issue #99: la apertura la anota la portada servida con el enlace de prueba.
            let (_, p, _) = pedir_como(
                &app,
                Some(&e.admin),
                Method::POST,
                &format!("{ruta}/prueba"),
                None,
            )
            .await;
            let codigo = campana["codigo"].as_str().unwrap();
            let url = format!("/l/{codigo}/?prueba={}", p["marca_prueba"].as_str().unwrap());
            assert_eq!(
                crudo(&app, Method::GET, &url, None, None, vec![]).await.0,
                StatusCode::OK
            );
            continue;
        }
        let (s, respuesta, _) = pedir_como(
            &app,
            Some(&e.admin),
            Method::POST,
            &format!("{ruta}/{paso}"),
            None,
        )
        .await;
        assert_eq!(s, StatusCode::OK, "{paso} {respuesta}");
        if paso == "prueba" {
            let mut datos = registro(&ficha, Uuid::now_v7(), true, "987654321", "Sí");
            datos["marca_prueba"] = respuesta["marca_prueba"].clone();
            let url = format!("/l/{}/registro", campana["codigo"].as_str().unwrap());
            let (s, r, _) = pedir_como(&app, None, Method::POST, &url, Some(datos)).await;
            assert_eq!(s, StatusCode::ACCEPTED, "{r}");
        } else {
            ficha = respuesta;
        }
    }
    let (_, antes, _) = pedir_como(&app, Some(&e.admin), Method::GET, &ruta, None).await;
    assert_eq!(antes["pasos"]["actual"], 7);
    let (s, respuesta) = subir(pagina_de_prueba().replace("Taller", "Taller nuevo").into()).await;
    assert_eq!(s, StatusCode::OK, "{respuesta}");
    let nueva: Value = serde_json::from_str(&respuesta).unwrap();
    assert_eq!(nueva["pasos"]["actual"], 2);
    // Aceptación: 039-R3
    assert!(antes["landing"]["edicion_id"].is_string());
    assert_ne!(nueva["landing"]["edicion_id"], antes["landing"]["edicion_id"]);
    assert_eq!(antes["landing"]["pagina_aprobada"], true);
    assert_eq!(nueva["landing"]["pagina_aprobada"], false);
    assert_eq!(nueva["landing"]["tiene_montaje_aprobado"], true);
    // Una revisión empezada sobre el primer archivo termina cuando el segundo ya ocupa su lugar.
    {
        use campanas_application::{ErrorGuardar, GuardarCampanas, ports::RevisionDePagina};
        let empresa = kernel::EmpresaId::desde(e.empresa.parse().unwrap());
        let id = kernel::CampanaId::desde(campana["id"].as_str().unwrap().parse().unwrap());
        let mut tx = plataforma::bd::transaccion_de(&pool, empresa).await.unwrap();
        let archivo: Uuid = sqlx::query_scalar(
            "SELECT archivo_aprobado_id FROM campanas.landings WHERE empresa_id = $1 AND campana_id = $2",
        )
        .bind(empresa.valor())
        .bind(id.valor())
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        tx.commit().await.unwrap();
        let obsoleta = RevisionDePagina {
            version_generada: None,
            subida: None,
            trabajo: None,
            huella_generacion: None,
            archivo,
            estado: "sin_hallazgos",
            huella: "0".repeat(64),
            ahora: time::OffsetDateTime::now_utc(),
        };
        let guardar = campanas_outbound::EscrituraCampanasPg::nuevo(pool.clone());
        let r = guardar
            .revisar(&kernel::Autor::sistema(), empresa, id, &obsoleta)
            .await;
        assert!(matches!(r, Err(ErrorGuardar::Version)));
    }

    let (s, error, _) = pedir_como(
        &app,
        Some(&e.admin),
        Method::POST,
        &format!("{ruta}/publicar"),
        None,
    )
    .await;
    assert_eq!(
        (s, error["error"]["codigo"].as_str()),
        (StatusCode::CONFLICT, Some("falta_para_publicar"))
    );
    let (_, final_, _) = pedir_como(&app, Some(&e.admin), Method::GET, &ruta, None).await;
    assert_eq!(final_["estado"], "borrador");
    assert!(final_["landing"]["publicada_en"].is_null());
}

/// Si el rol no puede leer la ficha devuelta, una operación rechazada tampoco debe escribirla.
#[tokio::test]
async fn un_403_al_devolver_la_ficha_no_deja_campanas_guardadas() {
    // Seguridad: el rol tiene ambos permisos de escritura y carece del de lectura.
    let Some((app, _)) = app_con_capturas().await else {
        return;
    };
    let Base { e, campana } = base(&app).await;
    let raiz = format!("/v1/empresas/{}", e.empresa);
    let rol = comun::rol(&app, &e.empresa, "Gerencia").await;
    let (s, r, _) = pedir_como(
        &app,
        Some(&e.admin),
        Method::PUT,
        &format!("{raiz}/roles/{rol}/permisos"),
        Some(json!({"version":1, "permisos":["campanas:manejar","campanas:publicar"]})),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{r}");
    let lista = format!("{raiz}/campanas");
    let nueva = json!({"producto_id":campana["producto_id"], "nombre":"Intento"});
    for _ in 0..2 {
        let (s, _, _) = pedir_como(&app, Some(&e.gerencia), Method::POST, &lista, Some(nueva.clone())).await;
        assert_eq!(s, StatusCode::FORBIDDEN);
    }
    let ruta = format!("{lista}/{}", campana["id"].as_str().unwrap());
    let (s, _, _) = pedir_como(
        &app,
        Some(&e.gerencia),
        Method::POST,
        &format!("{ruta}/publicar"),
        None,
    )
    .await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    let (s, l, _) = pedir_como(&app, Some(&e.admin), Method::GET, &lista, None).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(l["datos"].as_array().unwrap().len(), 1);
    assert_eq!(l["datos"][0]["estado"], "borrador");
}

/// El trabajador usa su reserva real sobre PostgreSQL, con tiempo acotado para detectar si se detuvo.
async fn esperar_generacion(app: &Router, token: &str, ruta: &str) -> Value {
    for _ in 0..80 {
        let (s, t, _) = pedir_como(app, Some(token), Method::GET, ruta, None).await;
        assert_eq!(s, StatusCode::OK, "{t}");
        if matches!(t["estado"].as_str(), Some("terminado" | "fallido" | "cancelado")) {
            return t;
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    Value::Null
}

/// Aceptación: 033-R11. Genera y corrige un diseño en otra campaña sin sustituir la portada ni publicar las notas.
async fn comprobar_portada_original(app: &Router) {
    let Base { e, campana } = base(app).await;
    let c = format!(
        "/v1/empresas/{}/campanas/{}",
        e.empresa,
        campana["id"].as_str().unwrap()
    );
    let recursos = format!("/v1/empresas/{}/marcas/{}/recursos", e.empresa, e.marca);
    let (s, ponente, _) = pedir_como(
        app,
        Some(&e.admin),
        Method::POST,
        &recursos,
        Some(json!({"tipo":"ponente","nombre":"Ana","texto":"Docente del taller","tiene_permiso":true})),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED, "{ponente}");
    let (s, ficha, _) = pedir_como(
        app,
        Some(&e.admin),
        Method::PUT,
        &format!("{c}/landing"),
        Some(landing(1, preguntas_iniciales())),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{ficha}");
    let ruta = format!("{c}/generaciones");
    let textos: Value =
        serde_json::from_str(include_str!("../../../specs/033-revision-local/portada.json")).unwrap();
    let indicaciones = format!("Estilos: energia\n{}", json!({"portada":textos}));
    let mut destino = ruta.clone();
    for pedido in [
        json!({"clave":Uuid::now_v7(),"ponentes":[ponente["id"]],"indicaciones":indicaciones}),
        json!({"clave":Uuid::now_v7(),"indicaciones":"Nota interna de la campaña de ensayo"}),
    ] {
        let (s, trabajo, _) = pedir_como(app, Some(&e.admin), Method::POST, &destino, Some(pedido)).await;
        assert_eq!(s, StatusCode::ACCEPTED, "{trabajo}");
        let consulta = format!("{ruta}/{}", trabajo["id"].as_str().unwrap());
        let fin = esperar_generacion(app, &e.admin, &consulta).await;
        assert_eq!(fin["estado"], "terminado", "{fin}");
        let (s, pagina) = crudo(
            app,
            Method::GET,
            &format!("{c}/landing/vista-previa"),
            None,
            Some(&e.admin),
            vec![],
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        for marca in [
            "portada-original",
            "Docente del taller",
            "PEN 50.00",
            "data-seccion=\"problema\"",
            "data-seccion=\"metodo\"",
        ] {
            assert!(pagina.contains(marca), "Falta {marca}");
        }
        assert!(!pagina.contains("Nota interna") && !pagina.contains("data-seccion=\"galeria\""));
        destino = format!("{consulta}/cambios");
    }
}

/// Prueba la edición, reserva y publicación con la misma API, dos sesiones y una campaña ajena.
#[tokio::test]
async fn generador_local_entrega_el_paquete_y_reserva_la_publicacion_al_equipo() {
    let Some(pool) = comun::pool_migrado().await else {
        return;
    };
    let dir = std::env::temp_dir().join(format!("generador-{}", Uuid::now_v7()));
    let keycloak = comun::keycloak().await;
    let render = render::direccion().await.unwrap();
    let configurar = |aviso| {
        crm_api::aplicacion_completa(
            pool.clone(),
            std::time::Duration::from_secs(10),
            keycloak.clone(),
            Some(dir.clone()),
            plataforma::config::Invitaciones::default(),
            &plataforma::config::Captacion {
                generador_local: true,
                render: Some((render.clone(), std::time::Duration::from_secs(15))),
                intervalo_salida: None,
                ..Default::default()
            },
            aviso,
        )
        .unwrap()
    };
    let (app, _) = configurar(None);
    let Base { e, campana } = base(&app).await;
    let codigo = campana["codigo"].as_str().unwrap();
    let c = format!(
        "/v1/empresas/{}/campanas/{}",
        e.empresa,
        campana["id"].as_str().unwrap()
    );
    let recursos = format!("/v1/empresas/{}/marcas/{}/recursos", e.empresa, e.marca);
    let (s, ponente, _) = pedir_como(
        &app,
        Some(&e.admin),
        Method::POST,
        &recursos,
        Some(json!({"tipo":"ponente","nombre":"Ana","texto":"Docente del taller","tiene_permiso":true})),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED, "{ponente}");
    let (s, ficha, _) = pedir_como(
        &app,
        Some(&e.admin),
        Method::PUT,
        &format!("{c}/landing"),
        Some(landing(1, preguntas_iniciales())),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{ficha}");
    let ruta = format!("{c}/generaciones");
    // Aceptación: 033-R5 033-R6 033-R7 033-R12
    // Seguridad: la lista autorizada siempre es de una marca y omite permisos revocados.
    let empresa = kernel::EmpresaId::desde(e.empresa.parse().unwrap());
    let mut tx = plataforma::bd::transaccion_de(&pool, empresa).await.unwrap();
    sqlx::query(
        "INSERT INTO anuncios.recursos (empresa_id,marca_id,tipo,nombre,tiene_permiso)
        VALUES ($1,$2,'referencia','alquimiayriqueza',true),($1,$2,'referencia','ejemplo',true),($1,$2,'referencia','privada',false),
        ($1,$2,'referencia','sistemadealtorendimientorenaser',true),($1,$2,'referencia','renaserexperiencejulioaqp',true)",
    )
    .bind(empresa.valor())
    .bind(e.marca.parse::<Uuid>().unwrap())
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    for extra in [
        json!({"referencias":[{"referencia":"privada","modo":"modelo"}]}),
        json!({"referencias":[{"referencia":"otra","modo":"modelo"}]}),
        json!({"referencias":[{"referencia":"http://127.0.0.1","modo":"modelo"}]}),
        json!({"videos":[ponente["id"]]}),
    ] {
        let mut datos = extra;
        datos["clave"] = json!(Uuid::now_v7());
        datos["ponentes"] = json!([ponente["id"]]);
        let (s, r, _) = pedir_como(&app, Some(&e.admin), Method::POST, &ruta, Some(datos)).await;
        assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{r}");
    }
    let pedido = json!({"clave":Uuid::now_v7(),"ponentes":[ponente["id"]],"indicaciones":"Estilos: energia","referencias":[{"referencia":"ejemplo","modo":"modelo"}]});
    // Aceptación: 031-R1
    // Seguridad: ni una sesión sin permiso ni una ajena generan archivos.
    let ajeno = equipo(&app).await;
    for (usuario, esperado) in [
        (None, StatusCode::UNAUTHORIZED),
        (Some(&e.marketing), StatusCode::FORBIDDEN),
        (Some(&ajeno.admin), StatusCode::NOT_FOUND),
    ] {
        let (s, r, _) = pedir_como(
            &app,
            usuario.map(String::as_str),
            Method::POST,
            &ruta,
            Some(pedido.clone()),
        )
        .await;
        assert_eq!(s, esperado, "{r}");
    }
    let correo = comun::correo("coordinacion");
    comun::agregar(&app, &e.empresa, &correo, "Coordinación de marketing").await;
    let coord = format!("persona:{correo}");
    let (s, trabajo, _) = pedir_como(&app, Some(&coord), Method::POST, &ruta, Some(pedido.clone())).await;
    assert_eq!(s, StatusCode::ACCEPTED, "{trabajo}");
    let (s, otro, _) = pedir_como(&app, Some(&coord), Method::POST, &ruta, Some(pedido.clone())).await;
    assert_eq!(s, StatusCode::ACCEPTED, "{otro}");
    assert_eq!(trabajo["id"], otro["id"]);
    let recuperar = format!("{ruta}?clave={}", pedido["clave"].as_str().unwrap());
    let (s, repuesta, _) = pedir_como(&app, Some(&coord), Method::GET, &recuperar, None).await;
    assert_eq!(s, StatusCode::OK, "{repuesta}");
    assert_eq!(repuesta, trabajo);
    let (s, _, _) = pedir_como(&app, Some(&e.admin), Method::GET, &recuperar, None).await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    let t = format!("{ruta}/{}", trabajo["id"].as_str().unwrap());
    let (s, r, _) = pedir_como(&app, Some(&e.admin), Method::POST, &format!("{t}/cancelar"), None).await;
    assert_eq!(s, StatusCode::OK, "{r}");
    assert_eq!(r["estado"], "cancelado");
    let (s, r, _) = pedir_como(
        &app,
        Some(&e.admin),
        Method::POST,
        &format!("{t}/reintentar"),
        Some(json!({"clave":Uuid::now_v7()})),
    )
    .await;
    assert_eq!(s, StatusCode::ACCEPTED, "{r}");
    let t = format!("{ruta}/{}", r["id"].as_str().unwrap());
    // Aceptación: 031-R2
    for ids in [
        json!([]),
        json!([Uuid::now_v7()]),
        json!([ponente["id"], ponente["id"]]),
    ] {
        let (s, r, _) = pedir_como(
            &app,
            Some(&e.admin),
            Method::POST,
            &ruta,
            Some(json!({"clave":Uuid::now_v7(),"ponentes":ids})),
        )
        .await;
        assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{r}");
    }
    // Segundo pedido sobre la misma edición. Cuando llegue su turno ya habrá cambiado la página.
    let (s, anterior, _) = pedir_como(
        &app,
        Some(&e.admin),
        Method::POST,
        &ruta,
        Some(json!({"clave":Uuid::now_v7(),"ponentes":[ponente["id"]]})),
    )
    .await;
    assert_eq!(s, StatusCode::ACCEPTED, "{anterior}");
    let previo = format!("{ruta}/{}", anterior["id"].as_str().unwrap());
    // Revocación antes de que el trabajador tome el pedido.
    let (s, revocado, _) = pedir_como(
        &app,
        Some(&e.admin),
        Method::POST,
        &recursos,
        Some(json!({"tipo":"ponente","nombre":"Renzo","texto":"Taller","tiene_permiso":true})),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED, "{revocado}");
    let (s, pendiente, _) = pedir_como(
        &app,
        Some(&e.admin),
        Method::POST,
        &ruta,
        Some(json!({"clave":Uuid::now_v7(),"ponentes":[revocado["id"]]})),
    )
    .await;
    assert_eq!(s, StatusCode::ACCEPTED, "{pendiente}");
    let (s, imagen, _) = pedir_como(
        &app,
        Some(&coord),
        Method::POST,
        &format!("{c}/fotos-ia"),
        Some(json!({"clave":Uuid::now_v7(),"ponente_id":revocado["id"],"cantidad":1})),
    )
    .await;
    assert_eq!(s, StatusCode::ACCEPTED, "{imagen}");
    let empresa = kernel::EmpresaId::desde(e.empresa.parse().unwrap());
    let mut tx = plataforma::bd::transaccion_de(&pool, empresa).await.unwrap();
    sqlx::query("UPDATE anuncios.recursos SET tiene_permiso=false WHERE empresa_id=$1 AND id=$2")
        .bind(empresa.valor())
        .bind(revocado["id"].as_str().unwrap().parse::<Uuid>().unwrap())
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let (cerrar, aviso) = tokio::sync::watch::channel(false);
    let (app, trabajador) = configurar(Some(aviso));
    // Aceptación: 031-R3
    let fin = esperar_generacion(&app, &e.admin, &t).await;
    assert_eq!(fin["estado"], "terminado", "{fin}");
    assert_eq!(fin["etapa"], "listo");
    let obsoleto = esperar_generacion(&app, &e.admin, &previo).await;
    assert_eq!(obsoleto["estado"], "fallido", "{obsoleto}");
    let sin_permiso = esperar_generacion(
        &app,
        &coord,
        &format!("{ruta}/{}", pendiente["id"].as_str().unwrap()),
    )
    .await;
    assert_eq!(sin_permiso["estado"], "fallido", "{sin_permiso}");
    let foto_revocada = esperar_generacion(
        &app,
        &coord,
        &format!("{ruta}/{}", imagen["id"].as_str().unwrap()),
    )
    .await;
    assert_eq!(foto_revocada["estado"], "fallido", "{foto_revocada}");
    assert_eq!(foto_revocada["motivo"], sin_permiso["motivo"]);
    assert!(foto_revocada["archivos"].as_array().is_none_or(Vec::is_empty));
    assert!(
        sin_permiso["motivo"]
            .as_str()
            .unwrap()
            .contains("permiso vigente")
    );
    let (s, zip) = crudo(
        &app,
        Method::GET,
        &format!("{c}/landing/descargar"),
        None,
        Some(&e.admin),
        vec![],
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert!(zip.starts_with("PK") && zip.contains("_fuentes/informe.json"));
    // Aceptación: 033-R1 033-R3 033-R4
    assert!(zip.contains(r#""alcance":"pagina""#) && zip.contains(r#""navegador":"medido""#));
    for control in [
        "cuestionario_calificado",
        "cuestionario_no_calificado",
        "casilla_paso_1",
        "registro_nuevo",
        "telefono_corregido",
        "crm",
        "pasado",
        "pagina-390.png",
        "pagina-1440.png",
        "molde-390.png",
        "molde-1440.png",
        "renaserexperiencejulioaqp",
        "sistemadealtorendimientorenaser",
    ] {
        assert!(zip.contains(control), "{control}");
    }
    assert!(!zip.contains("Persona de prueba"));
    let vista = format!("{c}/landing/vista-previa");
    let (s, portada) = crudo(&app, Method::GET, &vista, None, Some(&e.admin), vec![]).await;
    assert_eq!(s, StatusCode::OK);
    assert!(
        portada.contains("Taller de prueba")
            && portada.contains("Docente del taller")
            && portada.contains("rn-energia")
            && portada.contains("Escuela")
            && portada.contains("PEN 50.00")
    );
    let (s, gracias) = crudo(
        &app,
        Method::GET,
        &format!("{vista}?pagina=gracias"),
        None,
        Some(&e.admin),
        vec![],
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert!(gracias.contains("data-kit=\"gracias\""));
    // Aceptación: 037-R1 037-R3 037-R5
    // Seguridad: una cuenta ajena no guarda ni lee el ZIP, y el HTML descargado queda aislado.
    let primera = disenos::primera(&app, &e, &ajeno, &c, &portada).await;
    // Aceptación: 031-R4
    for paso in ["pasos/enlace", "pasos/aprobar"] {
        let (s, r, _) = pedir_como(&app, Some(&e.admin), Method::POST, &format!("{c}/{paso}"), None).await;
        assert_eq!(s, StatusCode::OK, "{r}");
    }
    let (_, prueba, _) = pedir_como(&app, Some(&e.admin), Method::POST, &format!("{c}/prueba"), None).await;
    let marca = prueba["marca_prueba"].as_str().unwrap();
    let publico = |ruta: &str| format!("/l/{codigo}/{ruta}?prueba={marca}");
    // Aceptación: 038-S3
    let (s, publicada) = crudo(&app, Method::GET, &publico(""), None, None, vec![]).await;
    assert_eq!(s, StatusCode::OK);
    assert!(publicada.contains(r#"data-kit="estilos""#) && publicada.contains(r#"data-kit="carrusel""#));
    assert!(
        portada.contains("<style>") && portada.contains("data:font/woff2") && !portada.contains("<script")
    );
    dominios::activos_del_kit(&app, codigo, marca, &zip).await;
    for ruta in ["registro/", "gracias/", "privacidad/"] {
        let (s, p) = crudo(&app, Method::GET, &publico(ruta), None, None, vec![]).await;
        assert_eq!(s, StatusCode::OK, "{ruta}");
        if ruta == "registro/" {
            assert!(p.contains("name=\"acepta_privacidad\" required"));
        }
    }
    for ruta in [
        "_fuentes/informe.json",
        "_fuentes/vistas/index.html",
        "_fuentes/tema.css",
        "../index.html",
        "%2e%2e/index.html",
    ] {
        assert_eq!(
            crudo(&app, Method::GET, &publico(ruta), None, None, vec![])
                .await
                .0,
            StatusCode::NOT_FOUND
        );
    }
    // Aceptación: 034-R1 034-R2 034-R3 034-R8
    // Seguridad: las reglas manuales requieren edición y no admiten recursos externos.
    editor_local::ajustar(&app, &e, &ajeno.admin, &c).await;
    // Los ajustes incrementan la versión. La siguiente generación solo reemplaza el archivo.
    let (s, ajustada, _) = pedir_como(
        &app,
        Some(&e.admin),
        Method::GET,
        &format!("{c}/landing/disenos"),
        None,
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(ajustada["version"], primera["version"].as_i64().unwrap() + 1);
    assert_eq!(ajustada["edicion_id"], primera["edicion_id"]);
    let (s, r, _) = pedir_como(
        &app,
        Some(&coord),
        Method::POST,
        &format!("{t}/cambios"),
        Some(json!({"clave":Uuid::now_v7(),"indicaciones":"Estilos: claros,premium"})),
    )
    .await;
    assert_eq!(s, StatusCode::ACCEPTED, "{r}");
    let fin = esperar_generacion(&app, &coord, &format!("{ruta}/{}", r["id"].as_str().unwrap())).await;
    assert_eq!(fin["estado"], "terminado", "{fin}");
    let (_, actual) = crudo(&app, Method::GET, &vista, None, Some(&e.admin), vec![]).await;
    assert!(actual.contains("class=\"rn-claros "));
    assert!(actual.contains("<style data-rn-ajustes>:root:root{--rn-acento:#abcdef}"));
    assert!(actual.contains("h1{font-size:42px !important}"));
    let (_, vigente) = crudo(&app, Method::GET, &publico(""), None, None, vec![]).await;
    // Aceptación: 037-R2
    disenos::segunda(&app, &e, &c, &ajustada).await;
    assert!(vigente == publicada);
    // Simula una caída tras confirmar el primer ZIP, antes de cerrar su reserva. La nueva edición debe seguir intacta.
    let id_inicial = t.rsplit('/').next().unwrap().parse::<Uuid>().unwrap();
    let mut tx = plataforma::bd::transaccion_de(&pool, empresa).await.unwrap();
    let filas=sqlx::query("UPDATE ia.ia_trabajos SET estado='en_curso', terminado_en=NULL, abandonos=3, intentos=4,
        arrendado_hasta=now()-interval '1 second', resultado=jsonb_set(resultado,'{etapa}',to_jsonb('exportando'::text))
        WHERE empresa_id=$1 AND id=$2 AND estado='terminado'")
        .bind(empresa.valor()).bind(id_inicial).execute(&mut *tx).await.unwrap();
    assert_eq!(filas.rows_affected(), 1);
    tx.commit().await.unwrap();
    let recuperado = esperar_generacion(&app, &e.admin, &t).await;
    assert_eq!(recuperado["estado"], "terminado", "{recuperado}");
    let (_, tras_recuperar) = crudo(&app, Method::GET, &vista, None, Some(&e.admin), vec![]).await;
    assert!(actual == tras_recuperar);
    let mut tx = plataforma::bd::transaccion_de(&pool, empresa).await.unwrap();
    let entregas: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM campanas.auditoria WHERE empresa_id=$1 AND accion='generar_pagina'
        AND cambios->'despues'->>'trabajo_id'=$2::uuid::text",
    )
    .bind(empresa.valor())
    .bind(id_inicial)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    assert_eq!(entregas, 1);
    tx.commit().await.unwrap();
    // Aceptación: 033-R7. Un molde autorizado sin captura permite entregar sin comparación de parecido.
    let (s, sin_molde, _) = pedir_como(
        &app,
        Some(&e.admin),
        Method::POST,
        &ruta,
        Some(json!({"clave":Uuid::now_v7(),"ponentes":[ponente["id"]],
                    "referencias":[{"referencia":"alquimiayriqueza","modo":"modelo"}]})),
    )
    .await;
    assert_eq!(s, StatusCode::ACCEPTED, "{sin_molde}");
    let resultado = esperar_generacion(
        &app,
        &e.admin,
        &format!("{ruta}/{}", sin_molde["id"].as_str().unwrap()),
    )
    .await;
    assert_eq!(resultado["estado"], "terminado", "{resultado}");
    assert!(
        resultado["avisos"]
            .to_string()
            .contains("Se omitió la comparación")
    );
    let (_, contenido) = crudo(
        &app,
        Method::GET,
        &format!("{c}/landing/descargar"),
        None,
        Some(&e.admin),
        vec![],
    )
    .await;
    assert!(contenido.contains(r#""id":"molde""#));
    assert!(!contenido.contains("molde-390.png") && !contenido.contains(r#""id":"parecido""#));
    comprobar_fotos(&app, &pool, &dir, &e, &ruta, &ponente).await;
    // Aceptación: 034-R6 034-R7
    // Seguridad: un borrador sin aprobación o de otro trabajo no llega al kit.
    let foto = editor_local::probar_fotos(&app, &pool, &e, &c, &ponente).await;
    // Aceptación: 034-R4 034-R5
    // Seguridad: la copia exige acceso al origen y las propuestas no guardan respuestas.
    let copia = editor_local::preguntas(&app, &e, &c, &campana, &ajeno.admin).await;
    comprobar_portada_original(&app).await;
    cerrar.send(true).unwrap();
    trabajador.unwrap().await.unwrap();
    // Aceptación: 037-R4
    disenos::recuperar(&app, &e, &c, &publico(""), &publicada).await;
    medir_generaciones(
        &app,
        &e.admin,
        &c,
        &t,
        &ponente,
        editor_local::Casos { foto, copia },
    )
    .await;
    // Un pedido de la primera versión de ensayo solo se puede recuperar y repetir con su cuenta original.
    let vieja = Uuid::now_v7();
    let mut tx = plataforma::bd::transaccion_de(&pool, empresa).await.unwrap();
    let original:Uuid=sqlx::query_scalar(
        "INSERT INTO ia.ia_trabajos(empresa_id,para,campana_id,solicitado_por,clave,tarea,entrada)
         SELECT empresa_id,para,campana_id,solicitado_por,'landing:'||campana_id::text||':'||$3::uuid::text,tarea,entrada
         FROM ia.ia_trabajos WHERE empresa_id=$1 AND id=$2 RETURNING id")
        .bind(empresa.valor()).bind(id_inicial).bind(vieja).fetch_one(&mut *tx).await.unwrap();
    tx.commit().await.unwrap();
    let clave_previa = format!("{ruta}?clave={vieja}");
    let pedido = json!({"clave":vieja,"ponentes":[ponente["id"]]});
    let (s, r, _) = pedir_como(&app, Some(&e.admin), Method::GET, &clave_previa, None).await;
    assert_eq!(s, StatusCode::OK, "{r}");
    assert_eq!(r["id"], original.to_string());
    let (s, r, _) = pedir_como(&app, Some(&e.admin), Method::POST, &ruta, Some(pedido.clone())).await;
    assert_eq!(s, StatusCode::ACCEPTED, "{r}");
    assert_eq!(r["id"], original.to_string());
    let (s, r, _) = pedir_como(&app, Some(&coord), Method::POST, &ruta, Some(pedido)).await;
    assert_eq!(s, StatusCode::ACCEPTED, "{r}");
    assert_ne!(r["id"], original.to_string());
    disenos::homonima(&app, &e, &campana, &primera).await;
    disenos::auditar(&pool, &e, &campana).await;
    disenos::misma_edicion(&app, &pool, &e, &c, &ponente).await;
    // La misma sesión deja de ser válida cuando su inicio ya pasó.
    let mut tx = plataforma::bd::transaccion_de(&pool, empresa).await.unwrap();
    let filas =
        sqlx::query("UPDATE eventos.fechas_evento SET inicia_en=now()-interval '1 day' WHERE empresa_id=$1")
            .bind(empresa.valor())
            .execute(&mut *tx)
            .await
            .unwrap();
    assert_eq!(filas.rows_affected(), 1);
    tx.commit().await.unwrap();
    let (s, r, _) = pedir_como(
        &app,
        Some(&e.admin),
        Method::POST,
        &ruta,
        Some(json!({"clave":Uuid::now_v7(),"ponentes":[ponente["id"]]})),
    )
    .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{r}");
    disenos::fecha_pasada(&app, &e, &c).await;
    disenos::cambio_de_titulo(&app, &e, &c).await;
    // Aceptación: 024-A49
    // Seguridad: un ZIP alterado no califica a la persona ni elimina su envío.
    editor_local::transicion(&app, &pool, &e, &ficha, &dir).await;
    std::fs::remove_dir_all(dir).unwrap();
}

/// Una foto de prueba de la 012, registrada por la API de archivos y enlazada al recurso de la marca.
async fn fotos_de_prueba(pool: &PgPool, dir: &std::path::Path, e: &Equipo) -> Vec<Uuid> {
    use archivos_outbound::{AlmacenEnDisco, EscrituraArchivosPg};
    const PNG_1X1: [u8; 69] = [
        0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48, 0x44, 0x52, 0x00,
        0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x02, 0x00, 0x00, 0x00, 0x90, 0x77, 0x53, 0xde, 0x00,
        0x00, 0x00, 0x0c, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9c, 0x63, 0x38, 0x21, 0xa0, 0x07, 0x00, 0x02, 0xaa,
        0x01, 0x07, 0x82, 0x25, 0x9a, 0xee, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4e, 0x44, 0xae, 0x42, 0x60,
        0x82,
    ];
    let empresa = kernel::EmpresaId::desde(e.empresa.parse().unwrap());
    let archivo = archivos_application::ServicioComandosArchivos::nuevo(
        EscrituraArchivosPg::nuevo(pool.clone()),
        EscrituraArchivosPg::nuevo(pool.clone()),
        AlmacenEnDisco::nuevo(dir),
        std::num::NonZeroU64::new(1024).unwrap(),
    )
    .guardar_con_detalle(empresa, &PNG_1X1, "image/png", None)
    .await
    .unwrap();
    let mut tx = plataforma::bd::transaccion_de(pool, empresa).await.unwrap();
    let ids = sqlx::query_scalar(
        "INSERT INTO anuncios.recursos (empresa_id,marca_id,tipo,nombre,archivo_id,tiene_permiso)
        VALUES ($1,$2,'foto','Aula',$3,true),($1,$2,'foto','Escenario',$3,true) RETURNING id",
    )
    .bind(empresa.valor())
    .bind(e.marca.parse::<Uuid>().unwrap())
    .bind(archivo.id.valor())
    .fetch_all(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    ids
}

/// Las fotos sin permiso se rechazan antes de encolar. El kit incrusta las autorizadas incluso sin conexión.
async fn comprobar_fotos(
    app: &Router,
    pool: &PgPool,
    dir: &std::path::Path,
    e: &Equipo,
    c: &str,
    ponente: &Value,
) {
    let fotos = fotos_de_prueba(pool, dir, e).await;
    let enviar = || {
        pedir_como(
            app,
            Some(&e.admin),
            Method::POST,
            c,
            Some(json!({"clave":Uuid::now_v7(),"ponentes":[ponente["id"]],"fotos":fotos})),
        )
    };
    let (s, r, _) = enviar().await;
    assert_eq!(s, StatusCode::ACCEPTED, "{r}");
    let t = esperar_generacion(app, &e.admin, &format!("{c}/{}", r["id"].as_str().unwrap())).await;
    if std::process::Command::new("ffmpeg")
        .arg("-version")
        .output()
        .is_ok()
    {
        assert_eq!(t["estado"], "terminado", "{t}");
        let vista = format!(
            "{}/landing/vista-previa",
            c.strip_suffix("/generaciones").unwrap()
        );
        let (_, html) = crudo(app, Method::GET, &vista, None, Some(&e.admin), vec![]).await;
        assert!(html.contains("data:image/webp,") && html.contains("data-rn-carrusel"));
        assert!(html.contains("Aula") && html.contains("Escenario"));
    } else {
        assert_eq!(t["estado"], "fallido", "{t}");
    }
    let empresa = kernel::EmpresaId::desde(e.empresa.parse().unwrap());
    let mut tx = plataforma::bd::transaccion_de(pool, empresa).await.unwrap();
    sqlx::query("UPDATE anuncios.recursos SET permiso_vence_el=CURRENT_DATE-1 WHERE empresa_id=$1 AND id=$2")
        .bind(empresa.valor())
        .bind(fotos[0])
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let (s, r, _) = enviar().await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{r}");
    // Seguridad: una autorización vencida después de generar también impide guardar la foto.
    if t["estado"] == "terminado" {
        disenos::foto_vencida(app, e, c.strip_suffix("/generaciones").unwrap()).await;
    }
    let mut tx = plataforma::bd::transaccion_de(pool, empresa).await.unwrap();
    sqlx::query("UPDATE anuncios.recursos SET permiso_vence_el=NULL WHERE empresa_id=$1 AND id=$2")
        .bind(empresa.valor())
        .bind(fotos[0])
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
}

/// Mide las ocho operaciones sin el trabajador activo para contar únicamente el tráfico del pedido.
async fn medir_generaciones(
    app: &Router,
    admin: &str,
    c: &str,
    t: &str,
    ponente: &Value,
    casos: editor_local::Casos,
) {
    use tracing_subscriber::layer::SubscriberExt;
    let registro = registro::Registro::default();
    let _guardia = tracing::subscriber::set_default(tracing_subscriber::registry().with(registro.clone()));
    tracing::callsite::rebuild_interest_cache();
    let medir = |nombre: &str, lectura: bool, tope: usize| {
        let sql = registro.tomar();
        let n = registro::viajes(&sql);
        eprintln!("{nombre} requiere {n} viajes a PostgreSQL");
        assert!(
            (1..=tope).contains(&n),
            "{nombre} envió {n} viajes, el tope medido es {tope}"
        );
        if lectura {
            assert!(
                !sql.iter()
                    .filter(|s| !s.contains("identidad."))
                    .any(|s| ["INSERT ", "UPDATE ", "DELETE "]
                        .iter()
                        .any(|verbo| s.to_uppercase().contains(verbo))),
                "{nombre} escribió datos"
            );
        }
    };
    let ruta = format!("{c}/generaciones");
    let clave = Uuid::now_v7();
    let (s, r, _) = pedir_como(
        app,
        Some(admin),
        Method::POST,
        &ruta,
        Some(json!({"clave":clave,"ponentes":[ponente["id"]]})),
    )
    .await;
    assert_eq!(s, StatusCode::ACCEPTED, "{r}");
    medir("POST generaciones", false, 80);
    let id = format!("{ruta}/{}", r["id"].as_str().unwrap());
    for (url, nombre) in [
        (&id, "GET generación"),
        (&format!("{ruta}?clave={clave}"), "GET generación por clave"),
    ] {
        let (s, r, _) = pedir_como(app, Some(admin), Method::GET, url, None).await;
        assert_eq!(s, StatusCode::OK, "{r}");
        medir(nombre, true, 31);
    }
    for (url, nombre, estado, datos, tope) in [
        (
            format!("{id}/cancelar"),
            "POST cancelar",
            StatusCode::OK,
            None,
            43,
        ),
        (
            format!("{id}/reintentar"),
            "POST reintentar",
            StatusCode::ACCEPTED,
            Some(json!({"clave":Uuid::now_v7()})),
            84,
        ),
        (
            format!("{t}/cambios"),
            "POST cambios",
            StatusCode::ACCEPTED,
            Some(json!({"clave":Uuid::now_v7(),"indicaciones":"Estilos: sobrio"})),
            84,
        ),
    ] {
        let (s, r, _) = pedir_como(app, Some(admin), Method::POST, &url, datos).await;
        assert_eq!(s, estado, "{r}");
        medir(nombre, false, tope);
    }
    for pagina in ["descargar", "vista-previa"] {
        let (s, _) = crudo(
            app,
            Method::GET,
            &format!("{c}/landing/{pagina}"),
            None,
            Some(admin),
            vec![],
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        medir(pagina, true, 31);
    }
    casos.medir(app, admin, c, ponente, medir).await;
}

#[path = "campanas/systeme.rs"]
mod systeme;
