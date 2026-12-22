//! Viajes SQL al aprobar y publicar (023-R20). Las preparaciones y el fallo simulado quedan fuera de cada pedido medido.
use super::{Medidor, comun_pub, pedir_como};
use axum::http::{Method, StatusCode};
use kernel::{EmpresaId, MarcaId};
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

/// Crea un destino válido para las tres decisiones con el canal de Instagram que administra Rosa.
async fn destino(m: &Medidor<'_>, token: &str, empresa: EmpresaId, marca: MarcaId) -> Value {
    let ruta = format!("/v1/empresas/{empresa}/canales");
    let entrada = json!({"plataforma":"instagram","nombre":"Escuela","id_externo":format!("ig-{empresa}"),"marca_id":marca.valor()});
    let (estado, canal, _) = pedir_como(m.app, Some(token), Method::POST, &ruta, Some(entrada)).await;
    assert_eq!(estado, StatusCode::CREATED, "{canal}");
    json!({"destinos":[{"canal_id":canal["id"],"ubicacion":"feed"}],"vistos":[]})
}

/// Deja el destino aprobado como rechazado en el simulador para medir un reintento manual.
async fn rechazo(pool: &PgPool, empresa: EmpresaId, id: &str) {
    let mut tx = plataforma::bd::transaccion_de(pool, empresa).await.unwrap();
    let cambio = sqlx::query("UPDATE publicaciones.publicacion_destinos SET estado='fallida', error='simulado' WHERE empresa_id=$1 AND id=$2")
        .bind(empresa.valor()).bind(id.parse::<Uuid>().unwrap()).execute(&mut *tx).await.unwrap();
    assert_eq!(cambio.rows_affected(), 1);
    tx.commit().await.unwrap();
}

/// Mide las consultas en la misma empresa y marca, incluidas las métricas del destino programado.
async fn consultas(m: &mut Medidor<'_>, token: &str, base: &str, publicacion: Uuid, destino: &str) {
    for (nombre, ruta) in [
        (
            "GET /v1/empresas/{id}/publicaciones/{publicacion}/salida",
            format!("{base}/{publicacion}/salida"),
        ),
        (
            "GET /v1/empresas/{id}/publicaciones/calendario",
            format!("{base}/calendario?desde=2030-01-01T00:00:00Z&hasta=2030-01-08T00:00:00Z"),
        ),
        (
            "GET /v1/empresas/{id}/publicaciones/cuentas",
            format!("{base}/cuentas"),
        ),
        (
            "GET /v1/empresas/{id}/publicaciones/{publicacion}/laminas/{orden}/imagen",
            format!("{base}/{publicacion}/laminas/1/imagen"),
        ),
        (
            "GET /v1/empresas/{id}/publicaciones/no-salieron",
            format!("{base}/no-salieron"),
        ),
        (
            "GET /v1/empresas/{id}/publicaciones/aprobacion/reglas",
            format!("{base}/aprobacion/reglas"),
        ),
        (
            "GET /v1/empresas/{id}/publicaciones/destinos/{destino}/metricas",
            format!("{base}/destinos/{destino}/metricas"),
        ),
    ] {
        m.medir(nombre, StatusCode::OK, token, Method::GET, &ruta, None)
            .await;
    }
}

/// Con un solo destino por pieza, mide los comandos y las lecturas con el registro de sentencias de la API.
pub(super) async fn recorrer(
    m: &mut Medidor<'_>,
    token: &str,
    pool: &PgPool,
    empresa: EmpresaId,
    marca: MarcaId,
    autor: Uuid,
    p: Uuid,
) {
    let base = format!("/v1/empresas/{empresa}/publicaciones");
    let cuerpo = destino(m, token, empresa, marca).await;
    let f = m
        .medir(
            "PUT /v1/empresas/{id}/publicaciones/{publicacion}/destinos",
            StatusCode::OK,
            token,
            Method::PUT,
            &format!("{base}/{p}/destinos"),
            Some(cuerpo.clone()),
        )
        .await;
    let id = f["destinos"][0]["id"].as_str().unwrap();
    comun_pub::imagen_guardada(pool, &super::CARPETA, empresa, p, 1).await;
    consultas(m, token, &base, p, id).await;
    m.medir(
        "POST /v1/empresas/{id}/publicaciones/{publicacion}/aprobar",
        StatusCode::OK,
        token,
        Method::POST,
        &format!("{base}/{p}/aprobar"),
        Some(json!({"vistos": [{"id": id, "programada_para": f["destinos"][0]["programada_para"]}]})),
    )
    .await;
    rechazo(pool, empresa, id).await;
    let ruta = format!("{base}/{p}/destinos/{id}");
    m.medir(
        "POST /v1/empresas/{id}/publicaciones/{publicacion}/destinos/{destino}/reintentar",
        StatusCode::OK,
        token,
        Method::POST,
        &format!("{ruta}/reintentar"),
        Some(json!({})),
    )
    .await;
    m.medir(
        "POST /v1/empresas/{id}/publicaciones/{publicacion}/destinos/{destino}/cancelar",
        StatusCode::OK,
        token,
        Method::POST,
        &format!("{ruta}/cancelar"),
        None,
    )
    .await;
    let directa = comun_pub::por_aprobar(pool, empresa, marca, autor, 1).await;
    let (estado, _, _) = pedir_como(
        m.app,
        Some(token),
        Method::PUT,
        &format!("{base}/{directa}/destinos"),
        Some(cuerpo),
    )
    .await;
    assert_eq!(estado, StatusCode::OK);
    m.medir(
        "POST /v1/empresas/{id}/publicaciones/{publicacion}/salida-directa",
        StatusCode::OK,
        token,
        Method::POST,
        &format!("{base}/{directa}/salida-directa"),
        Some(json!({})),
    )
    .await;
    let devuelta = comun_pub::por_aprobar(pool, empresa, marca, autor, 1).await;
    m.medir(
        "POST /v1/empresas/{id}/publicaciones/{publicacion}/devolver",
        StatusCode::OK,
        token,
        Method::POST,
        &format!("{base}/{devuelta}/devolver"),
        Some(json!({"nota":"Otra foto"})),
    )
    .await;
    m.medir(
        "PUT /v1/empresas/{id}/publicaciones/aprobacion/formatos/{formato}",
        StatusCode::OK,
        token,
        Method::PUT,
        &format!("{base}/aprobacion/formatos/imagen"),
        Some(json!({"requiere":true})),
    )
    .await;
    m.medir(
        "PUT /v1/empresas/{id}/publicaciones/aprobacion/revisar-todo",
        StatusCode::OK,
        token,
        Method::PUT,
        &format!("{base}/aprobacion/revisar-todo"),
        Some(json!({"activo":true})),
    )
    .await;
}
