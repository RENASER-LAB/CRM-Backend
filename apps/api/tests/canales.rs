//! Canales de redes (spec 026) contra PostgreSQL de verdad: el Administrador lista, crea y edita los canales de Facebook,
//! Instagram y TikTok, y la API pública `ConsultaCanales` los lee para otros módulos. Cada prueba lleva el id de su escenario
//! (`026-A#`).
//!
//! Necesitan la base de prueba (`TEST_DATABASE_URL` y `TEST_DATABASE_URL_MIGRACIONES`); sin ella se saltan, salvo con
//! `EXIGIR_BD=1` (lo pone `scripts/verificar.sh`).
#![allow(clippy::unwrap_used)]

mod comun;

use axum::http::{Method, StatusCode};
use comun::chats::{Mundo, externo, telefono};
use conversaciones_api::{ConsultaCanales, EstadoCanal, Plataforma};
use kernel::{CanalId, EmpresaId, MarcaId};
use serde_json::{Value, json};
use uuid::Uuid;

/// El cuerpo de un canal de Facebook nuevo, de la marca de la empresa y con un `id_externo` propio.
fn canal_nuevo(m: &Mundo) -> Value {
    json!({
        "plataforma": "facebook", "nombre": "Escuela en Facebook", "id_externo": externo(),
        "marca_id": m.marca, "requiere_autorizacion": true,
    })
}

/// Crea un canal como Administrador y devuelve su cuerpo; exige 201.
async fn crear(m: &Mundo, cuerpo: Value) -> Value {
    let (s, v) = m.como(&m.admin.0, Method::POST, "canales", Some(cuerpo)).await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    v
}

/// El código de error y el campo de una respuesta de error.
fn error(v: &Value) -> (Option<&str>, Option<&str>) {
    (v["error"]["codigo"].as_str(), v["error"]["campo"].as_str())
}

#[tokio::test]
async fn la_marca_de_la_linea_es_la_de_su_canal() {
    // Aceptación: 026-A1
    let Some(m) = Mundo::montar().await else { return };
    let (s, v) = m
        .como(
            &m.admin.0,
            Method::POST,
            "lineas",
            Some(json!({"nombre": "Escuela", "telefono": telefono(), "marca_id": m.marca})),
        )
        .await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    let linea = v["id"].as_str().unwrap().to_owned();
    let marca_del_canal = format!("SELECT marca_id FROM conversaciones.canales WHERE id = '{linea}'");
    assert_eq!(m.escalar::<Option<Uuid>>(&marca_del_canal).await, Some(m.marca));
    // Al quitar la marca de la línea, el canal la pierde en la misma transacción.
    let (s, v) = m
        .como(
            &m.admin.0,
            Method::PATCH,
            &format!("lineas/{linea}"),
            Some(json!({"version": 1, "marca_id": null})),
        )
        .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(m.escalar::<Option<Uuid>>(&marca_del_canal).await, None);
    // Una marca que no es de la empresa no pasa: 422 con su campo, y ni la línea ni el canal cambian.
    let (s, v) = m
        .como(
            &m.admin.0,
            Method::PATCH,
            &format!("lineas/{linea}"),
            Some(json!({"version": 2, "marca_id": Uuid::new_v4()})),
        )
        .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{v}");
    assert_eq!(v["error"]["campo"], "marca_id");
    assert_eq!(m.escalar::<Option<Uuid>>(&marca_del_canal).await, None);
    assert_eq!(
        m.escalar::<i32>(&format!(
            "SELECT version FROM conversaciones.lineas_whatsapp WHERE canal_id = '{linea}'"
        ))
        .await,
        2
    );
}

