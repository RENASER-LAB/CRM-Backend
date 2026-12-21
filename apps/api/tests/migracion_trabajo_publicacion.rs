//! La ia 0009 (issue #54: `ia_trabajos.publicacion_id` conectado de verdad) contra PostgreSQL con datos «viejos». Una base aparte
//! (la crea y la borra la prueba) se migra en el orden de `crm_api::migrar` con ia hasta la 0008, se llena con trabajos de las dos
//! colas y se aplica la 0009. Se comprueba: de quién es cada trabajo (`para`), que la publicación que nunca existió (o que es de otra
//! empresa) queda vacía en vez de tumbar la migración, que la clave foránea queda validada, que ningún dato se pierde y que la
//! seguridad por fila sigue forzada.
//!
//! Necesita la base de prueba; sin ella se salta, salvo con `EXIGIR_BD=1`.
#![allow(clippy::unwrap_used)]

#[path = "../../../platform/tests/apoyo/base_aparte.rs"]
mod base_aparte;

use base_aparte::{aplicadas, en_base_aparte, todas_forzadas};
use kernel::EmpresaId;
use plataforma::bd::{self, transaccion_de};
use sqlx::{AssertSqlSafe, PgPool};
use uuid::Uuid;

/// La última migración de ia que ya estaba aplicada antes de la 0009.
const ANTES: i64 = 8;

/// La base de antes: todo lo que ia referencia, en el orden de `crm_api::migrar`, e ia hasta la 0008.
async fn base_de_antes(pool: &PgPool) {
    bd::migrar(pool, empresas_outbound::migraciones(), empresas_outbound::ESQUEMA)
        .await
        .unwrap();
    bd::migrar(pool, usuarios_outbound::migraciones(), usuarios_outbound::ESQUEMA)
        .await
        .unwrap();
    bd::migrar(
        pool,
        identidad_outbound::migraciones(),
        identidad_outbound::ESQUEMA,
    )
    .await
    .unwrap();
    bd::migrar(
        pool,
        integraciones_outbound::migraciones(),
        integraciones_outbound::ESQUEMA,
    )
    .await
    .unwrap();
    bd::migrar(
        pool,
        notificaciones_outbound::migraciones(),
        notificaciones_outbound::ESQUEMA,
    )
    .await
    .unwrap();
    bd::migrar(
        pool,
        contactos_outbound::migraciones(),
        contactos_outbound::ESQUEMA,
    )
    .await
    .unwrap();
    bd::migrar(pool, archivos_outbound::migraciones(), archivos_outbound::ESQUEMA)
        .await
        .unwrap();
    bd::migrar(
        pool,
        conversaciones_outbound::migraciones(),
        conversaciones_outbound::ESQUEMA,
    )
    .await
    .unwrap();
    bd::migrar_hasta(
        pool,
        publicaciones_outbound::migraciones(),
        publicaciones_outbound::ESQUEMA,
        publicaciones_outbound::ANTES_DE_CAMPANAS,
    )
    .await
    .unwrap();
    bd::migrar_hasta(
        pool,
        seguimiento_outbound::migraciones(),
        seguimiento_outbound::ESQUEMA,
        seguimiento_outbound::ANTES_DE_CAMPANAS,
    )
    .await
    .unwrap();
    bd::migrar(pool, ventas_outbound::migraciones(), ventas_outbound::ESQUEMA)
        .await
        .unwrap();
    bd::migrar(pool, eventos_outbound::migraciones(), eventos_outbound::ESQUEMA)
        .await
        .unwrap();
    bd::migrar(pool, anuncios_outbound::migraciones(), anuncios_outbound::ESQUEMA)
        .await
        .unwrap();
    bd::migrar(pool, campanas_outbound::migraciones(), campanas_outbound::ESQUEMA)
        .await
        .unwrap();
    bd::migrar_hasta(pool, ia_outbound::migraciones(), ia_outbound::ESQUEMA, ANTES)
        .await
        .unwrap();
}

/// Lo cargado de una empresa: su id, la publicación que sí existe y la campaña.
struct Empresa {
    id: Uuid,
    publicacion: Uuid,
    campana: Uuid,
    persona: Uuid,
}

