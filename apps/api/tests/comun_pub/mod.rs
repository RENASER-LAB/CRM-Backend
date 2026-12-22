//! Lo que comparten las pruebas HTTP del agente de publicaciones (`publicaciones.rs` y `agente.rs`): un pedido con un
//! `x-request-id` a elección, una empresa con una persona de cada rol que importa y publicaciones de ejemplo guardadas
//! por el puerto de escritura. Se suma a `comun` (login y base de prueba), que no se toca.
#![allow(clippy::unwrap_used, dead_code)]

use crate::comun::{self, agregar, crear_empresa, pedir_como};
use axum::Router;
use axum::body::Body;
use axum::http::{Method, Request, StatusCode};
use kernel::{EmpresaId, MarcaId};
use plataforma::bd::transaccion_de;
use publicaciones_application::ports::outbound::{
    AvisoDePublicacion, DejarPorAprobar, GuardarArchivoDeLamina, GuardarPublicacion, PublicacionId,
    PublicacionNueva,
};
use publicaciones_domain::{
    Formato, Lamina, Laminas, Plataforma, Proporcion, Publicacion, ReglaLaminas, ReglaRed,
    normalizar_hashtags,
};
use publicaciones_outbound::EscrituraPublicacionesPg;
use serde_json::{Value, json};
use sqlx::PgPool;
use tower::ServiceExt;
use uuid::Uuid;

/// Una empresa con su gente y una marca activa.
#[derive(Clone)]
pub struct Escenario {
    pub empresa: String,
    pub marca: String,
    pub admin: String,
    pub marketing: String,
    pub atencion: String,
    /// El id del usuario de Marketing (para suspenderlo).
    pub marketing_id: String,
}

impl Escenario {
    pub fn empresa_id(&self) -> EmpresaId {
        EmpresaId::desde(self.empresa.parse().unwrap())
    }

    pub fn marca_id(&self) -> MarcaId {
        MarcaId::desde(self.marca.parse().unwrap())
    }

    /// ` /v1/empresas/{id}/publicaciones…` con lo que siga.
    pub fn ruta(&self, resto: &str) -> String {
        format!("/v1/empresas/{}/publicaciones{resto}", self.empresa)
    }
}

/// Crea una empresa, una persona de Administrador, una de Marketing y una de Atención al cliente, y una marca activa.
pub async fn escenario(app: &Router) -> Escenario {
    let e = crear_empresa(app).await;
    let empresa = e["id"].as_str().unwrap().to_owned();
    let mut tokens = Vec::new();
    let mut marketing_id = String::new();
    for rol in ["Administrador", "Marketing", "Atención al cliente"] {
        let c = comun::correo("persona");
        let id = agregar(app, &empresa, &c, rol).await;
        if rol == "Marketing" {
            marketing_id = id;
        }
        tokens.push(format!("persona:{c}"));
    }
    let (s, m, _) = pedir_como(
        app,
        Some(&tokens[0]),
        Method::POST,
        &format!("/v1/empresas/{empresa}/marcas"),
        Some(json!({"nombre": format!("Escuela {}", Uuid::new_v4().simple()), "nombre_corto": "ER", "color": "#c8102e"})),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED, "{m}");
    Escenario {
        marca: m["id"].as_str().unwrap().to_owned(),
        empresa,
        admin: tokens[0].clone(),
        marketing: tokens[1].clone(),
        atencion: tokens[2].clone(),
        marketing_id,
    }
}

/// Un pedido con el token y, si se da, ese `x-request-id` (el id que identifica el pedido). Devuelve estado y cuerpo.
pub async fn pedir_con_id(
    app: &Router,
    token: Option<&str>,
    metodo: Method,
    ruta: &str,
    cuerpo: Option<Value>,
    request_id: Option<&str>,
) -> (StatusCode, Value) {
    let mut req = Request::builder().method(metodo).uri(ruta);
    if let Some(t) = token {
        req = req.header("authorization", format!("Bearer {t}"));
    }
    if let Some(id) = request_id {
        req = req.header("x-request-id", id);
    }
    let body = match cuerpo {
        Some(v) => {
            req = req.header("content-type", "application/json");
            Body::from(v.to_string())
        }
        None => Body::empty(),
    };
    let r = app.clone().oneshot(req.body(body).unwrap()).await.unwrap();
    let estado = r.status();
    let bytes = axum::body::to_bytes(r.into_body(), 1 << 20).await.unwrap();
    (estado, serde_json::from_slice(&bytes).unwrap_or(Value::Null))
}