#[tokio::test]
async fn el_administrador_crea_un_canal_y_deja_su_fila_de_auditoria() {
    // Aceptación: 026-A2, 026-A3
    let Some(m) = Mundo::montar().await else { return };
    let v = crear(&m, canal_nuevo(&m)).await;
    assert_eq!(
        (
            v["plataforma"].as_str(),
            v["estado"].as_str(),
            v["version"].as_i64()
        ),
        (Some("facebook"), Some("conectado"), Some(1))
    );
    assert_eq!(v["requiere_autorizacion"], true);
    assert_eq!(v["marca_id"], m.marca.to_string());
    assert!(v["integracion_id"].is_null() && v["cuenta_anuncios_id"].is_null());
    let (s, lista) = m.como(&m.admin.0, Method::GET, "canales", None).await;
    assert_eq!(s, StatusCode::OK, "{lista}");
    assert!(lista.as_array().unwrap().iter().any(|c| c["id"] == v["id"]));
    assert_eq!(
        m.contar("auditoria", "accion = 'crear' AND entidad = 'canal'")
            .await,
        1
    );
    // Sin `requiere_autorizacion` en el pedido queda en `false`.
    let w = crear(
        &m,
        json!({"plataforma": "tiktok", "nombre": "TikTok", "id_externo": externo()}),
    )
    .await;
    assert_eq!(w["requiere_autorizacion"], false);
    assert!(w["marca_id"].is_null());
}

#[tokio::test]
async fn solo_se_crean_canales_de_facebook_instagram_y_tiktok() {
    // Aceptación: 026-A4
    let Some(m) = Mundo::montar().await else { return };
    let antes = m.contar("canales", "true").await;
    for (plataforma, nombre, campo) in [
        ("whatsapp", "Número", "plataforma"),
        ("youtube", "Canal", "plataforma"),
        ("facebook", "", "nombre"),
    ] {
        let mut c = canal_nuevo(&m);
        c["plataforma"] = json!(plataforma);
        c["nombre"] = json!(nombre);
        let (s, v) = m.como(&m.admin.0, Method::POST, "canales", Some(c)).await;
        assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{plataforma}: {v}");
        assert_eq!(error(&v).1, Some(campo), "{v}");
    }
    assert_eq!(m.contar("canales", "true").await, antes);
}

#[tokio::test]
async fn una_cuenta_no_se_da_de_alta_dos_veces() {
    // Aceptación: 026-A5
    let Some(m) = Mundo::montar().await else { return };
    let c = canal_nuevo(&m);
    crear(&m, c.clone()).await;
    let (s, v) = m.como(&m.admin.0, Method::POST, "canales", Some(c.clone())).await;
    assert_eq!((s, error(&v).0), (StatusCode::CONFLICT, Some("ya_existe")), "{v}");
    // La misma cuenta en otra plataforma es otro canal.
    let mut otra = c;
    otra["plataforma"] = json!("instagram");
    crear(&m, otra).await;
}

#[tokio::test]
async fn una_cuenta_de_otra_empresa_no_se_cuenta_al_administrador_pero_si_a_admin_plataforma() {
    // Aceptación: 026-A26
    // Seguridad: el 409 de una cuenta repetida no revela que existe en otra empresa (issue #28).
    let Some(m) = Mundo::montar().await else { return };
    let y = Mundo::montar().await.unwrap();
    let ajena = canal_nuevo(&y);
    crear(&y, ajena.clone()).await;
    let propia = canal_nuevo(&m);
    crear(&m, propia.clone()).await;
    let antes = m.contar("canales", "true").await;
    let auditoria_y = y.contar("auditoria", "true").await;
    for (token, cuerpo, esperado) in [
        (&m.admin.0, ajena.clone(), "alta_no_disponible"),
        (&m.admin.0, propia.clone(), "ya_existe"),
        (
            &comun::ADMIN.to_owned(),
            ajena.clone(),
            "ya_existe_en_otra_empresa",
        ),
        (&comun::ADMIN.to_owned(), propia, "ya_existe"),
    ] {
        let (s, v) = m.como(token, Method::POST, "canales", Some(cuerpo.clone())).await;
        assert_eq!((s, error(&v).0), (StatusCode::CONFLICT, Some(esperado)), "{v}");
        if esperado == "alta_no_disponible" {
            let id = cuerpo["id_externo"].as_str().unwrap();
            assert!(
                !v.to_string().contains("otra empresa") && !v.to_string().contains(id),
                "{v}"
            );
        }
    }
    assert_eq!(m.contar("canales", "true").await, antes, "nada se creó");
    assert_eq!(
        y.contar("auditoria", "true").await,
        auditoria_y,
        "la auditoría de Y no cambió"
    );
}

