//! Las claves foráneas de IA a otros módulos (issue #46): cada relación del diseño cuyo destino existe rechaza un id que no
//! existe o, si la clave lleva `empresa_id`, uno de otra empresa. Todas van por SQL directo como `crm_app`: la restricción la
//! hace la base, no el código. Desde la ia 0009 (issue #54) también `publicacion_id`: el trabajo nace sin publicación (la columna es
//! opcional) y, cuando se llena, la publicación existe y es de la misma empresa.
//!
//! Necesita `TEST_DATABASE_URL` y `TEST_DATABASE_URL_MIGRACIONES`; sin ellas se salta, salvo con `EXIGIR_BD=1`.
#![allow(clippy::unwrap_used)]

mod comun;

use comun::{conexion, empresa, marca, persona, pool_migrado, publicacion_con_lamina, rompe_la_clave};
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

const TRABAJO: &str = "INSERT INTO ia.ia_trabajos (empresa_id, tarea, para, publicacion_id, lamina_orden, solicitado_por, clave, entrada)
    VALUES ($1, 'imagen', 'publicacion', $2, $3, $4, $5, '{}'::jsonb)";

/// Encola un trabajo con los datos dados; `clave` siempre nueva.
async fn trabajo(
    pool: &PgPool,
    e: EmpresaId,
    publicacion: Option<Uuid>,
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
    let malo = trabajo(&pool, e, None, None, Some(Uuid::new_v4()))
        .await
        .unwrap_err();
    assert!(rompe_la_clave(&malo, "ia_trabajos_solicitado_por"), "{malo:?}");
    let real = persona(&pool).await;
    trabajo(&pool, e, None, None, Some(real)).await.unwrap();
}

/// La publicación de un trabajo (issue #54) puede estar vacía (así nace), pero si se llena existe y es de la misma empresa
/// (`ia_trabajos_publicacion`); la lámina, además, existe en esa publicación (`ia_trabajos_lamina`) y exige la publicación.
#[tokio::test]
async fn la_publicacion_y_la_lamina_de_un_trabajo_existen_y_son_de_su_empresa() {
    let Some(pool) = pool_migrado().await else { return };
    let (a, b) = (empresa(&pool).await, empresa(&pool).await);
    let autor = persona(&pool).await;
    let publicacion = publicacion_con_lamina(&pool, a, marca(&pool, a).await, autor).await;

    // El flujo real: el trabajo nace sin publicación (54-A1).
    trabajo(&pool, a, None, None, None).await.unwrap();
    // Con la publicación real de la misma empresa.
    trabajo(&pool, a, Some(publicacion), None, None).await.unwrap();
    // Una publicación que no existe, o la de otra empresa, la rechaza la clave.
    let inventada = trabajo(&pool, a, Some(Uuid::new_v4()), None, None)
        .await
        .unwrap_err();
    assert!(
        rompe_la_clave(&inventada, "ia_trabajos_publicacion"),
        "{inventada:?}"
    );
    let ajena = trabajo(&pool, b, Some(publicacion), None, None)
        .await
        .unwrap_err();
    assert!(rompe_la_clave(&ajena, "ia_trabajos_publicacion"), "{ajena:?}");
    // Lámina real de la misma empresa.
    trabajo(&pool, a, Some(publicacion), Some(1), None).await.unwrap();
    // Lámina que no existe en esa publicación.
    let sin_lamina = trabajo(&pool, a, Some(publicacion), Some(2), None)
        .await
        .unwrap_err();
    assert!(
        rompe_la_clave(&sin_lamina, "ia_trabajos_lamina"),
        "{sin_lamina:?}"
    );
    // Una lámina sin publicación no se comprueba (MATCH SIMPLE): la rechaza el CHECK del destino.
    let sin_publicacion = trabajo(&pool, a, None, Some(1), None).await.unwrap_err();
    assert!(
        matches!(&sin_publicacion, sqlx::Error::Database(d) if d.constraint() == Some("ia_trabajos_destino")),
        "{sin_publicacion:?}"
    );
    // La lámina de la empresa A pedida desde la empresa B: la rechaza alguna de las dos claves.
    let ajena = trabajo(&pool, b, Some(publicacion), Some(1), None)
        .await
        .unwrap_err();
    assert!(
        rompe_la_clave(&ajena, "ia_trabajos_lamina") || rompe_la_clave(&ajena, "ia_trabajos_publicacion"),
        "{ajena:?}"
    );
}

const EJECUCION: &str = "INSERT INTO ia.ia_ejecuciones (empresa_id, conexion_id, solicitado_por, agente, modelo, estado, iniciada_en)
    VALUES ($1, $2, $3, 'agente', 'modelo', 'en_curso', now())";

/// En una ejecución, `solicitado_por` debe existir (`ia_ejecuciones_solicitado_por`); sin solicitante (la IA a solas) también
/// pasa. `conversacion_id` ya no existe: era del chatbot y salió con la ia 0005.
#[tokio::test]
async fn una_ejecucion_tiene_un_solicitante_real() {
    let Some(pool) = pool_migrado().await else { return };
    let a = empresa(&pool).await;
    let con_a = conexion(&pool, a, "clave_api", "por_vincular", None).await;
    let real = persona(&pool).await;

    let sin_persona = probar(&pool, a, EJECUCION, |q| q.bind(con_a).bind(Uuid::new_v4()))
        .await
        .unwrap_err();
    assert!(
        rompe_la_clave(&sin_persona, "ia_ejecuciones_solicitado_por"),
        "{sin_persona:?}"
    );
    probar(&pool, a, EJECUCION, |q| q.bind(con_a).bind(real))
        .await
        .unwrap();
    probar(&pool, a, EJECUCION, |q| q.bind(con_a).bind(None::<Uuid>))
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
