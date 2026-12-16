//! La auditoría del pedido en la base: queda con actor «equipo», la persona, la acción y el id del pedido, y la empresa
//! solo ve la suya. Necesita la base de prueba (ver `tests/comun`); sin ella se salta, salvo con `EXIGIR_BD=1`.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod comun;

use plataforma::bd::transaccion_de;
use publicaciones_application::ports::outbound::{ActorAuditoria, AuditarPedido, DatosAuditoria};
use publicaciones_outbound::AuditoriaPedidoPg;
use uuid::Uuid;

fn datos(usuario: Uuid) -> DatosAuditoria {
    DatosAuditoria {
        actor: ActorAuditoria::Equipo,
        usuario: Some(usuario),
        accion: "pedir_publicacion".into(),
        herramienta: None,
        id_pedido: Some("pedido-1".into()),
    }
}

#[tokio::test]
async fn el_pedido_deja_su_fila_de_equipo_y_otra_empresa_no_la_ve() {
    let Some(pool) = comun::pool_migrado().await else {
        return;
    };
    let (a, b) = (comun::empresa(&pool).await, comun::empresa(&pool).await);
    let (usuario, trabajo) = (Uuid::new_v4(), Uuid::new_v4());
    AuditoriaPedidoPg::nuevo(pool.clone())
        .pedido_registrado(a, trabajo, &datos(usuario))
        .await
        .unwrap();
    let mut tx = transaccion_de(&pool, a).await.unwrap();
    let fila: (String, Option<Uuid>, String, Option<String>, Option<String>) = sqlx::query_as(
        "SELECT actor_tipo, usuario_id, accion, herramienta, id_pedido FROM publicaciones.auditoria WHERE entidad_id = $1",
    )
    .bind(trabajo)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    assert_eq!(
        fila,
        (
            "equipo".into(),
            Some(usuario),
            "pedir_publicacion".into(),
            None,
            Some("pedido-1".into())
        )
    );
    tx.rollback().await.unwrap();
    let mut tx = transaccion_de(&pool, b).await.unwrap();
    let n: i64 = sqlx::query_scalar("SELECT count(*) FROM publicaciones.auditoria WHERE entidad_id = $1")
        .bind(trabajo)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    assert_eq!(n, 0);
}

#[tokio::test]
async fn un_actor_ia_sin_herramienta_lo_rechaza_la_base() {
    let Some(pool) = comun::pool_migrado().await else {
        return;
    };
    let a = comun::empresa(&pool).await;
    let mut d = datos(Uuid::new_v4());
    d.actor = ActorAuditoria::Ia;
    let r = AuditoriaPedidoPg::nuevo(pool)
        .pedido_registrado(a, Uuid::new_v4(), &d)
        .await;
    assert!(r.is_err());
}
