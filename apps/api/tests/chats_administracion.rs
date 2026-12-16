//! Administración de chats (spec 017, D8) contra PostgreSQL de verdad: el Administrador da de alta y edita números, plantillas y
//! respuestas rápidas; los demás roles no. Cada prueba lleva el id de su escenario (`017-A#`).
//!
//! Necesitan la base de prueba (`TEST_DATABASE_URL` y `TEST_DATABASE_URL_MIGRACIONES`); sin ella se saltan, salvo con
//! `EXIGIR_BD=1` (lo pone `scripts/verificar.sh`).
#![allow(clippy::unwrap_used)]

mod comun;

use axum::http::{Method, StatusCode};
use comun::chats::{Mundo, externo, telefono, token_del_bot};
use serde_json::{Value, json};
use uuid::Uuid;

/// El cuerpo de un número nuevo, con su teléfono, su cuenta de servicio y a Ana como responsable.
fn linea_nueva(m: &Mundo, telefono: &str, cliente: &str) -> Value {
    json!({
        "nombre": "Escuela", "telefono": telefono, "marca_id": Uuid::new_v4(), "responsable_id": m.ana.1,
        "client_id": cliente, "usos": ["ventas", "soporte"],
    })
}

#[tokio::test]
async fn el_administrador_crea_y_edita_un_numero_con_su_cuenta_de_servicio() {
    // Aceptación: 017-A34, 017-A37
    let Some(m) = Mundo::montar().await else { return };
    let (tel, cliente) = (telefono(), comun::chats::cliente());
    let (s, v) = m
        .como(
            &m.admin.0,
            Method::POST,
            "lineas",
            Some(linea_nueva(&m, &tel, &cliente)),
        )
        .await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    let linea = v["id"].as_str().unwrap().to_owned();
    assert_eq!(v["version"], 1);
    assert_eq!(v["telefono"], tel.as_str());
    assert_eq!(v["responsable_id"], m.ana.1.to_string());
    assert_eq!(v["client_id"], cliente.as_str());
    let (_, lista) = m.como(&m.gerencia.0, Method::GET, "lineas", None).await;
    assert!(
        lista
            .as_array()
            .unwrap()
            .iter()
            .any(|l| l["id"] == linea.as_str() && l["usos"] == json!(["soporte", "ventas"])),
        "{lista}"
    );
    assert_eq!(
        m.contar("auditoria", "accion = 'crear' AND entidad = 'linea'")
            .await,
        1
    );
    // La cuenta de servicio del número nuevo abre sus chats en SU número, no en el de la empresa.
    let token = token_del_bot(&cliente);
    let (s, v) = m
        .del_bot_con(
            &token,
            Method::POST,
            "mensajes-entrantes",
            Some(json!({"telefono_contacto": telefono(), "contenido": "Hola", "id_externo": externo()})),
        )
        .await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    assert_eq!(
        m.contar(
            "conversaciones",
            &format!(
                "id = '{}' AND canal_id = '{linea}'",
                v["conversacion_id"].as_str().unwrap()
            )
        )
        .await,
        1
    );
    // Editar: la marca se quita con `null`, el responsable cambia, los usos se reemplazan y la versión sube.
    let ruta = format!("lineas/{linea}");
    let (s, v) = m
        .como(
            &m.admin.0,
            Method::PATCH,
            &ruta,
            Some(json!({"version": 1, "nombre": "Escuela 2", "marca_id": null, "responsable_id": m.luis.1, "usos": ["cobranza"]})),
        )
        .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(v["version"], 2);
    assert_eq!(v["nombre"], "Escuela 2");
    assert!(v["marca_id"].is_null());
    assert_eq!(v["responsable_id"], m.luis.1.to_string());
    assert_eq!(v["usos"], json!(["cobranza"]));
    assert_eq!(v["client_id"], cliente.as_str(), "lo que no vino no cambia");
    assert_eq!(
        m.contar("auditoria", "accion = 'editar' AND entidad = 'linea'")
            .await,
        1
    );
    let (s, v) = m
        .como(
            &m.admin.0,
            Method::PATCH,
            &ruta,
            Some(json!({"version": 1, "nombre": "Otra"})),
        )
        .await;
    assert_eq!(s, StatusCode::CONFLICT, "{v}");
    assert_eq!(v["error"]["codigo"], "conflicto_version");
    let (s, _) = m
        .como(
            &m.admin.0,
            Method::PATCH,
            &format!("lineas/{}", Uuid::new_v4()),
            Some(json!({"version": 1, "nombre": "x"})),
        )
        .await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    let (s, _) = m
        .como(&m.admin.0, Method::PATCH, &ruta, Some(json!({"version": 2})))
        .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "sin ningún cambio");
}

