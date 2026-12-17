//! Lo común de las pruebas de integración de IA contra PostgreSQL 18 de prueba: base migrada, empresas, marcas, conexiones y
//! rutas de prueba, y un reloj que la prueba mueve. Necesitan `TEST_DATABASE_URL` (crm_app) y
//! `TEST_DATABASE_URL_MIGRACIONES` (dueño de las tablas); sin ellas se saltan, salvo con `EXIGIR_BD=1`, que las hace fallar.
#![allow(dead_code, clippy::unwrap_used)]

use ia_application::Reloj;
use kernel::{EmpresaId, MarcaId};
use plataforma::bd::{self, transaccion_de};
use sqlx::PgPool;
use std::sync::{Arc, Mutex};
use time::OffsetDateTime;
use uuid::Uuid;

/// Migra una sola vez por proceso de prueba (en el orden de `crm_api::migrar`: lo que ia referencia y luego ia), como dueño
/// de las tablas.
static MIGRADO: tokio::sync::OnceCell<()> = tokio::sync::OnceCell::const_new();

/// El pool de `crm_app` ya migrado; `None` si no hay base y no se exige.
pub async fn pool_migrado() -> Option<PgPool> {
    let (Ok(url), Ok(url_dueno)) = (
        std::env::var("TEST_DATABASE_URL"),
        std::env::var("TEST_DATABASE_URL_MIGRACIONES"),
    ) else {
        assert!(
            std::env::var("EXIGIR_BD").is_err(),
            "faltan las URL de la base de prueba y EXIGIR_BD=1 las exige"
        );
        eprintln!("sin TEST_DATABASE_URL y TEST_DATABASE_URL_MIGRACIONES: se salta la prueba de integración");
        return None;
    };
    MIGRADO
        .get_or_init(|| async {
            let dueno = bd::conectar_para_migrar(&url_dueno).await.unwrap();
            bd::migrar(
                &dueno,
                empresas_outbound::migraciones(),
                empresas_outbound::ESQUEMA,
            )
            .await
            .unwrap();
            bd::migrar(
                &dueno,
                usuarios_outbound::migraciones(),
                usuarios_outbound::ESQUEMA,
            )
            .await
            .unwrap();
            bd::migrar(
                &dueno,
                contactos_outbound::migraciones(),
                contactos_outbound::ESQUEMA,
            )
            .await
            .unwrap();
            bd::migrar(
                &dueno,
                archivos_outbound::migraciones(),
                archivos_outbound::ESQUEMA,
            )
            .await
            .unwrap();
            bd::migrar(
                &dueno,
                publicaciones_outbound::migraciones(),
                publicaciones_outbound::ESQUEMA,
            )
            .await
            .unwrap();
            bd::migrar(
                &dueno,
                conversaciones_outbound::migraciones(),
                conversaciones_outbound::ESQUEMA,
            )
            .await
            .unwrap();
            bd::migrar(&dueno, ia_outbound::migraciones(), ia_outbound::ESQUEMA)
                .await
                .unwrap();
            dueno.close().await;
        })
        .await;
    Some(bd::conectar(&url, 16).await.unwrap())
}

/// Una empresa nueva (crm_app puede insertar empresas).
pub async fn empresa(pool: &PgPool) -> EmpresaId {
    let slug = format!("ia-{}", &Uuid::new_v4().simple().to_string()[..12]);
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO empresas.empresas (nombre, slug) VALUES ('Prueba IA', $1) RETURNING id",
    )
    .bind(slug)
    .fetch_one(pool)
    .await
    .unwrap();
    EmpresaId::desde(id)
}

/// Una marca nueva de la empresa.
pub async fn marca(pool: &PgPool, empresa: EmpresaId) -> MarcaId {
    let mut tx = transaccion_de(pool, empresa).await.unwrap();
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO empresas.marcas (empresa_id, nombre, nombre_corto, color)
         VALUES ($1, $2, 'M', '#aabbcc') RETURNING id",
    )
    .bind(empresa.valor())
    .bind(format!("Marca {}", Uuid::new_v4()))
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    MarcaId::desde(id)
}

/// Una conexión de la empresa; devuelve su id. `secreto` es la referencia (nunca el secreto).
pub async fn conexion(
    pool: &PgPool,
    empresa: EmpresaId,
    metodo: &str,
    estado: &str,
    cupo_vuelve_en: Option<OffsetDateTime>,
) -> Uuid {
    let proveedor = "openai";
    let secreto = (estado != "por_vincular").then(|| format!("sesion-{}", Uuid::new_v4().simple()));
    let mut tx = transaccion_de(pool, empresa).await.unwrap();
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO ia.conexiones_ia (empresa_id, nombre, proveedor, metodo, estado, cupo_vuelve_en, secreto_ref)
         VALUES ($1, $2, $3, $4, $5, $6, $7) RETURNING id",
    )
    .bind(empresa.valor())
    .bind(format!("Cuenta {}", Uuid::new_v4()))
    .bind(proveedor)
    .bind(metodo)
    .bind(estado)
    .bind(cupo_vuelve_en)
    .bind(secreto)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    id
}