#[tokio::test]
async fn la_marca_de_un_canal_es_de_la_empresa() {
    // Aceptación: 026-A6
    let Some(m) = Mundo::montar().await else { return };
    let otra = Mundo::montar().await.unwrap();
    let canal = crear(&m, canal_nuevo(&m)).await;
    for ajena in [otra.marca, Uuid::new_v4()] {
        let mut c = canal_nuevo(&m);
        c["marca_id"] = json!(ajena);
        let (s, v) = m.como(&m.admin.0, Method::POST, "canales", Some(c)).await;
        assert_eq!(
            (s, error(&v).1),
            (StatusCode::UNPROCESSABLE_ENTITY, Some("marca_id")),
            "{v}"
        );
        let (s, v) = m
            .como(
                &m.admin.0,
                Method::PATCH,
                &format!("canales/{}", canal["id"].as_str().unwrap()),
                Some(json!({"version": 1, "marca_id": ajena})),
            )
            .await;
        assert_eq!(
            (s, error(&v).1),
            (StatusCode::UNPROCESSABLE_ENTITY, Some("marca_id")),
            "{v}"
        );
    }
    let (_, lista) = m
        .como(&m.admin.0, Method::GET, "canales?plataforma=facebook", None)
        .await;
    assert_eq!(lista[0]["marca_id"], m.marca.to_string(), "el canal no cambió");
    assert_eq!(lista[0]["version"], 1);
}