/// Una empresa con una marca, una persona, una publicación real y una campaña, escritas por el dueño dentro de su empresa.
async fn sembrar(pool: &PgPool, n: &str) -> Empresa {
    let id: Uuid =
        sqlx::query_scalar("INSERT INTO empresas.empresas (nombre, slug) VALUES ('Vieja', $1) RETURNING id")
            .bind(format!(
                "vieja-54-{n}-{}",
                &Uuid::new_v4().simple().to_string()[..8]
            ))
            .fetch_one(pool)
            .await
            .unwrap();
    let mut tx = transaccion_de(pool, EmpresaId::desde(id)).await.unwrap();
    let campana: Uuid = sqlx::query_scalar(AssertSqlSafe(format!(
        "WITH m AS (INSERT INTO empresas.marcas (empresa_id, nombre, nombre_corto, color) VALUES ('{id}', 'Marca', 'M', '#000000') RETURNING id),
         u AS (INSERT INTO usuarios.usuarios (email, nombre) VALUES ('v54{n}{num}@x.pe', 'Persona') RETURNING id),
         p AS (INSERT INTO ventas.productos (empresa_id, marca_id, nombre, tipo, precio, moneda, estado)
               SELECT '{id}', m.id, 'P', 'evento', 1, 'PEN', 'a_la_venta' FROM m RETURNING id),
         px AS (INSERT INTO anuncios.recursos (empresa_id, marca_id, tipo, nombre, texto, tiene_permiso)
                SELECT '{id}', m.id, 'pixel_meta', 'pixel', '{num}', true FROM m RETURNING id),
         c AS (INSERT INTO anuncios.cuentas_anuncios (empresa_id, plataforma, nombre, id_externo, estado, pixel_recurso_id)
               SELECT '{id}', 'meta', 'C', 'act_{num}', 'conectada', px.id FROM px RETURNING id)
         INSERT INTO campanas.campanas (empresa_id, producto_id, cuenta_anuncios_id, nombre, codigo, estado, creado_por)
         SELECT '{id}', p.id, c.id, 'Campaña', '{codigo}', 'borrador', u.id FROM p, c, u RETURNING id",
        num = Uuid::now_v7().as_u128() % 1_000_000_000_000,
        codigo = &Uuid::new_v4().simple().to_string()[..8],
    )))
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    let (persona, marca): (Uuid, Uuid) = sqlx::query_as(
        "SELECT c.creado_por, p.marca_id FROM campanas.campanas c JOIN ventas.productos p ON (p.empresa_id, p.id) = (c.empresa_id, c.producto_id) WHERE c.id = $1",
    )
    .bind(campana)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    let publicacion: Uuid = sqlx::query_scalar(
        "INSERT INTO publicaciones.publicaciones (empresa_id, marca_id, autor_id, formato, origen, proporcion, titulo, texto, destino, estado)
         VALUES ($1, $2, $3, 'imagen', 'ia', 'cuadrada', 't', 't', 'ninguno', 'borrador') RETURNING id",
    )
    .bind(id)
    .bind(marca)
    .bind(persona)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    sqlx::query("INSERT INTO publicaciones.publicacion_laminas (empresa_id, publicacion_id, orden) VALUES ($1, $2, 1)")
        .bind(id)
        .bind(publicacion)
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    Empresa {
        id,
        publicacion,
        campana,
        persona,
    }
}

/// Un trabajo de publicación como lo dejaba la cola antes: `publicacion_id` con el id reservado (exista o no).
async fn trabajo_de_publicacion(
    pool: &PgPool,
    e: &Empresa,
    clave: &str,
    publicacion: Uuid,
    estado: &str,
    lamina: Option<i16>,
) {
    let mut tx = transaccion_de(pool, EmpresaId::desde(e.id)).await.unwrap();
    let terminado = if estado == "en_cola" { "NULL" } else { "now()" };
    sqlx::query(AssertSqlSafe(format!(
        "INSERT INTO ia.ia_trabajos (empresa_id, tarea, publicacion_id, lamina_orden, solicitado_por, clave, entrada, estado, terminado_en)
         VALUES ($1, 'texto', $2, $3, $4, $5, '{{}}'::jsonb, '{estado}', {terminado})"
    )))
    .bind(e.id)
    .bind(publicacion)
    .bind(lamina)
    .bind(e.persona)
    .bind(clave)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
}