/// Una ruta de la empresa (o de una marca) hacia la conexión.
pub async fn ruta(
    pool: &PgPool,
    empresa: EmpresaId,
    tarea: &str,
    marca: Option<MarcaId>,
    orden: i16,
    conexion: Uuid,
    modelo: &str,
) {
    let mut tx = transaccion_de(pool, empresa).await.unwrap();
    sqlx::query(
        "INSERT INTO ia.ia_rutas (empresa_id, tarea, marca_id, orden, conexion_id, proveedor, metodo, modelo)
         SELECT $1, $2, $3, $4, c.id, c.proveedor, c.metodo, $6 FROM ia.conexiones_ia c WHERE c.id = $5",
    )
    .bind(empresa.valor())
    .bind(tarea)
    .bind(marca.map(MarcaId::valor))
    .bind(orden)
    .bind(conexion)
    .bind(modelo)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
}

/// Un reloj que la prueba mueve a voluntad.
#[derive(Clone)]
pub struct RelojDePrueba(Arc<Mutex<OffsetDateTime>>);

impl RelojDePrueba {
    /// Arranca en la hora real de ahora: las filas de la base llevan `creado_en` reciente.
    pub fn nuevo() -> Self {
        Self(Arc::new(Mutex::new(OffsetDateTime::now_utc())))
    }

    pub fn avanzar(&self, segundos: i64) {
        *self.0.lock().unwrap() += time::Duration::seconds(segundos);
    }
}

impl Reloj for RelojDePrueba {
    fn ahora(&self) -> OffsetDateTime {
        *self.0.lock().unwrap()
    }
}

/// ¿El error de SQLx es el código de PostgreSQL `codigo`? (`42501` = sin permiso, `23514` = CHECK, `23505` = única,
/// `23503` = foránea, `42P17`…).
pub fn es_codigo(e: &sqlx::Error, codigo: &str) -> bool {
    matches!(e, sqlx::Error::Database(d) if d.code().as_deref() == Some(codigo))
}

/// Cuántas filas de `tabla` ve la empresa, con la seguridad por fila aplicada y sin ningún filtro propio.
pub async fn filas_vistas_por(pool: &PgPool, empresa: EmpresaId, tabla: &str) -> i64 {
    let mut tx = transaccion_de(pool, empresa).await.unwrap();
    let n = sqlx::query_scalar(sqlx::AssertSqlSafe(format!("SELECT count(*) FROM ia.{tabla}")))
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    n
}

/// Una persona nueva (`usuarios.usuarios`): a quien apuntan `titular_id`, `solicitado_por` y `aprobada_por` (issue #46).
pub async fn persona(pool: &PgPool) -> Uuid {
    sqlx::query_scalar(
        "INSERT INTO usuarios.usuarios (email, nombre) VALUES ($1, 'Persona de prueba') RETURNING id",
    )
    .bind(format!("ia-{}@prueba.test", Uuid::new_v4().simple()))
    .fetch_one(pool)
    .await
    .unwrap()
}

/// Una publicación en borrador con una lámina (orden 1) de la marca, escrita por `autor`; devuelve su id.
pub async fn publicacion_con_lamina(pool: &PgPool, empresa: EmpresaId, marca: MarcaId, autor: Uuid) -> Uuid {
    let mut tx = transaccion_de(pool, empresa).await.unwrap();
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO publicaciones.publicaciones (empresa_id, marca_id, autor_id, formato, origen, proporcion, titulo, texto, destino, estado)
         VALUES ($1, $2, $3, 'imagen', 'ia', 'cuadrada', 't', 't', 'ninguno', 'borrador') RETURNING id",
    )
    .bind(empresa.valor())
    .bind(marca.valor())
    .bind(autor)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    sqlx::query("INSERT INTO publicaciones.publicacion_laminas (empresa_id, publicacion_id, orden) VALUES ($1, $2, 1)")
        .bind(empresa.valor())
        .bind(id)
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    id
}

/// Una conversación abierta de la empresa (con su contacto y su canal); devuelve su id.
pub async fn conversacion(pool: &PgPool, empresa: EmpresaId) -> Uuid {
    let mut tx = transaccion_de(pool, empresa).await.unwrap();
    let contacto: Uuid = sqlx::query_scalar(
        "INSERT INTO contactos.contactos (empresa_id, nombre) VALUES ($1, 'Contacto de prueba') RETURNING id",
    )
    .bind(empresa.valor())
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    let canal: Uuid = sqlx::query_scalar(
        "INSERT INTO conversaciones.canales (empresa_id, plataforma, nombre, id_externo)
         VALUES ($1, 'instagram', 'Canal de prueba', $2) RETURNING id",
    )
    .bind(empresa.valor())
    .bind(Uuid::new_v4().simple().to_string())
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO conversaciones.conversaciones (empresa_id, contacto_id, canal_id) VALUES ($1, $2, $3) RETURNING id",
    )
    .bind(empresa.valor())
    .bind(contacto)
    .bind(canal)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    id
}

/// ¿El error es una clave foránea rota (23503) de la restricción `nombre`? Así una prueba dice cuál clave la rechazó.
pub fn rompe_la_clave(e: &sqlx::Error, nombre: &str) -> bool {
    matches!(e, sqlx::Error::Database(d) if d.code().as_deref() == Some("23503") && d.constraint() == Some(nombre))
}
