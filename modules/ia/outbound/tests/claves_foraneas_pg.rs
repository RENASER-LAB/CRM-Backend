//! Las claves foráneas de IA a otros módulos (issue #46): cada relación del diseño cuyo destino existe rechaza un id que no
//! existe o, si la clave lleva `empresa_id`, uno de otra empresa. Todas van por SQL directo como `crm_app`: la restricción la
//! hace la base, no el código. Lo contrario también queda probado: `publicacion_id` NO es clave foránea porque la publicación
//! se crea después de encolar su trabajo (ver 0003_claves_foraneas.sql).
//!
//! Necesita `TEST_DATABASE_URL` y `TEST_DATABASE_URL_MIGRACIONES`; sin ellas se salta, salvo con `EXIGIR_BD=1`.
#![allow(clippy::unwrap_used)]

mod comun;

use comun::{
    conexion, conversacion, empresa, marca, persona, pool_migrado, publicacion_con_lamina, rompe_la_clave,
};
use kernel::EmpresaId;
use plataforma::bd::transaccion_de;
use sqlx::PgPool;
use uuid::Uuid;

/// Un `INSERT` con su `bind` ya hecho (con `$1` = empresa y lo demás lo agrega `enlazar`).
type Consulta = sqlx::query::Query<'static, sqlx::Postgres, sqlx::postgres::PgArguments>;

/// Corre `sql` en la transacción de la empresa; confirma si salió bien. Devuelve el error de la base.
async fn probar(
    pool: &PgPool,
    empresa: EmpresaId,
    sql: &'static str,
    enlazar: impl FnOnce(Consulta) -> Consulta,
) -> Result<(), sqlx::Error> {
    let mut tx = transaccion_de(pool, empresa).await.unwrap();
    let r = enlazar(sqlx::query(sql).bind(empresa.valor()))
        .execute(&mut *tx)
        .await
        .map(|_| ());
    if r.is_ok() {
        tx.commit().await.unwrap();
    }
    r
}

const TRABAJO: &str = "INSERT INTO ia.ia_trabajos (empresa_id, tarea, publicacion_id, lamina_orden, solicitado_por, clave, entrada)
    VALUES ($1, 'imagen', $2, $3, $4, $5, '{}'::jsonb)";

/// Encola un trabajo con los datos dados; `clave` siempre nueva.
async fn trabajo(
    pool: &PgPool,
    e: EmpresaId,
    publicacion: Uuid,
    lamina: Option<i16>,
    solicita: Option<Uuid>,
) -> Result<(), sqlx::Error> {
    probar(pool, e, TRABAJO, |q| {
        q.bind(publicacion)
            .bind(lamina)
            .bind(solicita)
            .bind(Uuid::new_v4().to_string())
    })
    .await
}

/// `titular_id` rechaza una persona inventada (clave `conexiones_ia_titular`) y acepta una real. Usa [`probar`] y [`persona`].
#[tokio::test]
async fn el_titular_de_una_conexion_es_una_persona_que_existe() {
    let Some(pool) = pool_migrado().await else { return };
    let e = empresa(&pool).await;
    let sql = "INSERT INTO ia.conexiones_ia (empresa_id, nombre, proveedor, metodo, titular_id)
               VALUES ($1, $2, 'openai', 'siwc', $3)";
    let malo = probar(&pool, e, sql, |q| {
        q.bind(format!("c-{}", Uuid::new_v4())).bind(Uuid::new_v4())
    })
    .await
    .unwrap_err();
    assert!(rompe_la_clave(&malo, "conexiones_ia_titular"), "{malo:?}");
    let real = persona(&pool).await;
    probar(&pool, e, sql, |q| {
        q.bind(format!("c-{}", Uuid::new_v4())).bind(real)
    })
    .await
    .unwrap();
}

/// `solicitado_por` de un trabajo rechaza una persona inventada (`ia_trabajos_solicitado_por`) y acepta una real.
#[tokio::test]
async fn quien_solicita_un_trabajo_es_una_persona_que_existe() {
    let Some(pool) = pool_migrado().await else { return };
    let e = empresa(&pool).await;
    let malo = trabajo(&pool, e, Uuid::new_v4(), None, Some(Uuid::new_v4()))
        .await
        .unwrap_err();
    assert!(rompe_la_clave(&malo, "ia_trabajos_solicitado_por"), "{malo:?}");
    let real = persona(&pool).await;
    trabajo(&pool, e, Uuid::new_v4(), None, Some(real)).await.unwrap();
}

