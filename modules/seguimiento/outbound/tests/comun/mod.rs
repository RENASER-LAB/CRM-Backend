//! Lo común de las pruebas de integración de las claves foráneas de seguimiento (issue #51) contra PostgreSQL 18 de prueba: la base
//! migrada, y filas de ejemplo (empresa, marca, persona, canal, publicación, contacto y oportunidad). Los ayudantes sirven con
//! cualquier pool (el de `crm_app` o el de dueño de una base aparte): escriben con la empresa fijada. Necesitan
//! `TEST_DATABASE_URL` y `TEST_DATABASE_URL_MIGRACIONES`; sin ellas se saltan, salvo con `EXIGIR_BD=1`.
#![allow(dead_code, clippy::unwrap_used)]

use kernel::EmpresaId;
use plataforma::bd::{self, transaccion_de};
use sqlx::PgPool;
use uuid::Uuid;

/// Migra los módulos que seguimiento referencia, en el orden de `crm_api::migrar`, y después seguimiento. `hasta` limita
/// seguimiento a esa migración (la base «de antes» de una migración que se prueba con datos); `None` migra todo.
pub async fn migrar_todo(dueno: &PgPool, hasta: Option<i64>) {
    bd::migrar(
        dueno,
        empresas_outbound::migraciones(),
        empresas_outbound::ESQUEMA,
    )
    .await
    .unwrap();
    bd::migrar(
        dueno,
        usuarios_outbound::migraciones(),
        usuarios_outbound::ESQUEMA,
    )
    .await
    .unwrap();
    bd::migrar(
        dueno,
        contactos_outbound::migraciones(),
        contactos_outbound::ESQUEMA,
    )
    .await
    .unwrap();
    bd::migrar(
        dueno,
        archivos_outbound::migraciones(),
        archivos_outbound::ESQUEMA,
    )
    .await
    .unwrap();
    bd::migrar(
        dueno,
        conversaciones_outbound::migraciones(),
        conversaciones_outbound::ESQUEMA,
    )
    .await
    .unwrap();
    bd::migrar_hasta(
        dueno,
        publicaciones_outbound::migraciones(),
        publicaciones_outbound::ESQUEMA,
        publicaciones_outbound::ANTES_DE_CAMPANAS,
    )
    .await
    .unwrap();
    match hasta {
        None => bd::migrar_hasta(
            dueno,
            seguimiento_outbound::migraciones(),
            seguimiento_outbound::ESQUEMA,
            seguimiento_outbound::ANTES_DE_CAMPANAS,
        )
        .await
        .unwrap(),
        Some(n) => migrar_seguimiento_hasta(dueno, n).await.unwrap(),
    }
}

/// Migra seguimiento solo hasta la migración `n`, sin las que vienen después: la usan [`migrar_todo`] para la base «de antes» y
/// las pruebas que aplican una sola migración sobre datos, así no las cambia una migración más nueva.
pub async fn migrar_seguimiento_hasta(dueno: &PgPool, n: i64) -> Result<(), sqlx::Error> {
    let mut m = seguimiento_outbound::migraciones();
    m.create_schema(seguimiento_outbound::ESQUEMA);
    m.dangerous_set_table_name(format!("{}._sqlx_migrations", seguimiento_outbound::ESQUEMA));
    m.run_to(n, dueno).await?;
    Ok(())
}

/// Migra una sola vez por proceso de prueba, como dueño de las tablas.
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
            migrar_todo(&dueno, None).await;
            dueno.close().await;
        })
        .await;
    Some(bd::conectar(&url, 16).await.unwrap())
}

/// Una empresa nueva.
pub async fn empresa(pool: &PgPool) -> EmpresaId {
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO empresas.empresas (nombre, slug) VALUES ('Prueba seguimiento', $1) RETURNING id",
    )
    .bind(format!("seg-{}", &Uuid::new_v4().simple().to_string()[..12]))
    .fetch_one(pool)
    .await
    .unwrap();
    EmpresaId::desde(id)
}