#[tokio::test]
async fn un_numero_no_admite_repetidos_ni_datos_malos() {
    // Aceptación: 017-A34
    let Some(m) = Mundo::montar().await else { return };
    let (tel, cliente) = (telefono(), comun::chats::cliente());
    let (s, _) = m
        .como(
            &m.admin.0,
            Method::POST,
            "lineas",
            Some(linea_nueva(&m, &tel, &cliente)),
        )
        .await;
    assert_eq!(s, StatusCode::CREATED);
    let antes = m.contar("lineas_whatsapp", "true").await;
    let mut casos = vec![
        (
            "teléfono repetido",
            linea_nueva(&m, &tel, &comun::chats::cliente()),
            StatusCode::CONFLICT,
        ),
        (
            "client_id repetido",
            linea_nueva(&m, &telefono(), &cliente),
            StatusCode::CONFLICT,
        ),
        (
            "teléfono de la línea de la empresa",
            linea_nueva(&m, &m.telefono_linea, &comun::chats::cliente()),
            StatusCode::CONFLICT,
        ),
        (
            "teléfono sin +",
            linea_nueva(&m, "51912345678", &comun::chats::cliente()),
            StatusCode::UNPROCESSABLE_ENTITY,
        ),
    ];
    let mut sin_atender = linea_nueva(&m, &telefono(), &comun::chats::cliente());
    sin_atender["responsable_id"] = json!(m.gerencia.1);
    casos.push((
        "responsable que no atiende",
        sin_atender,
        StatusCode::UNPROCESSABLE_ENTITY,
    ));
    let mut ajeno = linea_nueva(&m, &telefono(), &comun::chats::cliente());
    ajeno["responsable_id"] = json!(Mundo::montar().await.unwrap().ana.1);
    casos.push((
        "responsable de otra empresa",
        ajeno,
        StatusCode::UNPROCESSABLE_ENTITY,
    ));
    let mut sin_nombre = linea_nueva(&m, &telefono(), &comun::chats::cliente());
    sin_nombre["nombre"] = json!("  ");
    casos.push(("nombre vacío", sin_nombre, StatusCode::UNPROCESSABLE_ENTITY));
    for (que, cuerpo, esperado) in casos {
        let (s, v) = m.como(&m.admin.0, Method::POST, "lineas", Some(cuerpo)).await;
        assert_eq!(s, esperado, "{que}: {v}");
    }
    assert_eq!(m.contar("lineas_whatsapp", "true").await, antes, "ninguna quedó");
}

#[tokio::test]
async fn el_administrador_crea_y_edita_plantillas_y_respuestas_rapidas() {
    // Aceptación: 017-A36
    let Some(m) = Mundo::montar().await else { return };
    let otra = Mundo::montar().await.unwrap();
    let cuerpo = json!({"linea_id": m.linea, "nombre": "recordatorio", "idioma": "es_PE", "categoria": "utilidad",
                        "cuerpo": "Hola, te recordamos tu clase", "estado_meta": "aprobada"});
    let (s, v) = m
        .como(&m.admin.0, Method::POST, "plantillas", Some(cuerpo.clone()))
        .await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    let id = v["id"].as_str().unwrap().to_owned();
    assert_eq!(
        (v["version"].as_i64(), v["estado_meta"].as_str()),
        (Some(1), Some("aprobada"))
    );
    let (s, v) = m
        .como(&m.admin.0, Method::POST, "plantillas", Some(cuerpo.clone()))
        .await;
    assert_eq!(s, StatusCode::CONFLICT, "nombre repetido en el número: {v}");
    let mut en_otra = cuerpo.clone();
    en_otra["linea_id"] = json!(otra.linea);
    en_otra["nombre"] = json!("otro");
    let (s, _) = m
        .como(&m.admin.0, Method::POST, "plantillas", Some(en_otra))
        .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "un número de otra empresa");
    let ruta = format!("plantillas/{id}");
    let (s, v) = m
        .como(
            &m.admin.0,
            Method::PATCH,
            &ruta,
            Some(json!({"version": 1, "cuerpo": "Nuevo texto", "estado_meta": "rechazada"})),
        )
        .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(
        (v["version"].as_i64(), v["cuerpo"].as_str()),
        (Some(2), Some("Nuevo texto"))
    );
    let (s, v) = m
        .como(
            &m.admin.0,
            Method::PATCH,
            &ruta,
            Some(json!({"version": 1, "cuerpo": "Viejo"})),
        )
        .await;
    assert_eq!(
        (s, v["error"]["codigo"].as_str()),
        (StatusCode::CONFLICT, Some("conflicto_version"))
    );
    let (_, lista) = m
        .como(
            &m.ana.0,
            Method::GET,
            &format!("plantillas?linea={}", m.linea),
            None,
        )
        .await;
    assert!(
        lista
            .as_array()
            .unwrap()
            .iter()
            .any(|p| p["id"] == id.as_str() && p["estado_meta"] == "rechazada")
    );
    // Respuestas rápidas.
    let (s, v) = m
        .como(
            &m.admin.0,
            Method::POST,
            "respuestas-rapidas",
            Some(json!({"titulo": "Saludo", "texto": "¡Hola! ¿En qué te ayudo?"})),
        )
        .await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    let r = v["id"].as_str().unwrap().to_owned();
    let ruta = format!("respuestas-rapidas/{r}");
    let (s, v) = m
        .como(
            &m.admin.0,
            Method::PATCH,
            &ruta,
            Some(json!({"version": 1, "texto": "Hola, ¿cómo te ayudo?"})),
        )
        .await;
    assert_eq!((s, v["version"].as_i64()), (StatusCode::OK, Some(2)), "{v}");
    let (s, _) = m
        .como(
            &m.admin.0,
            Method::PATCH,
            &ruta,
            Some(json!({"version": 1, "texto": "x"})),
        )
        .await;
    assert_eq!(s, StatusCode::CONFLICT);
    let (_, lista) = m.como(&m.ana.0, Method::GET, "respuestas-rapidas", None).await;
    assert!(
        lista
            .as_array()
            .unwrap()
            .iter()
            .any(|x| x["id"] == r.as_str() && x["texto"] == "Hola, ¿cómo te ayudo?")
    );
    for (accion, entidad) in [
        ("crear", "plantilla"),
        ("editar", "plantilla"),
        ("crear", "respuesta_rapida"),
        ("editar", "respuesta_rapida"),
    ] {
        assert_eq!(
            m.contar(
                "auditoria",
                &format!("accion = '{accion}' AND entidad = '{entidad}'")
            )
            .await,
            1,
            "{accion} {entidad}"
        );
    }
    // La auditoría no guarda los textos.
    assert_eq!(
        m.contar(
            "auditoria",
            "cambios::text LIKE '%Nuevo texto%' OR cambios::text LIKE '%te ayudo%'"
        )
        .await,
        0
    );
}