#[tokio::test]
async fn el_administrador_edita_un_canal_con_su_version() {
    // Aceptación: 026-A7, 026-A8, 026-A10
    let Some(m) = Mundo::montar().await else { return };
    let canal = crear(&m, canal_nuevo(&m)).await;
    let ruta = format!("canales/{}", canal["id"].as_str().unwrap());
    let (s, v) = m
        .como(
            &m.admin.0,
            Method::PATCH,
            &ruta,
            Some(
                json!({"version": 1, "nombre": "Escuela FB", "marca_id": null, "estado": "desconectado",
                        "requiere_autorizacion": false}),
            ),
        )
        .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(
        (
            v["version"].as_i64(),
            v["nombre"].as_str(),
            v["estado"].as_str(),
            v["requiere_autorizacion"].as_bool()
        ),
        (Some(2), Some("Escuela FB"), Some("desconectado"), Some(false))
    );
    assert!(v["marca_id"].is_null());
    assert_eq!(v["id_externo"], canal["id_externo"], "lo que no vino no cambia");
    let id = canal["id"].as_str().unwrap();
    assert_eq!(
        m.escalar::<serde_json::Value>(&format!(
            "SELECT cambios FROM conversaciones.auditoria
             WHERE accion = 'editar' AND entidad = 'canal' AND entidad_id = '{id}'"
        ))
        .await,
        json!({
            "antes": {"nombre": "Escuela en Facebook", "marca_id": m.marca, "estado": "conectado", "requiere_autorizacion": true},
            "despues": {"nombre": "Escuela FB", "marca_id": null, "estado": "desconectado", "requiere_autorizacion": false},
        })
    );
    // Con la versión vieja: 409 y nada cambia.
    let (s, v) = m
        .como(
            &m.admin.0,
            Method::PATCH,
            &ruta,
            Some(json!({"version": 1, "nombre": "Otro"})),
        )
        .await;
    assert_eq!(
        (s, error(&v).0),
        (StatusCode::CONFLICT, Some("conflicto_version")),
        "{v}"
    );
    assert_eq!(
        m.escalar::<String>(&format!(
            "SELECT nombre FROM conversaciones.canales WHERE id = '{id}'"
        ))
        .await,
        "Escuela FB"
    );
    // Sin nada que cambiar, 422; un canal que no existe, 404.
    let (s, v) = m
        .como(&m.admin.0, Method::PATCH, &ruta, Some(json!({"version": 2})))
        .await;
    assert_eq!(
        (s, error(&v).1),
        (StatusCode::UNPROCESSABLE_ENTITY, Some("cambios")),
        "{v}"
    );
    let (s, _) = m
        .como(
            &m.admin.0,
            Method::PATCH,
            &format!("canales/{}", Uuid::new_v4()),
            Some(json!({"version": 1, "nombre": "x"})),
        )
        .await;
    assert_eq!(s, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn un_canal_de_whatsapp_se_edita_por_su_linea() {
    // Aceptación: 026-A9
    let Some(m) = Mundo::montar().await else { return };
    let (s, v) = m
        .como(
            &m.admin.0,
            Method::PATCH,
            &format!("canales/{}", m.linea),
            Some(json!({"version": 1, "nombre": "Otro nombre"})),
        )
        .await;
    assert_eq!(
        (s, error(&v).1),
        (StatusCode::UNPROCESSABLE_ENTITY, Some("canal")),
        "{v}"
    );
    assert_eq!(
        m.escalar::<String>(&format!(
            "SELECT nombre FROM conversaciones.canales WHERE id = '{}'",
            m.linea
        ))
        .await,
        "Eventos"
    );
}

#[tokio::test]
async fn la_lista_filtra_por_plataforma_y_por_marca_y_trae_whatsapp() {
    // Aceptación: 026-A11
    let Some(m) = Mundo::montar().await else { return };
    let con_marca = crear(&m, canal_nuevo(&m)).await;
    let sin_marca = crear(
        &m,
        json!({"plataforma": "instagram", "nombre": "IG", "id_externo": externo()}),
    )
    .await;
    let ids = |v: &Value| -> Vec<String> {
        v.as_array()
            .unwrap()
            .iter()
            .map(|c| c["id"].as_str().unwrap().to_owned())
            .collect()
    };
    let (_, todos) = m.como(&m.admin.0, Method::GET, "canales", None).await;
    for id in [
        m.linea.to_string(),
        con_marca["id"].as_str().unwrap().to_owned(),
        sin_marca["id"].as_str().unwrap().to_owned(),
    ] {
        assert!(ids(&todos).contains(&id), "falta {id}");
    }
    let (_, ig) = m
        .como(&m.admin.0, Method::GET, "canales?plataforma=instagram", None)
        .await;
    assert_eq!(ids(&ig), vec![sin_marca["id"].as_str().unwrap().to_owned()]);
    let (_, wa) = m
        .como(&m.admin.0, Method::GET, "canales?plataforma=whatsapp", None)
        .await;
    assert_eq!(ids(&wa), vec![m.linea.to_string()]);
    let (_, de_marca) = m
        .como(
            &m.admin.0,
            Method::GET,
            &format!("canales?marca_id={}", m.marca),
            None,
        )
        .await;
    assert_eq!(ids(&de_marca), vec![con_marca["id"].as_str().unwrap().to_owned()]);
    let (s, v) = m
        .como(&m.admin.0, Method::GET, "canales?plataforma=youtube", None)
        .await;
    assert_eq!(
        (s, error(&v).1),
        (StatusCode::UNPROCESSABLE_ENTITY, Some("plataforma")),
        "{v}"
    );
}

#[tokio::test]
async fn una_empresa_suspendida_no_admite_cambios_de_canales() {
    // Aceptación: 026-A12
    let Some(m) = Mundo::montar().await else { return };
    let canal = crear(&m, canal_nuevo(&m)).await;
    let (s, _, _) = comun::pedir(
        &m.app,
        Method::POST,
        &format!("/v1/empresas/{}/suspender", m.empresa),
        None,
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    // Admin-plataforma sí la ve, pero no cambia nada: 409 empresa_suspendida.
    let (s, v, _) = comun::pedir(&m.app, Method::POST, &m.ruta("canales"), Some(canal_nuevo(&m))).await;
    assert_eq!(
        (s, error(&v).0),
        (StatusCode::CONFLICT, Some("empresa_suspendida")),
        "{v}"
    );
    let (s, v, _) = comun::pedir(
        &m.app,
        Method::PATCH,
        &m.ruta(&format!("canales/{}", canal["id"].as_str().unwrap())),
        Some(json!({"version": 1, "nombre": "x"})),
    )
    .await;
    assert_eq!(
        (s, error(&v).0),
        (StatusCode::CONFLICT, Some("empresa_suspendida")),
        "{v}"
    );
    // Su equipo la ve como inexistente.
    let (s, _) = m.como(&m.admin.0, Method::GET, "canales", None).await;
    assert_eq!(s, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn la_api_publica_lee_los_canales_de_la_empresa() {
    // Aceptación: 026-A13
    let Some(m) = Mundo::montar().await else { return };
    let otra = Mundo::montar().await.unwrap();
    let canal = crear(&m, canal_nuevo(&m)).await;
    let id = canal["id"].as_str().unwrap();
    // La integración la enlaza otra pieza (como dueño de las tablas, aquí): la API pública la trae.
    let integracion = Uuid::new_v4();
    m.sql(&format!(
        "UPDATE conversaciones.canales SET integracion_id = '{integracion}' WHERE id = '{id}'"
    ))
    .await;
    let consulta = crm_api::consulta_de_canales(&m.pool);
    let (empresa, marca) = (
        EmpresaId::desde(m.empresa.parse().unwrap()),
        MarcaId::desde(m.marca),
    );
    let de_marca = consulta.de_marca(empresa, marca).await.unwrap();
    assert_eq!(de_marca.len(), 1);
    let c = &de_marca[0];
    assert_eq!(
        (
            c.id.valor().to_string(),
            c.marca_id,
            c.plataforma,
            c.estado,
            c.requiere_autorizacion,
            c.integracion_id
        ),
        (
            id.to_owned(),
            Some(marca),
            Plataforma::Facebook,
            EstadoCanal::Conectado,
            true,
            Some(integracion)
        )
    );
    assert_eq!(c.nombre, "Escuela en Facebook");
    let uno = consulta
        .canal(empresa, CanalId::desde(id.parse().unwrap()))
        .await
        .unwrap();
    assert_eq!(uno.as_ref(), Some(c));
    let wa = consulta
        .canal(empresa, CanalId::desde(m.linea))
        .await
        .unwrap()
        .unwrap();
    assert_eq!((wa.plataforma, wa.marca_id), (Plataforma::Whatsapp, None));
    // Otra empresa: nada, ni por la marca ni por el id.
    let ajena = EmpresaId::desde(otra.empresa.parse().unwrap());
    assert!(consulta.de_marca(ajena, marca).await.unwrap().is_empty());
    assert!(
        consulta
            .canal(ajena, CanalId::desde(id.parse().unwrap()))
            .await
            .unwrap()
            .is_none()
    );
}

#[tokio::test]
async fn sin_chats_administrar_no_se_ven_ni_se_cambian_canales() {
    // Aceptación: 026-A15
    // Seguridad: quien atiende chats, coordina, ve o es de Marketing no administra canales: 403 y no cambia nada.
    let Some(m) = Mundo::montar().await else { return };
    let canal = crear(&m, canal_nuevo(&m)).await;
    let ruta = format!("canales/{}", canal["id"].as_str().unwrap());
    let antes = m.contar("auditoria", "entidad = 'canal'").await;
    for (quien, token) in [
        ("Ana", &m.ana.0),
        ("Luis", &m.luis.0),
        ("Gerencia", &m.gerencia.0),
        ("Marketing", &m.marketing.0),
    ] {
        let (s, v) = m.como(token, Method::GET, "canales", None).await;
        assert_eq!(
            (s, error(&v).0),
            (StatusCode::FORBIDDEN, Some("sin_permiso")),
            "{quien} GET: {v}"
        );
        let (s, v) = m
            .como(token, Method::POST, "canales", Some(canal_nuevo(&m)))
            .await;
        assert_eq!(s, StatusCode::FORBIDDEN, "{quien} POST: {v}");
        let (s, v) = m
            .como(
                token,
                Method::PATCH,
                &ruta,
                Some(json!({"version": 1, "nombre": "Robado", "estado": "desconectado"})),
            )
            .await;
        assert_eq!(s, StatusCode::FORBIDDEN, "{quien} PATCH: {v}");
    }
    assert_eq!(m.contar("canales", "plataforma = 'facebook'").await, 1);
    assert_eq!(m.contar("auditoria", "entidad = 'canal'").await, antes);
    assert_eq!(
        m.escalar::<String>(&format!(
            "SELECT estado FROM conversaciones.canales WHERE id = '{}'",
            canal["id"].as_str().unwrap()
        ))
        .await,
        "conectado"
    );
}

#[tokio::test]
async fn lo_de_otra_empresa_no_existe_ni_en_la_lista_ni_en_la_api_ni_en_la_base() {
    // Aceptación: 026-A16
    // Seguridad: el Administrador de otra empresa no ve, no edita y no crea en la de esta; la seguridad por fila lo sostiene sola.
    let Some(x) = Mundo::montar().await else { return };
    let y = Mundo::montar().await.unwrap();
    let canal_x = crear(&x, canal_nuevo(&x)).await;
    let id_x = canal_x["id"].as_str().unwrap().to_owned();
    // El Administrador de Y en las rutas de X: la empresa no existe para él.
    let (s, _) = y.como_en(&x, &y.admin.0, Method::GET, "canales", None).await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    let (s, _) = y
        .como_en(
            &x,
            &y.admin.0,
            Method::PATCH,
            &format!("canales/{id_x}"),
            Some(json!({"version": 1, "nombre": "Mío"})),
        )
        .await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    let (s, _) = y
        .como_en(&x, &y.admin.0, Method::POST, "canales", Some(canal_nuevo(&y)))
        .await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    // En su propia empresa, el canal de X no existe: 404 al editarlo y no sale en su lista.
    let (s, _) = y
        .como(
            &y.admin.0,
            Method::PATCH,
            &format!("canales/{id_x}"),
            Some(json!({"version": 1, "nombre": "Mío"})),
        )
        .await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    let (_, lista) = y.como(&y.admin.0, Method::GET, "canales", None).await;
    assert!(lista.as_array().unwrap().iter().all(|c| c["id"] != canal_x["id"]));
    assert_eq!(
        x.escalar::<String>(&format!(
            "SELECT nombre FROM conversaciones.canales WHERE id = '{id_x}'"
        ))
        .await,
        "Escuela en Facebook"
    );
    // Una marca de Y no es válida en un canal de X, y la API pública no cruza empresas.
    let mut c = canal_nuevo(&x);
    c["marca_id"] = json!(y.marca);
    let (s, _) = x.como(&x.admin.0, Method::POST, "canales", Some(c)).await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    let consulta = crm_api::consulta_de_canales(&x.pool);
    let (ey, my) = (
        EmpresaId::desde(y.empresa.parse().unwrap()),
        MarcaId::desde(x.marca),
    );
    assert!(consulta.de_marca(ey, my).await.unwrap().is_empty());
    assert!(
        consulta
            .canal(ey, CanalId::desde(id_x.parse().unwrap()))
            .await
            .unwrap()
            .is_none()
    );
    // La base sola: con la empresa de Y fijada, el canal de X no se ve; sin empresa, nada.
    let ve = |empresa: Option<String>| {
        let pool = x.pool.clone();
        let id = id_x.clone();
        async move {
            let mut tx = pool.begin().await.unwrap();
            if let Some(e) = empresa {
                sqlx::query("SELECT set_config('app.empresa_id', $1, true)")
                    .bind(e)
                    .execute(&mut *tx)
                    .await
                    .unwrap();
            }
            let n: i64 = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
                "SELECT count(*) FROM conversaciones.canales WHERE id = '{id}'"
            )))
            .fetch_one(&mut *tx)
            .await
            .unwrap();
            n
        }
    };
    assert_eq!(ve(Some(y.empresa.clone())).await, 0);
    assert_eq!(ve(None).await, 0);
    assert_eq!(ve(Some(x.empresa.clone())).await, 1);
}

#[tokio::test]
async fn la_integracion_y_la_cuenta_de_anuncios_no_se_escriben_desde_aqui() {
    // Aceptación: 026-A17
    // Seguridad: ni el cuerpo del pedido ni la cuenta de la app pueden fijar lo que enlaza la pieza de Meta.
    let Some(m) = Mundo::montar().await else { return };
    let intruso = Uuid::new_v4();
    for campo in ["integracion_id", "cuenta_anuncios_id", "version", "estado"] {
        let mut c = canal_nuevo(&m);
        c[campo] = json!(intruso);
        let (s, v) = m.como(&m.admin.0, Method::POST, "canales", Some(c)).await;
        assert!(s.is_client_error(), "POST con {campo}: {s} {v}");
    }
    let canal = crear(&m, canal_nuevo(&m)).await;
    let ruta = format!("canales/{}", canal["id"].as_str().unwrap());
    for campo in ["integracion_id", "cuenta_anuncios_id", "plataforma", "id_externo"] {
        let (s, v) = m
            .como(
                &m.admin.0,
                Method::PATCH,
                &ruta,
                Some(json!({"version": 1, campo: intruso})),
            )
            .await;
        assert!(s.is_client_error(), "PATCH con {campo}: {s} {v}");
    }
    assert_eq!(
        m.escalar::<i64>(&format!(
            "SELECT count(*) FROM conversaciones.canales WHERE id = '{}' AND integracion_id IS NULL AND cuenta_anuncios_id IS NULL AND version = 1",
            canal["id"].as_str().unwrap()
        ))
        .await,
        1
    );
    // La cuenta de la app tampoco puede escribirlas con SQL: permiso denegado (42501).
    for columna in [
        "integracion_id",
        "cuenta_anuncios_id",
        "plataforma",
        "id_externo",
        "empresa_id",
    ] {
        let valor = if columna == "id_externo" {
            "'x'".to_owned()
        } else if columna == "plataforma" {
            "'tiktok'".to_owned()
        } else {
            format!("'{intruso}'")
        };
        let mut tx = plataforma::bd::transaccion_de(&m.pool, EmpresaId::desde(m.empresa.parse().unwrap()))
            .await
            .unwrap();
        let r = sqlx::query(sqlx::AssertSqlSafe(format!(
            "UPDATE conversaciones.canales SET {columna} = {valor}"
        )))
        .execute(&mut *tx)
        .await;
        let codigo = match r {
            Err(sqlx::Error::Database(d)) => d.code().map(|c| c.into_owned()),
            _ => None,
        };
        assert_eq!(codigo.as_deref(), Some("42501"), "{columna}");
    }
    // Tampoco puede fijarlas al insertar un canal (migración 0005): solo las columnas que la app inserta tienen permiso.
    for (columna, valor) in [
        ("integracion_id", format!("'{intruso}'")),
        ("cuenta_anuncios_id", format!("'{intruso}'")),
        ("version", "9".to_owned()),
        ("estado", "'desconectado'".to_owned()),
    ] {
        let mut tx = plataforma::bd::transaccion_de(&m.pool, EmpresaId::desde(m.empresa.parse().unwrap()))
            .await
            .unwrap();
        let r = sqlx::query(sqlx::AssertSqlSafe(format!(
            "INSERT INTO conversaciones.canales (empresa_id, plataforma, nombre, id_externo, {columna})
             VALUES ('{}', 'tiktok', 'X', 'ins-{intruso}', {valor})",
            m.empresa
        )))
        .execute(&mut *tx)
        .await;
        let codigo = match r {
            Err(sqlx::Error::Database(d)) => d.code().map(|c| c.into_owned()),
            _ => None,
        };
        assert_eq!(codigo.as_deref(), Some("42501"), "INSERT con {columna}");
    }
}