/// Una persona nueva (`usuarios.usuarios`), sin membresía en ninguna empresa: a quien apuntan `cambiado_por` y `autor_id`.
pub async fn persona(pool: &PgPool) -> Uuid {
    sqlx::query_scalar(
        "INSERT INTO usuarios.usuarios (email, nombre) VALUES ($1, 'Persona de prueba') RETURNING id",
    )
    .bind(format!("seg-{}@prueba.test", Uuid::new_v4().simple()))
    .fetch_one(pool)
    .await
    .unwrap()
}

/// Un `INSERT … RETURNING id` de la empresa, con la empresa en `$1` y lo demás que ponga `enlazar`.
async fn crear(
    pool: &PgPool,
    empresa: EmpresaId,
    sql: &'static str,
    enlazar: impl FnOnce(Consulta) -> Consulta,
) -> Uuid {
    let mut tx = transaccion_de(pool, empresa).await.unwrap();
    let id = enlazar(sqlx::query_scalar(sql).bind(empresa.valor()))
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    id
}

/// Una marca nueva de la empresa.
pub async fn marca(pool: &PgPool, empresa: EmpresaId) -> Uuid {
    crear(
        pool,
        empresa,
        "INSERT INTO empresas.marcas (empresa_id, nombre, nombre_corto, color) VALUES ($1, $2, 'M', '#aabbcc') RETURNING id",
        |q| q.bind(format!("Marca {}", Uuid::new_v4())),
    )
    .await
}

/// Un canal nuevo de la empresa.
pub async fn canal(pool: &PgPool, empresa: EmpresaId) -> Uuid {
    crear(
        pool,
        empresa,
        "INSERT INTO conversaciones.canales (empresa_id, plataforma, nombre, id_externo) VALUES ($1, 'instagram', 'Canal', $2) RETURNING id",
        |q| q.bind(Uuid::new_v4().simple().to_string()),
    )
    .await
}

/// Una publicación en borrador de la marca, escrita por `autor`.
pub async fn publicacion(pool: &PgPool, empresa: EmpresaId, marca: Uuid, autor: Uuid) -> Uuid {
    crear(
        pool,
        empresa,
        "INSERT INTO publicaciones.publicaciones (empresa_id, marca_id, autor_id, formato, origen, proporcion, titulo, texto, destino, estado)
         VALUES ($1, $2, $3, 'imagen', 'ia', 'cuadrada', 't', 't', 'ninguno', 'borrador') RETURNING id",
        |q| q.bind(marca).bind(autor),
    )
    .await
}

/// Un contacto nuevo de la empresa.
pub async fn contacto(pool: &PgPool, empresa: EmpresaId) -> Uuid {
    crear(
        pool,
        empresa,
        "INSERT INTO contactos.contactos (empresa_id, nombre) VALUES ($1, 'Contacto de prueba') RETURNING id",
        |q| q,
    )
    .await
}

/// Una oportunidad nueva del contacto en la marca (las dos de la empresa).
pub async fn oportunidad(pool: &PgPool, empresa: EmpresaId, contacto: Uuid, marca: Uuid) -> Uuid {
    crear(
        pool,
        empresa,
        "INSERT INTO seguimiento.oportunidades (empresa_id, contacto_id, marca_id) VALUES ($1, $2, $3) RETURNING id",
        |q| q.bind(contacto).bind(marca),
    )
    .await
}

/// Un lead nuevo del contacto con su canal y publicación (vacíos o no), de origen `landing`.
pub async fn lead(
    pool: &PgPool,
    empresa: EmpresaId,
    contacto: Uuid,
    canal: Option<Uuid>,
    publicacion: Option<Uuid>,
) -> Uuid {
    crear(
        pool,
        empresa,
        "INSERT INTO seguimiento.leads (empresa_id, contacto_id, canal_id, publicacion_id, origen)
         VALUES ($1, $2, $3, $4, 'landing') RETURNING id",
        |q| q.bind(contacto).bind(canal).bind(publicacion),
    )
    .await
}

/// Un `query_scalar` con su `bind` ya hecho (`$1` = empresa).
pub type Consulta = sqlx::query::QueryScalar<'static, sqlx::Postgres, Uuid, sqlx::postgres::PgArguments>;
