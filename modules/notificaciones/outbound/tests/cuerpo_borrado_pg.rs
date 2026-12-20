//! Un correo ya enviado no guarda su texto, que puede traer un enlace con su token (issue #58). Cubre los enviados de antes de
//! la migración 0002 y los de ahora, en una base aparte para poder migrar por partes.
#![allow(clippy::unwrap_used)]

#[path = "../../../../platform/tests/apoyo/base_aparte.rs"]
mod base_aparte;

use base_aparte::{en_base_aparte, migrar_hasta, todas_forzadas};
use notificaciones_outbound::{ESQUEMA, migraciones};
use plataforma::bd;
use sqlx::PgPool;
use uuid::Uuid;

const TEXTO: &str = "Entra aquí: https://crm.example.test/aceptar-invitacion#token=secreto";
const BORRADO: &str = "(cuerpo borrado tras el envío)";

/// Encola un correo de `empresa` en el estado dado, con el enlace en el texto.
async fn envio(pool: &PgPool, empresa: Uuid, estado: &str) {
    let mut tx = bd::transaccion_de(pool, kernel::EmpresaId::desde(empresa))
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO notificaciones.envios
             (empresa_id, clave, destinatario_correo, destinatario_nombre, asunto, cuerpo, estado, enviado_en)
         VALUES ($1, $2, 'ana@example.test', 'Ana', 'Invitación', $3, $2, CASE WHEN $2 = 'enviado' THEN now() END)",
    )
    .bind(empresa)
    .bind(estado)
    .bind(TEXTO)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
}

/// El texto guardado del envío con esa clave.
async fn cuerpo(pool: &PgPool, empresa: Uuid, clave: &str) -> String {
    let mut tx = bd::transaccion_de(pool, kernel::EmpresaId::desde(empresa))
        .await
        .unwrap();
    sqlx::query_scalar("SELECT cuerpo FROM notificaciones.envios WHERE clave = $1")
        .bind(clave)
        .fetch_one(&mut *tx)
        .await
        .unwrap()
}

#[tokio::test]
async fn un_envio_ya_enviado_pierde_su_texto_y_los_demas_lo_conservan() {
    // Seguridad: ni la cola ni un respaldo guardan el enlace de una invitación que ya salió.
    en_base_aparte("envios", |pool| async move {
        bd::migrar(&pool, empresas_outbound::migraciones(), empresas_outbound::ESQUEMA)
            .await
            .unwrap();
        migrar_hasta(&pool, migraciones(), ESQUEMA, 1).await;
        let empresa: Uuid = sqlx::query_scalar(
            "INSERT INTO empresas.empresas (nombre, slug) VALUES ('Ensayo', 'ensayo') RETURNING id",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        for estado in ["enviado", "pendiente", "fallido"] {
            envio(&pool, empresa, estado).await;
        }

        bd::migrar(&pool, migraciones(), ESQUEMA).await.unwrap();
        assert_eq!(cuerpo(&pool, empresa, "enviado").await, BORRADO, "el de antes");
        assert_eq!(cuerpo(&pool, empresa, "pendiente").await, TEXTO, "falta mandarlo");
        assert_eq!(cuerpo(&pool, empresa, "fallido").await, TEXTO, "se puede reintentar");
        assert!(todas_forzadas(&pool, &["notificaciones.envios"]).await);

        // Solo cambia el estado, como lo hace el trabajador: el texto lo borra la base.
        let mut tx = bd::transaccion_de(&pool, kernel::EmpresaId::desde(empresa))
            .await
            .unwrap();
        sqlx::query(
            "UPDATE notificaciones.envios SET estado = 'enviado', enviado_en = now() WHERE clave = 'pendiente'",
        )
        .execute(&mut *tx)
        .await
        .unwrap();
        tx.commit().await.unwrap();
        assert_eq!(cuerpo(&pool, empresa, "pendiente").await, BORRADO, "el recién enviado");
    })
    .await;
}