/// Cuántas filas hay de lo que administra el módulo y de su auditoría: antes y después de un pedido prohibido no cambian.
async fn filas(m: &Mundo) -> (i64, i64, i64, i64) {
    (
        m.contar("lineas_whatsapp", "true").await,
        m.contar("plantillas", "true").await,
        m.contar("respuestas_rapidas", "true").await,
        m.contar(
            "auditoria",
            "entidad IN ('linea', 'plantilla', 'respuesta_rapida')",
        )
        .await,
    )
}

#[tokio::test]
async fn solo_el_administrador_administra_y_lo_ajeno_no_existe() {
    // Aceptación: 017-A35
    let Some(m) = Mundo::montar().await else { return };
    let otra = Mundo::montar().await.unwrap();
    let id = Uuid::new_v4();
    let pedidos = [
        (
            Method::POST,
            "lineas".to_owned(),
            linea_nueva(&m, &telefono(), &comun::chats::cliente()),
        ),
        (
            Method::PATCH,
            format!("lineas/{}", m.linea),
            json!({"version": 1, "nombre": "Hackeado"}),
        ),
        (
            Method::POST,
            "plantillas".to_owned(),
            json!({"linea_id": m.linea, "nombre": "p", "idioma": "es", "categoria": "utilidad", "cuerpo": "x"}),
        ),
        (
            Method::PATCH,
            format!("plantillas/{}", m.plantilla),
            json!({"version": 1, "cuerpo": "Hackeado"}),
        ),
        (
            Method::POST,
            "respuestas-rapidas".to_owned(),
            json!({"titulo": "t", "texto": "x"}),
        ),
        (
            Method::PATCH,
            format!("respuestas-rapidas/{id}"),
            json!({"version": 1, "texto": "x"}),
        ),
    ];
    let antes = filas(&m).await;
    for (metodo, ruta, cuerpo) in &pedidos {
        for (quien, token) in [
            ("Ana", &m.ana.0),
            ("Luis", &m.luis.0),
            ("Gerencia", &m.gerencia.0),
            ("Marketing", &m.marketing.0),
        ] {
            let (s, v) = m.como(token, metodo.clone(), ruta, Some(cuerpo.clone())).await;
            assert_eq!(s, StatusCode::FORBIDDEN, "{quien} {metodo} {ruta}: {v}");
        }
        let (s, _, _) =
            comun::pedir_como(&m.app, None, metodo.clone(), &m.ruta(ruta), Some(cuerpo.clone())).await;
        assert_eq!(s, StatusCode::UNAUTHORIZED, "sin token {ruta}");
        // El Administrador de otra empresa no ve esta: 404, y la cuenta de servicio del bot no es una persona.
        let (s, _, _) = comun::pedir_como(
            &m.app,
            Some(&otra.admin.0),
            metodo.clone(),
            &m.ruta(ruta),
            Some(cuerpo.clone()),
        )
        .await;
        assert_eq!(s, StatusCode::NOT_FOUND, "otra empresa {ruta}");
        let (s, _, _) = comun::pedir_como(
            &m.app,
            Some(&m.bot),
            metodo.clone(),
            &m.ruta(ruta),
            Some(cuerpo.clone()),
        )
        .await;
        assert!(
            s == StatusCode::FORBIDDEN || s == StatusCode::UNAUTHORIZED,
            "bot {ruta}: {s}"
        );
    }
    assert_eq!(filas(&m).await, antes, "nada cambió");
    // Y con el Administrador sí se puede (lo mismo, para que la prueba no pase por rutas que no existen).
    let (s, v) = m
        .como(
            &m.admin.0,
            Method::POST,
            "respuestas-rapidas",
            Some(json!({"titulo": "t", "texto": "x"})),
        )
        .await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
}
