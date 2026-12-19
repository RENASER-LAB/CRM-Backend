//! El trabajo que vence las ofertas de la lista de espera (spec 020, 020-E12) con la app completa y PostgreSQL de verdad: una
//! oferta vencida pasa al siguiente sin que nadie lo pida, auditada como sistema; dos pasadas a la vez (dos servicios) no ofrecen
//! dos veces; y el trabajo no toca lo de otra empresa más que con su propia transacción.
//!
//! Necesitan la base de prueba (`TEST_DATABASE_URL` y `TEST_DATABASE_URL_MIGRACIONES`); sin ella se saltan, salvo con
//! `EXIGIR_BD=1` (lo pone `scripts/verificar.sh`).
#![allow(clippy::unwrap_used)]

mod comun;
mod comun_fase5;

use axum::Router;
use axum::http::{Method, StatusCode};
use comun::pedir_como;
use comun_fase5::{Equipo, app_con_capturas, equipo};
use kernel::EmpresaId;
use plataforma::bd::transaccion_de;
use plataforma::config::Ofertas;
use serde_json::json;
use sqlx::PgPool;
use std::time::Duration;
use tokio::sync::watch;
use uuid::Uuid;

/// Un contacto nuevo de la empresa, sembrado con SQL (los contactos son de otro módulo).
async fn contacto(pool: &PgPool, e: &Equipo, nombre: &str) -> Uuid {
    let empresa = EmpresaId::desde(e.empresa.parse().unwrap());
    let mut tx = transaccion_de(pool, empresa).await.unwrap();
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO contactos.contactos (empresa_id, nombre) VALUES ($1, $2) RETURNING id",
    )
    .bind(empresa.valor())
    .bind(nombre)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    id
}

