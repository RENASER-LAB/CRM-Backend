//! Escribir producciones en PostgreSQL: idempotencia por clave, cambio con versión, aislamiento por empresa y mínimo privilegio.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod comun_pg;

use comun_pg::{auditoria, empresa, marca, material, pool_migrado, produccion};
use kernel::EmpresaId;
use plataforma::bd::transaccion_de;
use studios_application::ports::outbound::{BuscarProduccion, Cambio, EscribirProducciones};
use studios_outbound::EscrituraProduccionesPg;

#[tokio::test]
async fn repetir_la_clave_devuelve_la_misma_produccion_y_no_crea_otra() {
    // Aceptación: 041-R1
    let Some(pool) = pool_migrado().await else { return };
    let (e, m) = empresa(&pool).await.pipe_marca(&pool).await;
    let mat = material(&pool, e, m).await;
    let repo = EscrituraProduccionesPg::nuevo(pool.clone());
    let primera = repo.crear(&produccion(e, m, "clave-1", vec![mat]), &auditoria()).await.unwrap();
    let segunda = repo.crear(&produccion(e, m, "clave-1", vec![mat]), &auditoria()).await.unwrap();
    assert!(primera.nueva && !segunda.nueva);
    assert_eq!(primera.id, segunda.id);
    let filas: i64 = sqlx::query_scalar("SELECT count(*) FROM studios.producciones WHERE empresa_id = $1")
        .bind(e.valor())
        .fetch_one(&mut *transaccion_de(&pool, e).await.unwrap())
        .await
        .unwrap();
    assert_eq!(filas, 1);
}

/// Atajo para crear una marca justo después de la empresa.
trait ConMarca {
    async fn pipe_marca(self, pool: &sqlx::PgPool) -> (EmpresaId, kernel::MarcaId);
}
impl ConMarca for EmpresaId {
    async fn pipe_marca(self, pool: &sqlx::PgPool) -> (EmpresaId, kernel::MarcaId) {
        (self, marca(pool, self).await)
    }
}

#[tokio::test]
async fn cambiar_con_una_version_vieja_es_conflicto_y_no_escribe() {
    // Aceptación: 041-R10
    let Some(pool) = pool_migrado().await else { return };
    let (e, m) = empresa(&pool).await.pipe_marca(&pool).await;
    let mat = material(&pool, e, m).await;
    let repo = EscrituraProduccionesPg::nuevo(pool.clone());
    let id = repo.crear(&produccion(e, m, "c", vec![mat]), &auditoria()).await.unwrap().id;
    let mut p = repo.buscar(e, id).await.unwrap().unwrap();
    p.cancelar().unwrap();
    assert_eq!(repo.cambiar(&p, p.version(), None, &auditoria()).await.unwrap(), Cambio::Hecho);
    // La versión leída ya no es la guardada.
    assert_eq!(repo.cambiar(&p, p.version(), None, &auditoria()).await.unwrap(), Cambio::Conflicto);
    let guardada = repo.buscar(e, id).await.unwrap().unwrap();
    assert_eq!(guardada.estado().como_texto(), "cancelada");
    assert_eq!(guardada.version(), 2);
    let auditorias: i64 = sqlx::query_scalar("SELECT count(*) FROM studios.auditoria WHERE empresa_id = $1 AND entidad_id = $2")
        .bind(e.valor())
        .bind(id)
        .fetch_one(&mut *transaccion_de(&pool, e).await.unwrap())
        .await
        .unwrap();
    assert_eq!(auditorias, 2, "pedir y cancelar dejan auditoría; el conflicto no");
}

#[tokio::test]
async fn otra_empresa_no_ve_ni_escribe_y_sin_empresa_fijada_no_hay_nada() {
    // Aceptación: 041-R14
    // Seguridad: aislamiento por empresa en la base
    let Some(pool) = pool_migrado().await else { return };
    let (a, ma) = empresa(&pool).await.pipe_marca(&pool).await;
    let b = empresa(&pool).await;
    let mat = material(&pool, a, ma).await;
    let repo = EscrituraProduccionesPg::nuevo(pool.clone());
    let id = repo.crear(&produccion(a, ma, "c", vec![mat]), &auditoria()).await.unwrap().id;
    assert!(repo.buscar(b, id).await.unwrap().is_none(), "otra empresa no la ve");
    // Con la empresa B fijada, ni leer ni cambiar filas de A.
    let mut tx = transaccion_de(&pool, b).await.unwrap();
    let vistas: i64 = sqlx::query_scalar("SELECT count(*) FROM studios.producciones").fetch_one(&mut *tx).await.unwrap();
    assert_eq!(vistas, 0);
    let tocadas = sqlx::query("UPDATE studios.producciones SET estado = 'cancelada' WHERE id = $1")
        .bind(id)
        .execute(&mut *tx)
        .await
        .unwrap()
        .rows_affected();
    assert_eq!(tocadas, 0);
    let insertar = sqlx::query(
        "INSERT INTO studios.producciones (empresa_id, marca_id, solicitante_id, modo, formato, orden, duracion_ms, clave)
         VALUES ($1, $2, $3, 'reels', 'vertical', 'x', 30000, 'k')",
    )
    .bind(a.valor())
    .bind(ma.valor())
    .bind(comun_pg::PERSONA)
    .execute(&mut *tx)
    .await;
    assert!(insertar.is_err(), "no puede escribir filas de otra empresa");
    drop(tx);
    // Sin empresa fijada no se ve nada.
    let sin_fijar: i64 = sqlx::query_scalar("SELECT count(*) FROM studios.producciones").fetch_one(&pool).await.unwrap();
    assert_eq!(sin_fijar, 0);
}

#[tokio::test]
async fn crm_app_no_puede_borrar_ni_cambiar_columnas_que_no_le_tocan() {
    // Seguridad: mínimo privilegio sobre studios.producciones
    let Some(pool) = pool_migrado().await else { return };
    let (e, m) = empresa(&pool).await.pipe_marca(&pool).await;
    let mat = material(&pool, e, m).await;
    let id = EscrituraProduccionesPg::nuevo(pool.clone())
        .crear(&produccion(e, m, "c", vec![mat]), &auditoria())
        .await
        .unwrap()
        .id;
    let mut tx = transaccion_de(&pool, e).await.unwrap();
    let borrar = sqlx::query("DELETE FROM studios.producciones WHERE id = $1").bind(id).execute(&mut *tx).await;
    assert!(borrar.is_err(), "crm_app no tiene DELETE");
    drop(tx);
    let mut tx = transaccion_de(&pool, e).await.unwrap();
    let orden = sqlx::query("UPDATE studios.producciones SET orden = 'otra' WHERE id = $1").bind(id).execute(&mut *tx).await;
    assert!(orden.is_err(), "la orden no se cambia después de pedirla");
    drop(tx);
    let mut tx = transaccion_de(&pool, e).await.unwrap();
    let audit = sqlx::query("UPDATE studios.auditoria SET accion = 'x' WHERE entidad_id = $1").bind(id).execute(&mut *tx).await;
    assert!(audit.is_err(), "la auditoría no se edita");
}
