//! El adaptador de embeddings de Rig contra un servidor Axum de mentira que imita `POST /v1/embeddings` de OpenAI (spec
//! 025, criterio de éxito 2): 200 con vectores del ancho real, 401, 429, 500, una demora mayor al tiempo máximo y una
//! dimensión equivocada. Sin red real ni cuota: nunca se llama a OpenAI. También comprueba que la clave viaja solo en la
//! cabecera y que no sale en los errores.
#![allow(clippy::unwrap_used)]

use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::post;
use axum::{Json, Router};
use ia_application::{Destino, ErrorProveedor, ProveedorEmbeddings};
use ia_domain::DIMENSION_EMBEDDING;
use ia_outbound::{ClavesApi, RigEmbeddings};
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

const CLAVE: &str = "sk-prueba-que-no-debe-salir";

/// Qué responde el servidor falso.
#[derive(Clone, Copy)]
enum Modo {
    Bien,
    Dimension(usize),
    Estado(u16),
    Demora,
}

#[derive(Clone)]
struct Falso {
    modo: Modo,
    /// Lo que llegó: la cabecera de autorización y el cuerpo.
    vistos: Arc<Mutex<Vec<(String, Value)>>>,
}

/// Responde como OpenAI: un vector por texto (`data[i].embedding`, con su `index`) y el consumo en `usage`.
async fn manejar(State(f): State<Falso>, cabeceras: HeaderMap, Json(cuerpo): Json<Value>) -> Response {
    let autorizacion = cabeceras
        .get("authorization")
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default()
        .to_owned();
    f.vistos.lock().unwrap().push((autorizacion, cuerpo.clone()));
    let textos = cuerpo["input"].as_array().cloned().unwrap_or_default();
    let ancho = match f.modo {
        Modo::Bien => DIMENSION_EMBEDDING,
        Modo::Dimension(n) => n,
        Modo::Estado(codigo) => {
            let error = json!({"error": {"message": format!("falso {codigo} con {CLAVE}"), "code": "rate_limit_exceeded"}});
            return (StatusCode::from_u16(codigo).unwrap(), Json(error)).into_response();
        }
        Modo::Demora => {
            tokio::time::sleep(Duration::from_secs(5)).await;
            DIMENSION_EMBEDDING
        }
    };
    let datos: Vec<Value> = textos
        .iter()
        .enumerate()
        .map(|(i, _)| {
            let mut v = vec![0.0_f64; ancho];
            if let Some(x) = v.get_mut(i % ancho.max(1)) {
                *x = 1.0;
            }
            json!({"object": "embedding", "index": i, "embedding": v})
        })
        .collect();
    Json(json!({
        "object": "list",
        "data": datos,
        "model": cuerpo["model"],
        "usage": {"prompt_tokens": 7 * textos.len(), "total_tokens": 7 * textos.len()}
    }))
    .into_response()
}

/// Levanta el servidor falso en 127.0.0.1 y devuelve su dirección base (`…/v1`) y lo que va viendo.
async fn servidor(modo: Modo) -> (String, Arc<Mutex<Vec<(String, Value)>>>) {
    let vistos = Arc::new(Mutex::new(Vec::new()));
    let app = Router::new()
        .route("/v1/embeddings", post(manejar))
        .with_state(Falso {
            modo,
            vistos: vistos.clone(),
        });
    let escucha = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let direccion = format!("http://{}/v1", escucha.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(escucha, app).await });
    (direccion, vistos)
}

/// Una carpeta de claves propia de la prueba con la clave de la conexión `openai-prueba`.
fn carpeta_de_claves(nombre: &str) -> PathBuf {
    let carpeta = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../target/claves-prueba")
        .join(format!("{nombre}-{}", std::process::id()));
    std::fs::create_dir_all(&carpeta).unwrap();
    std::fs::write(carpeta.join("openai-prueba"), format!("  {CLAVE}\n")).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(
            carpeta.join("openai-prueba"),
            std::fs::Permissions::from_mode(0o600),
        )
        .unwrap();
    }
    carpeta
}

/// Usa el modelo aprobado con el nombre de archivo que recibe el adaptador.
fn destino(referencia: &str) -> Destino {
    Destino {
        modelo: "text-embedding-3-small".into(),
        referencia_secreto: referencia.into(),
    }
}

