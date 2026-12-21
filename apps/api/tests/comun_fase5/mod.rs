//! Lo que comparten las pruebas HTTP de la fase 5 (ventas y eventos): la app con o sin carpeta de capturas, un pedido con
//! cuerpo binario y un equipo con una persona de cada rol que usan.
#![allow(dead_code, clippy::unwrap_used)]

use crate::comun::{self, agregar, correo, crear_empresa, pedir, pedir_como};
use axum::Router;
use axum::body::Body;
use axum::http::{Method, Request, StatusCode};
use kernel::EmpresaId;
use plataforma::bd::transaccion_de;
use serde_json::json;
use sqlx::PgPool;
use std::time::Duration;
use tower::ServiceExt;
use uuid::Uuid;

/// Una imagen PNG mínima válida para el tipo (solo su firma y unos bytes).
pub const PNG: [u8; 12] = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 9, 8, 7, 6];

/// La app con carpeta de archivos (para las capturas) en una carpeta temporal propia de la prueba.
pub async fn app_con_capturas() -> Option<(Router, PgPool)> {
    let pool = comun::pool_migrado().await?;
    let dir = std::env::temp_dir().join(format!("ventas-capturas-{}", Uuid::new_v4()));
    let app = crm_api::aplicacion_con_archivos(
        pool.clone(),
        Duration::from_secs(10),
        comun::keycloak().await,
        Some(dir),
    )
    .unwrap();
    Some((app, pool))
}

/// La app sin carpeta de archivos: las rutas de captura deben decir que no están disponibles.
pub async fn app_sin_capturas() -> Option<(Router, PgPool)> {
    comun::app().await
}

/// Un pedido crudo con cuerpo binario: devuelve estado, cabeceras y bytes.
pub async fn crudo(
    app: &Router,
    token: Option<&str>,
    metodo: Method,
    ruta: &str,
    tipo: Option<&str>,
    cuerpo: Vec<u8>,
) -> (StatusCode, axum::http::HeaderMap, Vec<u8>) {
    let mut req = Request::builder().method(metodo).uri(ruta);
    if let Some(t) = token {
        req = req.header("authorization", format!("Bearer {t}"));
    }
    if let Some(t) = tipo {
        req = req.header("content-type", t);
    }
    let r = app
        .clone()
        .oneshot(req.body(Body::from(cuerpo)).unwrap())
        .await
        .unwrap();
    let (estado, cabeceras) = (r.status(), r.headers().clone());
    let bytes = axum::body::to_bytes(r.into_body(), 1 << 24)
        .await
        .unwrap()
        .to_vec();
    (estado, cabeceras, bytes)
}

/// Una empresa con su marca y una persona de cada rol que usa ventas. Los tokens son `persona:<correo>`.
pub struct Equipo {
    pub empresa: String,
    pub marca: String,
    pub admin: String,
    pub gerencia: String,
    pub atencion: String,
    pub marketing: String,
}

pub async fn equipo(app: &Router) -> Equipo {
    let empresa = crear_empresa(app).await["id"].as_str().unwrap().to_owned();
    let mut tokens = vec![];
    for rol in ["Administrador", "Gerencia", "Atención al cliente", "Marketing"] {
        let c = correo("ventas");
        agregar(app, &empresa, &c, rol).await;
        tokens.push(format!("persona:{c}"));
    }
    let cuerpo = json!({"nombre": "Escuela", "nombre_corto": "ESC", "color": "#C8102E"});
    let (s, m, _) = pedir(
        app,
        Method::POST,
        &format!("/v1/empresas/{empresa}/marcas"),
        Some(cuerpo),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED, "{m}");
    let mut t = tokens.into_iter();
    Equipo {
        empresa,
        marca: m["id"].as_str().unwrap().to_owned(),
        admin: t.next().unwrap(),
        gerencia: t.next().unwrap(),
        atencion: t.next().unwrap(),
        marketing: t.next().unwrap(),
    }
}

/// Un producto de S/ 280 a la venta (lo crea y lo pasa a la venta Gerencia) y un pedido suyo de un ítem, sembrados con SQL (crear
/// el pedido es de eventos). Devuelve (producto, pedido).
pub async fn producto_y_pedido(app: &Router, pool: &PgPool, e: &Equipo) -> (String, Uuid) {
    let ruta = format!("/v1/empresas/{}/productos", e.empresa);
    let cuerpo = json!({"marca_id": e.marca, "nombre": "Retiro", "tipo": "evento", "precio_centimos": 28000, "moneda": "PEN"});
    let (s, p, _) = pedir_como(app, Some(&e.gerencia), Method::POST, &ruta, Some(cuerpo)).await;
    assert_eq!(s, StatusCode::CREATED, "{p}");
    let id = p["id"].as_str().unwrap().to_owned();
    let (s, p, _) = pedir_como(
        app,
        Some(&e.gerencia),
        Method::PATCH,
        &format!("{ruta}/{id}"),
        Some(json!({"estado": "a_la_venta"})),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{p}");
    let empresa = EmpresaId::desde(e.empresa.parse().unwrap());
    let mut tx = transaccion_de(pool, empresa).await.unwrap();
    let contacto: Uuid =
        sqlx::query_scalar("INSERT INTO contactos.contactos (empresa_id) VALUES ($1) RETURNING id")
            .bind(empresa.valor())
            .fetch_one(&mut *tx)
            .await
            .unwrap();
    let pedido: Uuid = sqlx::query_scalar(
        "INSERT INTO ventas.pedidos (empresa_id, contacto_id, estado, moneda) VALUES ($1, $2, 'abierto', 'PEN') RETURNING id",
    )
    .bind(empresa.valor())
    .bind(contacto)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO ventas.pedido_items (empresa_id, pedido_id, producto_id, cantidad, precio_unitario, descuento)
         VALUES ($1, $2, $3, 1, 280, 0)",
    )
    .bind(empresa.valor())
    .bind(pedido)
    .bind(id.parse::<Uuid>().unwrap())
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    (id, pedido)
}
