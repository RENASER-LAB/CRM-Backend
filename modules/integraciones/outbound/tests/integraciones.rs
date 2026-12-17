//! La tabla de integraciones contra PostgreSQL 18 de prueba (spec 023, P13): seguridad por fila entre empresas, mínimo privilegio
//! (sin DELETE ni UPDATE del token por referencia) y la clave foránea a la membresía de la MISMA empresa.
//!
//! Necesita `TEST_DATABASE_URL` (crm_app) y `TEST_DATABASE_URL_MIGRACIONES` (dueño de las tablas); sin ellas se salta, salvo con
//! `EXIGIR_BD=1` (lo pone `scripts/verificar.sh`), que la hace fallar. Base desechable: `scripts/bd-prueba.sh`.
#![allow(clippy::unwrap_used)]

use kernel::EmpresaId;
use plataforma::bd::{self, transaccion_de};
use sqlx::PgPool;
use uuid::Uuid;

/// El pool de `crm_app` con empresas, usuarios e integraciones ya migrados por el dueño; `None` si no hay base y no se exige.
async fn pool_migrado() -> Option<PgPool> {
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
    let dueno = bd::conectar_para_migrar(&url_dueno).await.unwrap();
    for (migrador, esquema) in [
        (empresas_outbound::migraciones(), empresas_outbound::ESQUEMA),
        (usuarios_outbound::migraciones(), usuarios_outbound::ESQUEMA),
        (
            integraciones_outbound::migraciones(),
            integraciones_outbound::ESQUEMA,
        ),
    ] {
        bd::migrar(&dueno, migrador, esquema).await.unwrap();
    }
    dueno.close().await;
    Some(bd::conectar(&url, 4).await.unwrap())
}

/// Una empresa con una persona y su membresía (crm_app puede crearlas); devuelve la empresa y la membresía.
async fn empresa_con_membresia(pool: &PgPool) -> (EmpresaId, Uuid) {
    let sufijo = Uuid::new_v4().simple().to_string();
    let empresa: Uuid =
        sqlx::query_scalar("INSERT INTO empresas.empresas (nombre, slug) VALUES ('Prueba', $1) RETURNING id")
            .bind(format!("int-{}", &sufijo[..12]))
            .fetch_one(pool)
            .await
            .unwrap();
    let empresa = EmpresaId::desde(empresa);
    let usuario: Uuid = sqlx::query_scalar(
        "INSERT INTO usuarios.usuarios (email, nombre) VALUES ($1, 'Persona') RETURNING id",
    )
    .bind(format!("int-{sufijo}@prueba.test"))
    .fetch_one(pool)
    .await
    .unwrap();
    let mut tx = transaccion_de(pool, empresa).await.unwrap();
    let rol: Uuid = sqlx::query_scalar(
        "INSERT INTO usuarios.roles (empresa_id, nombre) VALUES ($1, 'Propio') RETURNING id",
    )
    .bind(empresa.valor())
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    let membresia: Uuid = sqlx::query_scalar(
        "INSERT INTO usuarios.membresias (empresa_id, usuario_id, rol_id, nombre) VALUES ($1, $2, $3, 'Persona') RETURNING id",
    )
    .bind(empresa.valor())
    .bind(usuario)
    .bind(rol)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    (empresa, membresia)
}