/// Conecta el adaptador de Rig al servidor local y devuelve el registro de sus llamadas.
async fn proveedor(modo: Modo, nombre: &str) -> (RigEmbeddings, Arc<Mutex<Vec<(String, Value)>>>) {
    let (direccion, vistos) = servidor(modo).await;
    let p = RigEmbeddings::nuevo(
        ClavesApi::nuevo(carpeta_de_claves(nombre)),
        Duration::from_secs(2),
        2,
    )
    .con_direccion(direccion)
    .unwrap();
    (p, vistos)
}

/// Dos textos para comprobar que Rig conserva el orden del lote.
fn textos() -> Vec<String> {
    vec!["delegar tareas".into(), "medir resultados".into()]
}

#[tokio::test]
async fn con_la_clave_de_la_conexion_devuelve_un_vector_por_texto_y_su_consumo() {
    // Aceptación: 025-R3
    let (p, vistos) = proveedor(Modo::Bien, "bien").await;
    let r = p.embeber(&destino("openai-prueba"), &textos()).await.unwrap();
    assert_eq!(r.vectores.len(), 2);
    assert!(
        r.vectores
            .iter()
            .all(|v| v.valores().len() == DIMENSION_EMBEDDING)
    );
    assert_eq!(r.consumo.tokens_entrada, 14);
    let vistos = vistos.lock().unwrap();
    assert_eq!(
        vistos[0].0,
        format!("Bearer {CLAVE}"),
        "la clave va solo en la cabecera, sin espacios"
    );
    assert_eq!(vistos[0].1["model"], "text-embedding-3-small");
    assert_eq!(vistos[0].1["dimensions"], DIMENSION_EMBEDDING);
    assert_eq!(
        vistos[0].1["input"],
        json!(["delegar tareas", "medir resultados"])
    );
}

#[tokio::test]
async fn cada_fallo_del_proveedor_tiene_su_motivo_y_ninguno_lleva_la_clave() {
    // Aceptación: 025-R4
    // Seguridad: ni la clave ni el texto del proveedor salen en el error.
    for (modo, esperado) in [
        (Modo::Estado(401), ErrorProveedor::SesionVencida),
        (Modo::Estado(403), ErrorProveedor::SesionVencida),
        (Modo::Estado(500), ErrorProveedor::Proveedor),
        (Modo::Demora, ErrorProveedor::Tiempo),
        (Modo::Dimension(3072), ErrorProveedor::SalidaInvalida),
    ] {
        let (p, _) = proveedor(modo, "fallos").await;
        let e = p.embeber(&destino("openai-prueba"), &textos()).await.unwrap_err();
        assert_eq!(e, esperado);
        assert!(!format!("{e:?} {e}").contains(CLAVE));
    }
    let (p, _) = proveedor(Modo::Estado(429), "cupo").await;
    let e = p.embeber(&destino("openai-prueba"), &textos()).await.unwrap_err();
    assert!(matches!(e, ErrorProveedor::SinCupo { .. }), "{e:?}");
}

#[tokio::test]
async fn sin_archivo_de_clave_o_con_una_referencia_que_sale_de_la_carpeta_no_llama() {
    // Seguridad: la referencia de la conexión no puede leer fuera de la carpeta de claves.
    let (p, vistos) = proveedor(Modo::Bien, "sin-clave").await;
    assert_eq!(
        p.embeber(&destino("no-existe"), &textos()).await.unwrap_err(),
        ErrorProveedor::SesionVencida
    );
    for mala in ["../openai-prueba", "/etc/passwd", "..", ""] {
        assert_eq!(
            p.embeber(&destino(mala), &textos()).await.unwrap_err(),
            ErrorProveedor::Proveedor,
            "{mala}"
        );
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::{PermissionsExt, symlink};
        let carpeta = carpeta_de_claves("sin-clave");
        symlink("openai-prueba", carpeta.join("enlace")).unwrap();
        let expuesta = carpeta.join("expuesta");
        std::fs::write(&expuesta, CLAVE).unwrap();
        std::fs::set_permissions(&expuesta, std::fs::Permissions::from_mode(0o644)).unwrap();
        for nombre in ["enlace", "expuesta"] {
            assert_eq!(
                p.embeber(&destino(nombre), &textos()).await.unwrap_err(),
                ErrorProveedor::SesionVencida,
                "{nombre}"
            );
        }
        std::fs::remove_dir_all(carpeta).unwrap();
    }
    assert!(vistos.lock().unwrap().is_empty(), "no salió ningún pedido");
}

#[tokio::test]
async fn una_direccion_que_no_es_http_no_se_acepta() {
    let p = RigEmbeddings::nuevo(ClavesApi::nuevo("/no"), Duration::from_secs(1), 1);
    assert!(p.con_direccion("ftp://127.0.0.1").is_err());
}