/// El cuerpo de un pedido de imagen para la marca del escenario.
pub fn pedido_imagen(e: &Escenario) -> Value {
    json!({"marca": e.marca, "formato": "imagen", "tema": "Cómo fijar tu precio"})
}

/// Una persona nueva en `usuarios.usuarios`: `autor_id` es una clave foránea a ella (issue #46).
pub async fn persona(pool: &PgPool) -> Uuid {
    sqlx::query_scalar(
        "INSERT INTO usuarios.usuarios (email, nombre) VALUES ($1, 'Autor de prueba') RETURNING id",
    )
    .bind(format!("autor-{}@prueba.test", Uuid::new_v4().simple()))
    .fetch_one(pool)
    .await
    .unwrap()
}

/// Una publicación en borrador de `n` láminas, con tres hashtags y los avisos dados, de un autor que existe (se crea).
pub async fn publicacion(
    pool: &PgPool,
    empresa: EmpresaId,
    marca: MarcaId,
    n: u16,
    avisos: Vec<AvisoDePublicacion>,
) -> PublicacionNueva {
    publicacion_de(persona(pool).await, empresa, marca, n, avisos)
}

/// Una pieza completa de un solicitante conocido para comprobar quién puede darle salida directa.
fn publicacion_de(
    autor: Uuid,
    empresa: EmpresaId,
    marca: MarcaId,
    n: u16,
    avisos: Vec<AvisoDePublicacion>,
) -> PublicacionNueva {
    let laminas: Vec<Lamina> = (1..=n)
        .map(|o| Lamina::nueva(o, Some(&format!("Lámina {o}"))).unwrap())
        .collect();
    let regla = ReglaRed::nueva(Plataforma::Instagram, 5, 2200).unwrap();
    let hashtags = normalizar_hashtags(Some("#EscuelaRenaser"), &["Precios", "#Gestión"], &regla);
    let publicacion = Publicacion::nueva_borrador(
        if n == 1 {
            Formato::Imagen
        } else {
            Formato::Carrusel
        },
        Proporcion::Retrato,
        "Cómo fijar tu precio",
        "Tu precio dice quién eres.",
        hashtags,
        Laminas::nuevas(laminas).unwrap(),
        &ReglaLaminas::nueva(1, 10).unwrap(),
    )
    .unwrap();
    PublicacionNueva {
        id: PublicacionId::desde(Uuid::new_v4()),
        empresa,
        marca,
        autor,
        campana: None,
        publicacion,
        auditoria: None,
        avisos,
    }
}

/// Deja la pieza de ese solicitante por aprobar con un archivo por cada lámina.
pub async fn por_aprobar(pool: &PgPool, empresa: EmpresaId, marca: MarcaId, autor: Uuid, n: u16) -> Uuid {
    let nueva = publicacion_de(autor, empresa, marca, n, vec![]);
    let escritura = EscrituraPublicacionesPg::nuevo(pool.clone());
    assert!(escritura.guardar(&nueva).await.unwrap());
    for orden in 1..=n {
        escritura
            .asignar(empresa, nueva.id, orden, archivo(pool, empresa).await, None)
            .await
            .unwrap();
    }
    escritura
        .dejar_por_aprobar(empresa, nueva.id, None)
        .await
        .unwrap();
    nueva.id.valor()
}

/// Registra un archivo en la empresa (solo el registro) y devuelve su id.
pub async fn archivo(pool: &PgPool, empresa: EmpresaId) -> Uuid {
    let mut tx = transaccion_de(pool, empresa).await.unwrap();
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO archivos.archivos (empresa_id, ruta, tipo_mime, bytes, huella)
         VALUES ($1, 'x', 'image/png', 1, $2) RETURNING id",
    )
    .bind(empresa.valor())
    .bind(format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple()))
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    id
}

/// Una imagen PNG mínima: su firma y unos bytes.
pub const PNG: [u8; 12] = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 9, 8, 7, 6];