/// (clave, para, publicacion_id, campana_id) de cada trabajo de la empresa, por clave.
async fn filas(pool: &PgPool, e: &Empresa) -> Vec<(String, String, Option<Uuid>, Option<Uuid>)> {
    let mut tx = transaccion_de(pool, EmpresaId::desde(e.id)).await.unwrap();
    let v =
        sqlx::query_as("SELECT clave, para, publicacion_id, campana_id FROM ia.ia_trabajos ORDER BY clave")
            .fetch_all(&mut *tx)
            .await
            .unwrap();
    tx.rollback().await.unwrap();
    v
}

/// 54-M1: la 0009 marca de quién es cada trabajo, deja vacía la publicación que nunca existió o que es de otra empresa, conserva la
/// que sí existe (y la de una lámina) y la clave foránea queda validada, sin perder filas y con FORCE.
#[tokio::test]
async fn la_0009_conecta_los_trabajos_viejos_y_vacia_las_publicaciones_que_nunca_existieron() {
    en_base_aparte("crm_t54", |pool| async move {
        base_de_antes(&pool).await;
        let a = sembrar(&pool, "a").await;
        let b = sembrar(&pool, "b").await;
        // Terminado con su publicación; fallido y en cola con un id reservado que nunca se creó; uno de la empresa B que apunta a
        // la publicación de A (otra empresa); uno de la lámina 1 de una publicación que sí existe.
        trabajo_de_publicacion(&pool, &a, "a-terminado", a.publicacion, "terminado", None).await;
        trabajo_de_publicacion(&pool, &a, "a-fallido", Uuid::now_v7(), "fallido", None).await;
        trabajo_de_publicacion(&pool, &a, "a-en-cola", Uuid::now_v7(), "en_cola", None).await;
        trabajo_de_publicacion(&pool, &a, "a-lamina", a.publicacion, "terminado", Some(1)).await;
        trabajo_de_publicacion(&pool, &b, "b-ajeno", a.publicacion, "fallido", None).await;
        let mut tx = transaccion_de(&pool, EmpresaId::desde(a.id)).await.unwrap();
        sqlx::query(
            "INSERT INTO ia.ia_trabajos (empresa_id, tarea, campana_id, solicitado_por, clave, entrada)
             VALUES ($1, 'texto', $2, $3, 'a-pagina', '{}'::jsonb)",
        )
        .bind(a.id)
        .bind(a.campana)
        .bind(a.persona)
        .execute(&mut *tx)
        .await
        .unwrap();
        tx.commit().await.unwrap();
        assert_eq!(aplicadas(&pool, "ia").await, ANTES);

        bd::migrar(&pool, ia_outbound::migraciones(), ia_outbound::ESQUEMA).await.unwrap();

        assert_eq!(aplicadas(&pool, "ia").await, ANTES + 1, "la 0009 quedó aplicada");
        let de_a = filas(&pool, &a).await;
        let esperado = |clave: &str, para: &str, publicacion, campana| (clave.to_owned(), para.to_owned(), publicacion, campana);
        assert_eq!(
            de_a,
            vec![
                esperado("a-en-cola", "publicacion", None, None),
                esperado("a-fallido", "publicacion", None, None),
                esperado("a-lamina", "publicacion", Some(a.publicacion), None),
                esperado("a-pagina", "campana", None, Some(a.campana)),
                esperado("a-terminado", "publicacion", Some(a.publicacion), None),
            ]
        );
        assert_eq!(
            filas(&pool, &b).await,
            vec![esperado("b-ajeno", "publicacion", None, None)],
            "la publicación de otra empresa no cuenta"
        );
        let (existe, validada): (i64, i64) = sqlx::query_as(
            "SELECT count(*), count(*) FILTER (WHERE convalidated) FROM pg_constraint WHERE conname = 'ia_trabajos_publicacion'",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!((existe, validada), (1, 1), "la clave a la publicación existe y está validada");
        assert!(
            todas_forzadas(&pool, &["ia.ia_trabajos", "publicaciones.publicaciones"]).await,
            "alguna tabla quedó sin FORCE ROW LEVEL SECURITY"
        );
        // Volver a arrancar no cambia nada.
        bd::migrar(&pool, ia_outbound::migraciones(), ia_outbound::ESQUEMA).await.unwrap();
        assert_eq!(filas(&pool, &a).await, de_a);
    })
    .await;
}