/// Inserta una integración de Meta en `empresa` conectada por `membresia`, en una transacción fijada a `fijada`.
async fn insertar(
    pool: &PgPool,
    fijada: EmpresaId,
    empresa: EmpresaId,
    membresia: Uuid,
) -> Result<Uuid, sqlx::Error> {
    let mut tx = transaccion_de(pool, fijada).await.unwrap();
    let id = sqlx::query_scalar(
        "INSERT INTO integraciones.integraciones
           (empresa_id, proveedor, tipo_token, id_externo, secreto_ref, conectada_por, estado, conectada_en)
         VALUES ($1, 'meta', 'bisu', $2, 'secretos/meta/renaser', $3, 'activa', now()) RETURNING id",
    )
    .bind(empresa.valor())
    .bind(format!("cartera-{}", Uuid::new_v4().simple()))
    .bind(membresia)
    .fetch_one(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(id)
}

/// El código SQLSTATE de un error de la base.
fn codigo(e: &sqlx::Error) -> String {
    e.as_database_error()
        .and_then(|d| d.code().map(|c| c.into_owned()))
        .unwrap_or_default()
}

#[tokio::test]
async fn cada_empresa_ve_solo_sus_integraciones() {
    // Seguridad: 023-R21 — RLS por empresa con FORCE.
    let Some(pool) = pool_migrado().await else { return };
    let (a, membresia_a) = empresa_con_membresia(&pool).await;
    let (b, _) = empresa_con_membresia(&pool).await;
    let id = insertar(&pool, a, a, membresia_a).await.unwrap();
    let cuantas = |empresa: EmpresaId| {
        let pool = pool.clone();
        async move {
            let mut tx = transaccion_de(&pool, empresa).await.unwrap();
            let n: i64 = sqlx::query_scalar("SELECT count(*) FROM integraciones.integraciones WHERE id = $1")
                .bind(id)
                .fetch_one(&mut *tx)
                .await
                .unwrap();
            n
        }
    };
    assert_eq!(cuantas(a).await, 1);
    assert_eq!(cuantas(b).await, 0, "la otra empresa no la ve");
    let sin_empresa: i64 = sqlx::query_scalar("SELECT count(*) FROM integraciones.integraciones")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(sin_empresa, 0, "sin empresa fijada no se ve nada");
}

#[tokio::test]
async fn no_se_escribe_en_otra_empresa_ni_con_la_membresia_de_otra() {
    // Seguridad: 023-R21 — WITH CHECK de la política y clave foránea compuesta a la membresía.
    let Some(pool) = pool_migrado().await else { return };
    let (a, membresia_a) = empresa_con_membresia(&pool).await;
    let (b, membresia_b) = empresa_con_membresia(&pool).await;
    let ajena = insertar(&pool, a, b, membresia_b).await.unwrap_err();
    assert_eq!(
        codigo(&ajena),
        "42501",
        "la política rechaza una fila de otra empresa: {ajena}"
    );
    let mezclada = insertar(&pool, a, a, membresia_b).await.unwrap_err();
    assert_eq!(
        codigo(&mezclada),
        "23503",
        "la membresía tiene que ser de la misma empresa: {mezclada}"
    );
}

#[tokio::test]
async fn crm_app_no_borra_ni_cambia_el_secreto_ni_el_proveedor() {
    // Seguridad: 023-R21 — mínimo privilegio: sin DELETE y sin UPDATE de secreto_ref.
    let Some(pool) = pool_migrado().await else { return };
    let (a, membresia) = empresa_con_membresia(&pool).await;
    let id = insertar(&pool, a, a, membresia).await.unwrap();
    for sql in [
        "DELETE FROM integraciones.integraciones WHERE id = $1",
        "UPDATE integraciones.integraciones SET secreto_ref = 'otro' WHERE id = $1",
        "UPDATE integraciones.integraciones SET proveedor = 'tiktok' WHERE id = $1",
    ] {
        let mut tx = transaccion_de(&pool, a).await.unwrap();
        let e = sqlx::query(sql).bind(id).execute(&mut *tx).await.unwrap_err();
        assert_eq!(codigo(&e), "42501", "{sql}: {e}");
    }
    let mut tx = transaccion_de(&pool, a).await.unwrap();
    let cambiadas = sqlx::query("UPDATE integraciones.integraciones SET estado = 'revocada' WHERE id = $1")
        .bind(id)
        .execute(&mut *tx)
        .await
        .unwrap()
        .rows_affected();
    assert_eq!(cambiadas, 1, "revocar sí se puede");
}

#[tokio::test]
async fn el_token_por_referencia_no_puede_quedar_vacio() {
    let Some(pool) = pool_migrado().await else { return };
    let (a, membresia) = empresa_con_membresia(&pool).await;
    let mut tx = transaccion_de(&pool, a).await.unwrap();
    let e = sqlx::query(
        "INSERT INTO integraciones.integraciones
           (empresa_id, proveedor, tipo_token, id_externo, secreto_ref, conectada_por, estado, conectada_en)
         VALUES ($1, 'meta', 'bisu', 'cartera', '  ', $2, 'activa', now())",
    )
    .bind(a.valor())
    .bind(membresia)
    .execute(&mut *tx)
    .await
    .unwrap_err();
    assert_eq!(codigo(&e), "23514", "{e}");
}
