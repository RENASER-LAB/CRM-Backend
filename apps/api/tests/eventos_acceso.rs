//! Cada ruta de eventos (spec 020, 020-H1) responde 401 sin sesión, 403 sin el permiso y 404 para lo de otra empresa, con la app
//! completa y PostgreSQL de verdad. Para el 403 se usa una persona cuyo rol se queda sin ningún permiso (las rutas de lectura las
//! ven los cinco roles base, así que ningún rol base sirve).
//!
//! Necesitan la base de prueba (`TEST_DATABASE_URL` y `TEST_DATABASE_URL_MIGRACIONES`); sin ella se saltan, salvo con
//! `EXIGIR_BD=1` (lo pone `scripts/verificar.sh`).
#![allow(clippy::unwrap_used)]

mod comun;
mod comun_fase5;

use axum::Router;
use axum::http::{Method, StatusCode};
use comun::{pedir, pedir_como, rol};
use comun_fase5::{Equipo, app_con_capturas, equipo};
use serde_json::{Value, json};
use uuid::Uuid;

/// Deja el rol de Marketing de la empresa sin ningún permiso (como admin de plataforma), para probar el 403 de toda ruta.
async fn marketing_sin_permisos(app: &Router, e: &Equipo) {
    let id = rol(app, &e.empresa, "Marketing").await;
    let ruta = format!("/v1/empresas/{}/roles/{id}/permisos", e.empresa);
    let (s, actual, _) = pedir(app, Method::GET, &ruta, None).await;
    assert_eq!(s, StatusCode::OK, "{actual}");
    let cuerpo = json!({"version": actual["version"], "permisos": []});
    let (s, r, _) = pedir(app, Method::PUT, &ruta, Some(cuerpo)).await;
    assert!(s.is_success(), "{s} {r}");
}

/// Todas las rutas de eventos con un cuerpo válido (si lo piden), sobre ids que no existen: el 401, el 403 y el 404 se deciden
/// antes de buscarlos.
fn rutas(e: &Equipo) -> Vec<(Method, String, Option<Value>)> {
    let base = format!("/v1/empresas/{}", e.empresa);
    let (p, f, i) = (Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4());
    let fecha = json!({"inicia_en": "2030-01-10T15:00:00Z", "modalidad": "presencial", "cupos": 5});
    let evento = json!({
        "marca_id": e.marca, "nombre": "Taller", "precio_centimos": 100, "moneda": "PEN", "porcentaje_separacion": 50,
        "fecha": fecha
    });
    vec![
        (Method::GET, format!("{base}/eventos"), None),
        (Method::GET, format!("{base}/eventos/resumen"), None),
        (Method::POST, format!("{base}/eventos"), Some(evento)),
        (Method::GET, format!("{base}/eventos/{p}"), None),
        (
            Method::PATCH,
            format!("{base}/eventos/{p}"),
            Some(json!({"dirige": "Ana"})),
        ),
        (
            Method::POST,
            format!("{base}/eventos/{p}/fechas"),
            Some(fecha.clone()),
        ),
        (
            Method::PATCH,
            format!("{base}/eventos/{p}/fechas/{f}"),
            Some(fecha),
        ),
        (Method::GET, format!("{base}/eventos/{p}/inscripciones"), None),
        (
            Method::POST,
            format!("{base}/inscripciones"),
            Some(json!({"fecha_id": f, "contacto_id": i, "acompanantes": 0})),
        ),
        (
            Method::POST,
            format!("{base}/inscripciones/{i}/cancelacion"),
            None,
        ),
        (
            Method::POST,
            format!("{base}/eventos/{p}/grupo"),
            Some(json!({"inscripciones": [i]})),
        ),
        (
            Method::POST,
            format!("{base}/eventos/{p}/check-in"),
            Some(json!({"codigo": "TAL-0001"})),
        ),
        (Method::GET, format!("{base}/eventos/{p}/puerta?buscar=ana"), None),
        (Method::POST, format!("{base}/inscripciones/{i}/llegada"), None),
        (Method::DELETE, format!("{base}/inscripciones/{i}/llegada"), None),
        (Method::GET, format!("{base}/eventos/{p}/lista-espera"), None),
        (
            Method::POST,
            format!("{base}/eventos/{p}/lista-espera"),
            Some(json!({"fecha_id": f, "contacto_id": i})),
        ),
        (
            Method::POST,
            format!("{base}/eventos/{p}/lista-espera/ofrecer"),
            Some(json!({"fecha_id": f})),
        ),
        (Method::GET, format!("{base}/pagos/excepciones"), None),
        (Method::GET, format!("{base}/pagos/confirmados"), None),
        (Method::GET, format!("{base}/pagos/por-revisar"), None),
        (Method::GET, format!("{base}/cobranza"), None),
        (Method::GET, format!("{base}/reembolsos/por-aprobar"), None),
    ]
}

#[tokio::test]
async fn cada_ruta_de_eventos_pide_sesion_permiso_y_empresa() {
    // Aceptación: 020-H1
    // Seguridad: 401, 403 y 404 en las 23 rutas de eventos
    let Some((app, _)) = app_con_capturas().await else {
        return;
    };
    let (e, otra) = (equipo(&app).await, equipo(&app).await);
    marketing_sin_permisos(&app, &e).await;
    let rutas = rutas(&e);
    assert_eq!(rutas.len(), 23, "las rutas de eventos montadas");
    for (metodo, ruta, cuerpo) in &rutas {
        let (s, r, _) = pedir_como(&app, None, metodo.clone(), ruta, cuerpo.clone()).await;
        assert_eq!(s, StatusCode::UNAUTHORIZED, "sin sesión: {metodo} {ruta} {r}");
        let (s, r, _) = pedir_como(&app, Some(&e.marketing), metodo.clone(), ruta, cuerpo.clone()).await;
        assert_eq!(s, StatusCode::FORBIDDEN, "sin el permiso: {metodo} {ruta} {r}");
        let (s, r, _) = pedir_como(&app, Some(&otra.admin), metodo.clone(), ruta, cuerpo.clone()).await;
        assert_eq!(s, StatusCode::NOT_FOUND, "otra empresa: {metodo} {ruta} {r}");
    }
}

#[tokio::test]
async fn la_confirmacion_a_mano_ya_no_existe() {
    // Seguridad: una inscripción solo se confirma con un pago aprobado o por ser gratis (aclarado 23)
    let Some((app, _)) = app_con_capturas().await else {
        return;
    };
    let e = equipo(&app).await;
    let ruta = format!(
        "/v1/empresas/{}/inscripciones/{}/confirmacion",
        e.empresa,
        Uuid::new_v4()
    );
    let (s, _, _) = pedir_como(&app, Some(&e.admin), Method::POST, &ruta, None).await;
    assert!(
        s == StatusCode::NOT_FOUND || s == StatusCode::METHOD_NOT_ALLOWED,
        "la ruta no está montada: {s}"
    );
}
