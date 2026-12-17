//! Administración de chats (spec 017, D8) contra PostgreSQL de verdad: el Administrador da de alta y edita números, plantillas y
//! respuestas rápidas; los demás roles no. Cada prueba lleva el id de su escenario (`017-A#`).
//!
//! Necesitan la base de prueba (`TEST_DATABASE_URL` y `TEST_DATABASE_URL_MIGRACIONES`); sin ella se saltan, salvo con
//! `EXIGIR_BD=1` (lo pone `scripts/verificar.sh`).
#![allow(clippy::unwrap_used)]

mod comun;

use axum::http::{Method, StatusCode};
use comun::chats::{Mundo, externo, telefono};
use serde_json::{Value, json};
use uuid::Uuid;

/// El cuerpo de un número nuevo, con su teléfono y a Ana como responsable.
fn linea_nueva(m: &Mundo, telefono: &str) -> Value {
    json!({
        "nombre": "Escuela", "telefono": telefono, "marca_id": m.marca, "responsable_id": m.ana.1,
        "usos": ["ventas", "soporte"],
    })
}

#[tokio::test]
async fn el_administrador_crea_y_edita_un_numero() {
    // Aceptación: 017-A34, 017-A37
    let Some(m) = Mundo::montar().await else { return };
    let tel = telefono();
    let (s, v) = m
        .como(&m.admin.0, Method::POST, "lineas", Some(linea_nueva(&m, &tel)))
        .await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    let linea = v["id"].as_str().unwrap().to_owned();
    assert_eq!(v["version"], 1);
    assert_eq!(v["telefono"], tel.as_str());
    assert_eq!(v["responsable_id"], m.ana.1.to_string());
    assert!(
        v.get("client_id").is_none(),
        "el número ya no lleva cuenta de servicio: {v}"
    );
    assert_eq!(
        v["marca_id"],
        m.marca.to_string(),
        "la marca del número es la de su canal"
    );
    let ruta = format!("lineas/{linea}");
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
    // Un contacto que escribe al número nuevo abre su chat en ESE número, no en el de la empresa.
    let r = m
        .recibir_en(linea.parse().unwrap(), &telefono(), &externo(), None)
        .await
        .unwrap();
    assert_eq!(
        m.contar(
            "conversaciones",
            &format!("id = '{}' AND canal_id = '{linea}'", r.conversacion.valor())
        )
        .await,
        1
    );
    // Editar: la marca se quita con `null`, el responsable cambia, los usos se reemplazan y la versión sube.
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
    let marca_del_canal: Option<Uuid> = m
        .escalar(&format!(
            "SELECT marca_id FROM conversaciones.canales WHERE id = '{linea}'"
        ))
        .await;
    assert_eq!(
        marca_del_canal, None,
        "la marca se quitó del canal, que es donde vive"
    );
    assert_eq!(v["responsable_id"], m.luis.1.to_string());
    assert_eq!(v["usos"], json!(["cobranza"]));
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
async fn un_numero_de_otra_empresa_no_se_cuenta_al_administrador_pero_si_a_admin_plataforma() {
    // Aceptación: 017-A50
    // Seguridad: el 409 de un teléfono repetido no revela que el número existe en otra empresa (issue #28).
    let Some(x) = Mundo::montar().await else { return };
    let y = Mundo::montar().await.unwrap();
    // Un número de Y y, en X, otro propio.
    let (s, v) = x
        .como(
            &x.admin.0,
            Method::POST,
            "lineas",
            Some(linea_nueva(&x, &telefono())),
        )
        .await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    let propio = v["telefono"].as_str().unwrap().to_owned();
    let antes_x = x.contar("lineas_whatsapp", "true").await;
    let antes_y = y.contar("lineas_whatsapp", "true").await;
    let auditoria_y = y.contar("auditoria", "true").await;
    // Con el teléfono de Y, el Administrador de X recibe el genérico; con el suyo, `ya_existe`; admin-plataforma, el motivo real.
    for (token, tel, esperado) in [
        (&x.admin.0, y.telefono_linea.clone(), "alta_no_disponible"),
        (&x.admin.0, propio.clone(), "ya_existe"),
        (&x.admin.0, x.telefono_linea.clone(), "ya_existe"),
        (
            &comun::ADMIN.to_owned(),
            y.telefono_linea.clone(),
            "ya_existe_en_otra_empresa",
        ),
        (&comun::ADMIN.to_owned(), propio.clone(), "ya_existe"),
    ] {
        let (s, v) = x
            .como(token, Method::POST, "lineas", Some(linea_nueva(&x, &tel)))
            .await;
        assert_eq!(
            (s, v["error"]["codigo"].as_str()),
            (StatusCode::CONFLICT, Some(esperado)),
            "{tel}: {v}"
        );
        // Ni el código ni el mensaje cuentan de quién es ni repiten el teléfono.
        let texto = v.to_string();
        if esperado == "alta_no_disponible" {
            assert!(!texto.contains("otra empresa") && !texto.contains(&tel), "{v}");
        }
    }
    assert_eq!(
        x.contar("lineas_whatsapp", "true").await,
        antes_x,
        "nada se creó en X"
    );
    assert_eq!(
        y.contar("lineas_whatsapp", "true").await,
        antes_y,
        "nada cambió en Y"
    );
    assert_eq!(
        y.contar("auditoria", "true").await,
        auditoria_y,
        "la auditoría de Y no cambió"
    );
}

#[tokio::test]
async fn un_numero_no_admite_repetidos_ni_datos_malos() {
    // Aceptación: 017-A34
    let Some(m) = Mundo::montar().await else { return };
    let tel = telefono();
    let (s, _) = m
        .como(comun::ADMIN, Method::POST, "lineas", Some(linea_nueva(&m, &tel)))
        .await;
    assert_eq!(s, StatusCode::CREATED);
    let antes = m.contar("lineas_whatsapp", "true").await;
    let mut casos = vec![
        ("teléfono repetido", linea_nueva(&m, &tel), StatusCode::CONFLICT),
        (
            "teléfono de la línea de la empresa",
            linea_nueva(&m, &m.telefono_linea),
            StatusCode::CONFLICT,
        ),
        (
            "teléfono sin +",
            linea_nueva(&m, "51912345678"),
            StatusCode::UNPROCESSABLE_ENTITY,
        ),
    ];
    let mut sin_atender = linea_nueva(&m, &telefono());
    sin_atender["responsable_id"] = json!(m.gerencia.1);
    casos.push((
        "responsable que no atiende",
        sin_atender,
        StatusCode::UNPROCESSABLE_ENTITY,
    ));
    let mut ajeno = linea_nueva(&m, &telefono());
    ajeno["responsable_id"] = json!(Mundo::montar().await.unwrap().ana.1);
    casos.push((
        "responsable de otra empresa",
        ajeno,
        StatusCode::UNPROCESSABLE_ENTITY,
    ));
    let mut sin_nombre = linea_nueva(&m, &telefono());
    sin_nombre["nombre"] = json!("  ");
    casos.push(("nombre vacío", sin_nombre, StatusCode::UNPROCESSABLE_ENTITY));
    for (que, cuerpo, esperado) in casos {
        let (s, v) = m.como(comun::ADMIN, Method::POST, "lineas", Some(cuerpo)).await;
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
                        "cuerpo": "Hola, te recordamos tu clase"});
    let (s, v) = m
        .como(&m.admin.0, Method::POST, "plantillas", Some(cuerpo.clone()))
        .await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    let id = v["id"].as_str().unwrap().to_owned();
    assert_eq!(
        (v["version"].as_i64(), v["estado_meta"].as_str()),
        (Some(1), Some("pendiente")),
        "nace pendiente: la aprueba Meta o admin-plataforma"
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
    // Meta (hoy admin-plataforma) la rechaza; el Administrador corrige el texto y la plantilla vuelve a pendiente.
    let (s, v) = m
        .como(
            comun::ADMIN,
            Method::PATCH,
            &ruta,
            Some(json!({"version": 1, "estado_meta": "rechazada"})),
        )
        .await;
    assert_eq!(
        (s, v["estado_meta"].as_str()),
        (StatusCode::OK, Some("rechazada")),
        "{v}"
    );
    let (s, v) = m
        .como(
            &m.admin.0,
            Method::PATCH,
            &ruta,
            Some(json!({"version": 2, "cuerpo": "Nuevo texto"})),
        )
        .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(
        (
            v["version"].as_i64(),
            v["cuerpo"].as_str(),
            v["estado_meta"].as_str()
        ),
        (Some(3), Some("Nuevo texto"), Some("pendiente"))
    );
    let (s, v) = m
        .como(
            comun::ADMIN,
            Method::PATCH,
            &ruta,
            Some(json!({"version": 3, "estado_meta": "rechazada"})),
        )
        .await;
    assert_eq!((s, v["version"].as_i64()), (StatusCode::OK, Some(4)), "{v}");
    let (s, v) = m
        .como(
            &m.admin.0,
            Method::PATCH,
            &ruta,
            Some(json!({"version": 2, "cuerpo": "Viejo"})),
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
    for (accion, entidad, cuantas) in [
        ("crear", "plantilla", 1),
        ("editar", "plantilla", 3),
        ("crear", "respuesta_rapida", 1),
        ("editar", "respuesta_rapida", 1),
    ] {
        assert_eq!(
            m.contar(
                "auditoria",
                &format!("accion = '{accion}' AND entidad = '{entidad}'")
            )
            .await,
            cuantas,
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
        (Method::POST, "lineas".to_owned(), linea_nueva(&m, &telefono())),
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
        // El Administrador de otra empresa no ve esta: 404.
        let (s, _, _) = comun::pedir_como(
            &m.app,
            Some(&otra.admin.0),
            metodo.clone(),
            &m.ruta(ruta),
            Some(cuerpo.clone()),
        )
        .await;
        assert_eq!(s, StatusCode::NOT_FOUND, "otra empresa {ruta}");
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

#[tokio::test]
async fn el_client_id_ya_no_existe_ni_al_crear_ni_al_editar_un_numero_ni_en_su_lectura() {
    // Aceptación: 017-A43 (retirada: ya no hay cuentas de servicio por número)
    // Seguridad: ni admin-plataforma ni el Administrador pueden fijar algo que ya no existe; el campo se rechaza y nada cambia.
    let Some(x) = Mundo::montar().await else { return };
    let (s, v) = x
        .como(
            &x.admin.0,
            Method::POST,
            "lineas",
            Some(linea_nueva(&x, &telefono())),
        )
        .await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    let nueva = v["id"].as_str().unwrap().to_owned();
    let antes = x.contar("lineas_whatsapp", "true").await;
    for token in [x.admin.0.as_str(), comun::ADMIN] {
        let mut con_cuenta = linea_nueva(&x, &telefono());
        con_cuenta["client_id"] = json!("cuenta-cualquiera");
        let (s, _) = x.como(token, Method::POST, "lineas", Some(con_cuenta)).await;
        assert!(s.is_client_error(), "crear con client_id: {s}");
        let (s, _) = x
            .como(
                token,
                Method::PATCH,
                &format!("lineas/{nueva}"),
                Some(json!({"version": 1, "client_id": "cuenta-cualquiera"})),
            )
            .await;
        assert!(s.is_client_error(), "editar con client_id: {s}");
    }
    assert_eq!(
        x.contar("lineas_whatsapp", "true").await,
        antes,
        "no se creó ninguna"
    );
    assert_eq!(
        x.contar(
            "lineas_whatsapp",
            &format!("canal_id = '{nueva}' AND version = 1")
        )
        .await,
        1,
        "la nueva no cambió"
    );
    let (_, lineas) = x.como(&x.gerencia.0, Method::GET, "lineas", None).await;
    assert!(
        lineas
            .as_array()
            .unwrap()
            .iter()
            .all(|l| l.get("client_id").is_none()),
        "{lineas}"
    );
}

/// Estado, versión y texto que tiene hoy una plantilla en la base, vista como dueño.
async fn estado_de(m: &Mundo, id: &str) -> String {
    m.escalar(&format!(
        "SELECT estado_meta || ' ' || version || ' ' || cuerpo FROM conversaciones.plantillas WHERE id = '{id}'"
    ))
    .await
}

#[tokio::test]
async fn una_plantilla_editada_vuelve_a_pendiente_y_solo_admin_plataforma_la_aprueba() {
    // Aceptación: 017-A44, 017-A45
    let Some(m) = Mundo::montar().await else { return };
    let base = json!({"linea_id": m.linea, "nombre": "aviso", "idioma": "es", "categoria": "utilidad", "cuerpo": "Hola"});
    // El Administrador no puede crearla ya aprobada (403) ni dejar rastro; sin estado nace pendiente.
    let mut aprobada = base.clone();
    aprobada["estado_meta"] = json!("aprobada");
    let antes = m.contar("plantillas", "true").await;
    let (s, v) = m
        .como(&m.admin.0, Method::POST, "plantillas", Some(aprobada.clone()))
        .await;
    assert_eq!(
        (s, v["error"]["codigo"].as_str()),
        (StatusCode::FORBIDDEN, Some("sin_permiso")),
        "{v}"
    );
    assert_eq!(m.contar("plantillas", "true").await, antes);
    let (s, v) = m.como(&m.admin.0, Method::POST, "plantillas", Some(base)).await;
    assert_eq!(
        (s, v["estado_meta"].as_str()),
        (StatusCode::CREATED, Some("pendiente")),
        "{v}"
    );
    let id = v["id"].as_str().unwrap().to_owned();
    let ruta = format!("plantillas/{id}");
    // El Administrador no la aprueba, ni con otros cambios en el mismo pedido: 403 y nada cambia.
    for cuerpo in [
        json!({"version": 1, "estado_meta": "aprobada"}),
        json!({"version": 1, "cuerpo": "Otro texto", "estado_meta": "aprobada"}),
        json!({"version": 1, "estado_meta": "pendiente"}),
    ] {
        let (s, v) = m
            .como(&m.admin.0, Method::PATCH, &ruta, Some(cuerpo.clone()))
            .await;
        assert_eq!(s, StatusCode::FORBIDDEN, "{cuerpo}: {v}");
    }
    assert_eq!(estado_de(&m, &id).await, "pendiente 1 Hola", "nada cambió");
    // Admin-plataforma (hoy hace de Meta) la aprueba.
    let (s, v) = m
        .como(
            comun::ADMIN,
            Method::PATCH,
            &ruta,
            Some(json!({"version": 1, "estado_meta": "aprobada"})),
        )
        .await;
    assert_eq!(
        (s, v["estado_meta"].as_str()),
        (StatusCode::OK, Some("aprobada")),
        "{v}"
    );
    let mut version = 2;
    // Aprobada, cualquier cambio del texto, el nombre, el idioma o la categoría la devuelve a pendiente; el mismo valor, no.
    let (s, v) = m
        .como(
            &m.admin.0,
            Method::PATCH,
            &ruta,
            Some(json!({"version": version, "cuerpo": "Hola", "nombre": "aviso"})),
        )
        .await;
    assert_eq!(
        (s, v["estado_meta"].as_str()),
        (StatusCode::OK, Some("aprobada")),
        "sin cambio real: {v}"
    );
    version += 1;
    for cambio in [
        json!({"cuerpo": "Hola, cambié el texto"}),
        json!({"nombre": "aviso2"}),
        json!({"idioma": "en"}),
        json!({"categoria": "marketing"}),
    ] {
        let (s, v) = m
            .como(
                comun::ADMIN,
                Method::PATCH,
                &ruta,
                Some(json!({"version": version, "estado_meta": "aprobada"})),
            )
            .await;
        assert_eq!(
            (s, v["estado_meta"].as_str()),
            (StatusCode::OK, Some("aprobada")),
            "{v}"
        );
        version += 1;
        let mut cuerpo = cambio.clone();
        cuerpo["version"] = json!(version);
        let (s, v) = m.como(&m.admin.0, Method::PATCH, &ruta, Some(cuerpo)).await;
        assert_eq!(
            (s, v["estado_meta"].as_str()),
            (StatusCode::OK, Some("pendiente")),
            "{cambio}: {v}"
        );
        version += 1;
    }
    // Lo mismo si lo edita admin-plataforma sin mandar estado: el texto nuevo también necesita aprobación.
    let (_, v) = m
        .como(
            comun::ADMIN,
            Method::PATCH,
            &ruta,
            Some(json!({"version": version, "estado_meta": "aprobada"})),
        )
        .await;
    assert_eq!(v["estado_meta"], "aprobada", "{v}");
    version += 1;
    let (s, v) = m
        .como(
            comun::ADMIN,
            Method::PATCH,
            &ruta,
            Some(json!({"version": version, "cuerpo": "Texto de la plataforma"})),
        )
        .await;
    assert_eq!(
        (s, v["estado_meta"].as_str()),
        (StatusCode::OK, Some("pendiente")),
        "{v}"
    );
    // La auditoría deja el cambio de estado y no guarda textos.
    assert!(
        m.contar(
            "auditoria",
            "entidad = 'plantilla' AND accion = 'editar' AND cambios->'antes'->>'estado_meta' = 'aprobada' AND cambios->'despues'->>'estado_meta' = 'pendiente'"
        )
        .await
            >= 4
    );
    assert_eq!(
        m.contar("auditoria", "cambios::text LIKE '%cambié el texto%'")
            .await,
        0
    );
}