/// Un evento gratis de 1 cupo dentro de 30 días: Ana se inscribe y cancela, Bea y Carla esperan (en ese orden) y Atención le
/// ofrece el cupo a Bea. Devuelve la empresa, la fecha y los contactos de Bea y Carla.
async fn con_oferta_a_bea(app: &Router, pool: &PgPool) -> (Equipo, Uuid, Uuid, Uuid) {
    let e = equipo(app).await;
    let base = format!("/v1/empresas/{}", e.empresa);
    let inicia = time::OffsetDateTime::now_utc() + time::Duration::days(30);
    let cuerpo = json!({
        "marca_id": e.marca, "nombre": "Retiro", "precio_centimos": 0, "moneda": "PEN", "porcentaje_separacion": 50,
        "fecha": {"inicia_en": inicia.format(&time::format_description::well_known::Rfc3339).unwrap(),
                  "modalidad": "presencial", "lugar": "Lima", "cupos": 1}
    });
    let (s, ev, _) = pedir_como(
        app,
        Some(&e.gerencia),
        Method::POST,
        &format!("{base}/eventos"),
        Some(cuerpo),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED, "{ev}");
    let producto = ev["producto_id"].as_str().unwrap().to_owned();
    let fecha: Uuid = ev["fechas"][0]["id"].as_str().unwrap().parse().unwrap();
    let ana = contacto(pool, &e, "Ana Paredes").await;
    let (s, ins, _) = pedir_como(
        app,
        Some(&e.atencion),
        Method::POST,
        &format!("{base}/inscripciones"),
        Some(json!({"fecha_id": fecha, "contacto_id": ana, "acompanantes": 0})),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED, "{ins}");
    let espera = format!("{base}/eventos/{producto}/lista-espera");
    let mut esperan = vec![];
    for nombre in ["Bea Quispe", "Carla Ruiz"] {
        let c = contacto(pool, &e, nombre).await;
        let cuerpo = json!({"fecha_id": fecha, "contacto_id": c});
        let (s, r, _) = pedir_como(app, Some(&e.atencion), Method::POST, &espera, Some(cuerpo)).await;
        assert_eq!(s, StatusCode::CREATED, "{r}");
        esperan.push(c);
    }
    let cancelar = format!("{base}/inscripciones/{}/cancelacion", ins["id"].as_str().unwrap());
    let (s, r, _) = pedir_como(app, Some(&e.atencion), Method::POST, &cancelar, None).await;
    assert!(s.is_success(), "{s} {r}");
    let (s, r, _) = pedir_como(
        app,
        Some(&e.atencion),
        Method::POST,
        &format!("{espera}/ofrecer"),
        Some(json!({"fecha_id": fecha})),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{r}");
    assert_eq!(
        r["oferta"]["contacto_id"],
        esperan[0].to_string(),
        "el cupo es de Bea"
    );
    (e, fecha, esperan[0], esperan[1])
}

/// Hace que las ofertas vigentes de la fecha hayan vencido hace una hora (como si pasaran 13 horas), con la transacción de la
/// empresa.
async fn vencer_ya(pool: &PgPool, e: &Equipo, fecha: Uuid) {
    let empresa = EmpresaId::desde(e.empresa.parse().unwrap());
    let mut tx = transaccion_de(pool, empresa).await.unwrap();
    sqlx::query(
        "UPDATE eventos.lista_espera SET ofrecido_en = now() - interval '13 hours', ofrecido_hasta = now() - interval '1 hour'
         WHERE empresa_id = $1 AND fecha_evento_id = $2 AND ofrecido_hasta > now()",
    )
    .bind(empresa.valor())
    .bind(fecha)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
}

/// Quiénes tienen una oferta vigente en la fecha, y cuántas ofertas auditó el sistema en la empresa.
async fn estado(pool: &PgPool, e: &Equipo, fecha: Uuid) -> (Vec<Uuid>, i64) {
    let empresa = EmpresaId::desde(e.empresa.parse().unwrap());
    let mut tx = transaccion_de(pool, empresa).await.unwrap();
    let vigentes = sqlx::query_scalar(
        "SELECT contacto_id FROM eventos.lista_espera
         WHERE empresa_id = $1 AND fecha_evento_id = $2 AND ofrecido_hasta > now() ORDER BY contacto_id",
    )
    .bind(empresa.valor())
    .bind(fecha)
    .fetch_all(&mut *tx)
    .await
    .unwrap();
    let del_sistema = sqlx::query_scalar(
        "SELECT COUNT(*) FROM eventos.auditoria
         WHERE empresa_id = $1 AND actor_tipo = 'sistema' AND usuario_id IS NULL AND entidad = 'oferta_de_cupo'",
    )
    .bind(empresa.valor())
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    (vigentes, del_sistema)
}

#[tokio::test]
async fn la_oferta_vencida_pasa_al_siguiente_sin_que_nadie_lo_pida() {
    // Aceptación: 020-E12
    let Some((app, pool)) = app_con_capturas().await else {
        return;
    };
    let (e, fecha, bea, carla) = con_oferta_a_bea(&app, &pool).await;
    // Otra empresa con su propia oferta vigente: el trabajo no la toca.
    let (otra, fecha_otra, bea_otra, _) = con_oferta_a_bea(&app, &pool).await;
    assert_eq!(estado(&pool, &e, fecha).await, (vec![bea], 0));
    vencer_ya(&pool, &e, fecha).await;
    let (avisar, aviso) = watch::channel(false);
    let config = Ofertas {
        encendido: true,
        intervalo: Duration::from_millis(50),
    };
    let tarea = crm_api::trabajador_de_ofertas(&pool, config, aviso).unwrap();
    let mut visto = (vec![], 0);
    for _ in 0..100 {
        visto = estado(&pool, &e, fecha).await;
        if !visto.0.is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    avisar.send(true).unwrap();
    tokio::time::timeout(Duration::from_secs(5), tarea)
        .await
        .expect("el trabajador no terminó al apagarse")
        .unwrap();
    assert_eq!(
        visto,
        (vec![carla], 1),
        "el cupo pasó a Carla, auditado como sistema"
    );
    assert_eq!(
        estado(&pool, &otra, fecha_otra).await,
        (vec![bea_otra], 0),
        "la oferta vigente de la otra empresa sigue igual"
    );
}

#[tokio::test]
async fn el_trabajo_apagado_no_se_lanza() {
    let Some((_, pool)) = app_con_capturas().await else {
        return;
    };
    let (_avisar, aviso) = watch::channel(false);
    let config = Ofertas {
        encendido: false,
        intervalo: Duration::from_millis(50),
    };
    assert!(crm_api::trabajador_de_ofertas(&pool, config, aviso).is_none());
}

#[tokio::test]
async fn dos_pasadas_a_la_vez_no_ofrecen_dos_veces() {
    // Aceptación: 020-E12
    let Some((app, pool)) = app_con_capturas().await else {
        return;
    };
    let (e, fecha, _, _) = con_oferta_a_bea(&app, &pool).await;
    vencer_ya(&pool, &e, fecha).await;
    let (uno, dos) = (
        crm_api::eventos::trabajo_de_ofertas(&pool),
        crm_api::eventos::trabajo_de_ofertas(&pool),
    );
    let (a, b) = tokio::join!(uno.pasada(), dos.pasada());
    a.unwrap();
    b.unwrap();
    let (vigentes, del_sistema) = estado(&pool, &e, fecha).await;
    assert_eq!(vigentes.len(), 1, "un solo cupo, una sola oferta");
    assert_eq!(del_sistema, 1, "una sola oferta auditada");
}