/// La lámina de un trabajo existe y es de la misma empresa; sin lámina, la publicación puede no existir todavía (así se
/// encola un pedido: `publicaciones` crea la fila cuando el trabajador termina).
#[tokio::test]
async fn la_lamina_de_un_trabajo_existe_y_es_de_su_empresa() {
    let Some(pool) = pool_migrado().await else { return };
    let (a, b) = (empresa(&pool).await, empresa(&pool).await);
    let autor = persona(&pool).await;
    let publicacion = publicacion_con_lamina(&pool, a, marca(&pool, a).await, autor).await;

    // El flujo real: la publicación todavía no existe y el trabajo se encola igual (no hay clave a publicaciones).
    trabajo(&pool, a, Uuid::new_v4(), None, None).await.unwrap();
    // Lámina real de la misma empresa.
    trabajo(&pool, a, publicacion, Some(1), None).await.unwrap();
    // Lámina que no existe, o de una publicación que no existe.
    let sin_lamina = trabajo(&pool, a, publicacion, Some(2), None).await.unwrap_err();
    assert!(
        rompe_la_clave(&sin_lamina, "ia_trabajos_lamina"),
        "{sin_lamina:?}"
    );
    let sin_publicacion = trabajo(&pool, a, Uuid::new_v4(), Some(1), None)
        .await
        .unwrap_err();
    assert!(
        rompe_la_clave(&sin_publicacion, "ia_trabajos_lamina"),
        "{sin_publicacion:?}"
    );
    // La lámina de la empresa A pedida desde la empresa B.
    let ajena = trabajo(&pool, b, publicacion, Some(1), None).await.unwrap_err();
    assert!(rompe_la_clave(&ajena, "ia_trabajos_lamina"), "{ajena:?}");
}

const EJECUCION: &str = "INSERT INTO ia.ia_ejecuciones (empresa_id, conexion_id, solicitado_por, conversacion_id, agente, modelo, estado, iniciada_en)
    VALUES ($1, $2, $3, $4, 'agente', 'modelo', 'en_curso', now())";

/// En una ejecución, `solicitado_por` y `conversacion_id` deben existir, y la conversación debe ser de la misma empresa.
#[tokio::test]
async fn una_ejecucion_tiene_solicitante_y_conversacion_reales_y_de_su_empresa() {
    let Some(pool) = pool_migrado().await else { return };
    let (a, b) = (empresa(&pool).await, empresa(&pool).await);
    let con_a = conexion(&pool, a, "clave_api", "por_vincular", None).await;
    let real = persona(&pool).await;
    let chat_de_a = conversacion(&pool, a).await;

    let sin_persona = probar(&pool, a, EJECUCION, |q| {
        q.bind(con_a).bind(Uuid::new_v4()).bind(None::<Uuid>)
    })
    .await
    .unwrap_err();
    assert!(
        rompe_la_clave(&sin_persona, "ia_ejecuciones_solicitado_por"),
        "{sin_persona:?}"
    );
    let sin_chat = probar(&pool, a, EJECUCION, |q| {
        q.bind(con_a).bind(None::<Uuid>).bind(Uuid::new_v4())
    })
    .await
    .unwrap_err();
    assert!(
        rompe_la_clave(&sin_chat, "ia_ejecuciones_conversacion"),
        "{sin_chat:?}"
    );
    // La conversación de A, pedida por una ejecución de B (con una conexión de B).
    let con_b = conexion(&pool, b, "clave_api", "por_vincular", None).await;
    let ajena = probar(&pool, b, EJECUCION, |q| {
        q.bind(con_b).bind(None::<Uuid>).bind(chat_de_a)
    })
    .await
    .unwrap_err();
    assert!(rompe_la_clave(&ajena, "ia_ejecuciones_conversacion"), "{ajena:?}");
    // Todo real: pasa. Y sin solicitante ni conversación (la IA a solas) también.
    probar(&pool, a, EJECUCION, |q| q.bind(con_a).bind(real).bind(chat_de_a))
        .await
        .unwrap();
    probar(&pool, a, EJECUCION, |q| {
        q.bind(con_a).bind(None::<Uuid>).bind(None::<Uuid>)
    })
    .await
    .unwrap();
}

/// `aprobada_por` de una llamada rechaza una persona inventada (`ia_llamadas_aprobada_por`) y acepta una real.
#[tokio::test]
async fn quien_aprueba_una_llamada_es_una_persona_que_existe() {
    let Some(pool) = pool_migrado().await else { return };
    let e = empresa(&pool).await;
    let con = conexion(&pool, e, "clave_api", "por_vincular", None).await;
    let mut tx = transaccion_de(&pool, e).await.unwrap();
    let ejecucion: Uuid = sqlx::query_scalar(
        "INSERT INTO ia.ia_ejecuciones (empresa_id, conexion_id, agente, modelo, estado, iniciada_en)
         VALUES ($1, $2, 'agente', 'modelo', 'en_curso', now()) RETURNING id",
    )
    .bind(e.valor())
    .bind(con)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();

    let sql = "INSERT INTO ia.ia_llamadas (empresa_id, ejecucion_id, orden, herramienta, autorizada, aprobada_por, resultado)
               VALUES ($1, $2, $3, 'h', true, $4, 'ok')";
    let malo = probar(&pool, e, sql, |q| {
        q.bind(ejecucion).bind(1_i32).bind(Uuid::new_v4())
    })
    .await
    .unwrap_err();
    assert!(rompe_la_clave(&malo, "ia_llamadas_aprobada_por"), "{malo:?}");
    let real = persona(&pool).await;
    probar(&pool, e, sql, |q| q.bind(ejecucion).bind(2_i32).bind(real))
        .await
        .unwrap();
}