/// Guarda [`PNG`] de verdad en la carpeta de archivos y la deja como la imagen de esa lámina.
pub async fn imagen_guardada(
    pool: &PgPool,
    dir: &std::path::Path,
    empresa: EmpresaId,
    publicacion: Uuid,
    orden: i16,
) {
    use archivos_api::GuardarArchivo;
    use archivos_outbound::{AlmacenEnDisco, EscrituraArchivosPg};
    let guardar = archivos_application::ServicioComandosArchivos::nuevo(
        EscrituraArchivosPg::nuevo(pool.clone()),
        EscrituraArchivosPg::nuevo(pool.clone()),
        AlmacenEnDisco::nuevo(dir.to_owned()),
        std::num::NonZeroU64::new(1 << 20).unwrap(),
    );
    let id = guardar
        .guardar(empresa, PNG.to_vec(), "image/png", None)
        .await
        .unwrap();
    let mut tx = transaccion_de(pool, empresa).await.unwrap();
    let cambio = sqlx::query(
        "UPDATE publicaciones.publicacion_laminas SET archivo_id = $4
         WHERE empresa_id = $1 AND publicacion_id = $2 AND orden = $3",
    )
    .bind(empresa.valor())
    .bind(publicacion)
    .bind(orden)
    .bind(id.valor())
    .execute(&mut *tx)
    .await
    .unwrap();
    assert_eq!(cambio.rows_affected(), 1);
    tx.commit().await.unwrap();
}

/// Los trabajos de la cola de IA de la empresa con esa clave: (estado, motivo del fallo, entrada como texto).
pub async fn trabajos_con_clave(
    pool: &PgPool,
    empresa: EmpresaId,
    clave: &str,
) -> Vec<(String, Option<String>, String)> {
    let mut tx = transaccion_de(pool, empresa).await.unwrap();
    let filas = sqlx::query_as(
        "SELECT estado, motivo_fallo, entrada::text FROM ia.ia_trabajos WHERE empresa_id = $1 AND clave = $2",
    )
    .bind(empresa.valor())
    .bind(clave)
    .fetch_all(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    filas
}

/// Cuántos trabajos hay en la cola de IA de la empresa.
pub async fn cuantos_trabajos(pool: &PgPool, empresa: EmpresaId) -> i64 {
    let mut tx = transaccion_de(pool, empresa).await.unwrap();
    let n = sqlx::query_scalar("SELECT count(*) FROM ia.ia_trabajos WHERE empresa_id = $1")
        .bind(empresa.valor())
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    n
}

/// Un material de Studios con permiso de uso para esa marca, guardado por el puerto de escritura (fuera de lo medido).
pub async fn material_de_studios(pool: &PgPool, empresa: EmpresaId, marca: MarcaId) -> Uuid {
    use studios_application::ports::outbound::{ActorAuditoria, DatosAuditoria, Materiales};
    use studios_domain::{DatosMaterial, Material, RutaRelativa};
    let id = Uuid::now_v7();
    let m = Material::nuevo(DatosMaterial {
        id,
        empresa,
        marca,
        ruta: RutaRelativa::nueva("curso.mp4").unwrap(),
        huella: Uuid::new_v4().simple().to_string() + &Uuid::new_v4().simple().to_string(),
        duracion_ms: 60_000,
        con_permiso_uso: true,
        permiso_vence_en: None,
        registrado_por: persona(pool).await,
    })
    .unwrap();
    let auditoria = DatosAuditoria {
        actor: ActorAuditoria::Sistema,
        usuario: None,
        accion: "registrar_material",
    };
    studios_outbound::MaterialesPg::nuevo(pool.clone())
        .registrar(&m, &auditoria)
        .await
        .unwrap();
    id
}

/// Pone una producción de Studios en revisión como lo haría el trabajador (con el dueño de las tablas) y devuelve su versión.
pub async fn producir_en_revision(empresa: EmpresaId, id: Uuid) -> i32 {
    let dueno =
        plataforma::bd::conectar_para_migrar(&std::env::var("TEST_DATABASE_URL_MIGRACIONES").unwrap())
            .await
            .unwrap();
    // El dueño de las tablas también está sujeto a la seguridad por fila (FORCE): se fija la empresa como lo hace la app.
    let mut tx = transaccion_de(&dueno, empresa).await.unwrap();
    let version: i32 = sqlx::query_scalar(
        "UPDATE studios.producciones SET estado = 'revision', etapa = 'revision', ruta_video = 'x/y/1.mp4', version = version + 1
         WHERE empresa_id = $1 AND id = $2 RETURNING version",
    )
    .bind(empresa.valor())
    .bind(id)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    dueno.close().await;
    version
}
