//! Las restricciones de la migración de IA, la máquina de estados del trabajo, los privilegios mínimos de `crm_app` y la
//! seguridad por fila activa y forzada en todas las tablas, contra PostgreSQL 18 de prueba (spec 012, T4).
//!
//! Necesita `TEST_DATABASE_URL` y `TEST_DATABASE_URL_MIGRACIONES`; sin ellas se salta, salvo con `EXIGIR_BD=1`.
#![allow(clippy::unwrap_used)]

mod comun;

use comun::{conexion, empresa, es_codigo, filas_vistas_por, marca, pool_migrado, ruta};
use kernel::EmpresaId;
use plataforma::bd::transaccion_de;
use sqlx::PgPool;
use uuid::Uuid;

/// Intenta una sentencia en la transacción de la empresa y devuelve su error.
async fn falla(pool: &PgPool, empresa: EmpresaId, sql: &str) -> sqlx::Error {
    let mut tx = transaccion_de(pool, empresa).await.unwrap();
    sqlx::query(sqlx::AssertSqlSafe(sql.to_owned()))
        .execute(&mut *tx)
        .await
        .unwrap_err()
}

#[tokio::test]
async fn la_base_rechaza_lo_que_el_diseno_prohibe() {
    let Some(pool) = pool_migrado().await else { return };
    let (a, b) = (empresa(&pool).await, empresa(&pool).await);
    let m_de_b = marca(&pool, b).await;
    let siwc = conexion(&pool, a, "siwc", "activa", None).await;
    ruta(&pool, a, "texto", None, 1, siwc, "m").await;
    let ea = a.valor();

    // El chatbot ya no es una tarea (el dueño lo lleva aparte), ni siquiera con DeepSeek y clave, que era lo único que la regla
    // vieja aceptaba: lo rechaza el CHECK de `tarea` (ia_rutas_tarea_valida). Los embeddings, solo con clave.
    let mut tx = transaccion_de(&pool, a).await.unwrap();
    let deepseek: Uuid = sqlx::query_scalar(
        "INSERT INTO ia.conexiones_ia (empresa_id, nombre, proveedor, metodo, estado, secreto_ref)
         VALUES ($1, 'ds-clave', 'deepseek', 'clave_api', 'activa', 'x') RETURNING id",
    )
    .bind(ea)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let e = falla(
        &pool,
        a,
        &format!(
            "INSERT INTO ia.ia_rutas (empresa_id, tarea, orden, conexion_id, proveedor, metodo, modelo)
             VALUES ('{ea}', 'chatbot', 1, '{deepseek}', 'deepseek', 'clave_api', 'm')"
        ),
    )
    .await;
    assert!(es_restriccion(&e, "ia_rutas_tarea_valida"), "chatbot: {e}");
    let e = falla(
        &pool,
        a,
        &format!(
            "INSERT INTO ia.ia_rutas (empresa_id, tarea, orden, conexion_id, proveedor, metodo, modelo)
             VALUES ('{ea}', 'embeddings', 1, '{siwc}', 'openai', 'siwc', 'm')"
        ),
    )
    .await;
    assert!(es_codigo(&e, "23514"), "embeddings con suscripción: {e}");
    // DeepSeek con suscripción; activa sin secreto.
    let e = falla(
        &pool,
        a,
        &format!(
            "INSERT INTO ia.conexiones_ia (empresa_id, nombre, proveedor, metodo, estado, secreto_ref)
             VALUES ('{ea}', 'ds', 'deepseek', 'siwc', 'activa', 'x')"
        ),
    )
    .await;
    assert!(es_codigo(&e, "23514"), "deepseek con suscripción: {e}");
    let e = falla(
        &pool,
        a,
        &format!(
            "INSERT INTO ia.conexiones_ia (empresa_id, nombre, proveedor, metodo, estado)
             VALUES ('{ea}', 'sin-secreto', 'openai', 'siwc', 'activa')"
        ),
    )
    .await;
    assert!(es_codigo(&e, "23514"), "activa sin secreto: {e}");
    // Una ruta repetida (la marca vacía cuenta como valor), un orden fuera de 1 y 2, y una marca de otra empresa.
    let e = falla(
        &pool,
        a,
        &format!(
            "INSERT INTO ia.ia_rutas (empresa_id, tarea, orden, conexion_id, proveedor, metodo, modelo)
             VALUES ('{ea}', 'texto', 1, '{siwc}', 'openai', 'siwc', 'otra')"
        ),
    )
    .await;
    assert!(es_codigo(&e, "23505"), "ruta repetida: {e}");
    let e = falla(
        &pool,
        a,
        &format!(
            "INSERT INTO ia.ia_rutas (empresa_id, tarea, orden, conexion_id, proveedor, metodo, modelo)
             VALUES ('{ea}', 'texto', 3, '{siwc}', 'openai', 'siwc', 'm')"
        ),
    )
    .await;
    assert!(es_codigo(&e, "23514"), "orden 3: {e}");
    let e = falla(
        &pool,
        a,
        &format!(
            "INSERT INTO ia.ia_rutas (empresa_id, tarea, marca_id, orden, conexion_id, proveedor, metodo, modelo)
             VALUES ('{ea}', 'analisis', '{}', 1, '{siwc}', 'openai', 'siwc', 'm')",
            m_de_b.valor()
        ),
    )
    .await;
    assert!(es_codigo(&e, "23503"), "marca de otra empresa: {e}");
    // Una ruta cuya proveedor/método no coinciden con su conexión.
    let e = falla(
        &pool,
        a,
        &format!(
            "INSERT INTO ia.ia_rutas (empresa_id, tarea, orden, conexion_id, proveedor, metodo, modelo)
             VALUES ('{ea}', 'imagen', 1, '{siwc}', 'openai', 'clave_api', 'm')"
        ),
    )
    .await;
    assert!(es_codigo(&e, "23503"), "método distinto al de la conexión: {e}");
}

#[tokio::test]
async fn la_base_cuida_la_maquina_de_estados_del_trabajo() {
    let Some(pool) = pool_migrado().await else { return };
    let e = empresa(&pool).await;
    let c = conexion(&pool, e, "siwc", "activa", None).await;
    let ee = e.valor();
    let trabajo = |clave: &str| {
        format!(
            "INSERT INTO ia.ia_trabajos (empresa_id, tarea, publicacion_id, clave, entrada)
             VALUES ('{ee}', 'texto', '{}', '{clave}', '{{}}'::jsonb) RETURNING id",
            Uuid::new_v4()
        )
    };
    let mut ids = Vec::new();
    for clave in ["t1", "t2"] {
        let mut tx = transaccion_de(&pool, e).await.unwrap();
        let id: Uuid = sqlx::query_scalar(sqlx::AssertSqlSafe(trabajo(clave)))
            .fetch_one(&mut *tx)
            .await
            .unwrap();
        tx.commit().await.unwrap();
        ids.push(id);
    }
    // En curso sin arriendo, y esperando cupo sin hora: incoherentes.
    let e1 = falla(
        &pool,
        e,
        &format!(
            "UPDATE ia.ia_trabajos SET estado = 'en_curso' WHERE id = '{}'",
            ids[0]
        ),
    )
    .await;
    assert!(es_codigo(&e1, "23514"), "en curso sin arriendo: {e1}");
    let e2 = falla(
        &pool,
        e,
        &format!(
            "UPDATE ia.ia_trabajos SET estado = 'espera_cupo' WHERE id = '{}'",
            ids[0]
        ),
    )
    .await;
    assert!(es_codigo(&e2, "23514"), "espera sin hora: {e2}");
    let e3 = falla(
        &pool,
        e,
        &format!(
            "UPDATE ia.ia_trabajos SET estado = 'terminado' WHERE id = '{}'",
            ids[0]
        ),
    )
    .await;
    assert!(es_codigo(&e3, "23514"), "final sin hora de término: {e3}");
    // Dos trabajos en curso en la misma conexión: solo uno a la vez.
    let en_curso = |id: Uuid| {
        format!(
            "UPDATE ia.ia_trabajos SET estado = 'en_curso', conexion_id = '{c}', arrendado_hasta = now() + interval '1 min'
             WHERE id = '{id}'"
        )
    };
    let mut tx = transaccion_de(&pool, e).await.unwrap();
    sqlx::query(sqlx::AssertSqlSafe(en_curso(ids[0])))
        .execute(&mut *tx)
        .await
        .unwrap();
    let segundo = sqlx::query(sqlx::AssertSqlSafe(en_curso(ids[1])))
        .execute(&mut *tx)
        .await;
    assert!(
        es_codigo(&segundo.unwrap_err(), "23505"),
        "un solo trabajo en curso por conexión"
    );
}

#[tokio::test]
async fn crm_app_solo_lee_y_agrega_la_auditoria_y_no_borra_nada_del_esquema() {
    let Some(pool) = pool_migrado().await else { return };
    let e = empresa(&pool).await;
    let c = conexion(&pool, e, "siwc", "activa", None).await;
    let ee = e.valor();
    let insertar = format!(
        "INSERT INTO ia.auditoria (empresa_id, actor_tipo, accion, entidad, resultado)
         VALUES ('{ee}', 'sistema', 'prueba', 'conexion_ia', 'hecho')"
    );
    // Leer e insertar, sí.
    let mut tx = transaccion_de(&pool, e).await.unwrap();
    sqlx::query(sqlx::AssertSqlSafe(insertar))
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(filas_vistas_por(&pool, e, "auditoria").await, 1);

    // Editar y borrar una fila de auditoría: sin permiso, ni siquiera la propia.
    let e1 = falla(&pool, e, "UPDATE ia.auditoria SET accion = 'otra'").await;
    assert!(es_codigo(&e1, "42501"), "UPDATE de auditoría: {e1}");
    let e2 = falla(&pool, e, "DELETE FROM ia.auditoria").await;
    assert!(es_codigo(&e2, "42501"), "DELETE de auditoría: {e2}");
    // Ni borrar en las demás tablas ni cambiar columnas que no cambian (la empresa, el proveedor de una conexión).
    for tabla in [
        "conexiones_ia",
        "ia_rutas",
        "ia_trabajos",
        "ia_ejecuciones",
        "ia_llamadas",
    ] {
        let err = falla(&pool, e, &format!("DELETE FROM ia.{tabla}")).await;
        assert!(es_codigo(&err, "42501"), "DELETE de {tabla}: {err}");
    }
    let err = falla(
        &pool,
        e,
        &format!("UPDATE ia.conexiones_ia SET proveedor = 'deepseek' WHERE id = '{c}'"),
    )
    .await;
    assert!(es_codigo(&err, "42501"), "UPDATE del proveedor: {err}");
    let err = falla(
        &pool,
        e,
        "UPDATE ia.conexiones_ia SET empresa_id = gen_random_uuid()",
    )
    .await;
    assert!(es_codigo(&err, "42501"), "UPDATE de la empresa: {err}");
}

/// ¿El error es la violación de la restricción CHECK `nombre`? Más fino que el código: dice cuál regla saltó.
fn es_restriccion(e: &sqlx::Error, nombre: &str) -> bool {
    matches!(e, sqlx::Error::Database(d) if d.constraint() == Some(nombre))
}

/// Intenta insertar en `ia.auditoria` con los valores dados (`NULL` o literal SQL) y devuelve el error, si lo hay.
async fn auditar(
    pool: &PgPool,
    empresa: EmpresaId,
    (actor, herramienta, usuario, resultado, cambios, pedido): (&str, &str, &str, &str, &str, &str),
) -> Result<(), sqlx::Error> {
    let sql = format!(
        "INSERT INTO ia.auditoria (empresa_id, actor_tipo, herramienta, usuario_id, accion, entidad, resultado, cambios, id_pedido)
         VALUES ('{}', {actor}, {herramienta}, {usuario}, 'x', 'y', {resultado}, {cambios}, {pedido})",
        empresa.valor()
    );
    let mut tx = transaccion_de(pool, empresa).await.unwrap();
    sqlx::query(sqlx::AssertSqlSafe(sql)).execute(&mut *tx).await?;
    tx.commit().await
}

#[tokio::test]
async fn la_auditoria_cumple_la_forma_comun_a_todos_los_modulos() {
    let Some(pool) = pool_migrado().await else { return };
    let e = empresa(&pool).await;
    let persona = format!("'{}'", Uuid::new_v4());
    let nulo = "NULL";
    let json = "'{\"antes\": 1, \"despues\": 2}'::jsonb";
    // Los casos buenos de cada actor.
    auditar(&pool, e, ("'sistema'", nulo, nulo, "'hecho'", json, nulo))
        .await
        .unwrap();
    auditar(
        &pool,
        e,
        ("'equipo'", nulo, &persona, "'hecho'", nulo, "'pedido-1'"),
    )
    .await
    .unwrap();
    auditar(
        &pool,
        e,
        ("'ia'", "'generar_imagen'", &persona, "'negado'", nulo, nulo),
    )
    .await
    .unwrap();
    assert_eq!(filas_vistas_por(&pool, e, "auditoria").await, 3);

    // Cada regla, con su caso que falla (por el nombre de la restricción, no solo por el código).
    let caso = |actor, herramienta, usuario, resultado, cambios, pedido| {
        (actor, herramienta, usuario, resultado, cambios, pedido)
    };
    let largo_80 = format!("'{}'", "h".repeat(81));
    let largo_100 = format!("'{}'", "p".repeat(101));
    let fallos = [
        // actor y resultado: valores cerrados.
        (
            "auditoria_actor_tipo_check",
            caso("'robot'", nulo, nulo, "'hecho'", nulo, nulo),
        ),
        (
            "auditoria_resultado_check",
            caso("'equipo'", nulo, nulo, "'quizas'", nulo, nulo),
        ),
        // (1) la herramienta solo con actor «ia», y entonces es obligatoria.
        (
            "auditoria_herramienta_solo_ia",
            caso("'sistema'", "'generar_imagen'", nulo, "'hecho'", nulo, nulo),
        ),
        (
            "auditoria_herramienta_solo_ia",
            caso("'ia'", nulo, &persona, "'hecho'", nulo, nulo),
        ),
        // (2) con actor «ia», la persona que lo pidió es obligatoria.
        (
            "auditoria_ia_con_usuario",
            caso("'ia'", "'generar_imagen'", nulo, "'hecho'", nulo, nulo),
        ),
        // (3) los cambios solo si se hizo.
        (
            "auditoria_cambios_solo_si_hecho",
            caso("'sistema'", nulo, nulo, "'negado'", json, nulo),
        ),
        // (4) id_pedido de hasta 100 caracteres. (5) herramienta de 1 a 80.
        (
            "auditoria_id_pedido_largo",
            caso("'sistema'", nulo, nulo, "'hecho'", nulo, &largo_100),
        ),
        (
            "auditoria_herramienta_largo",
            caso("'ia'", &largo_80, &persona, "'hecho'", nulo, nulo),
        ),
        (
            "auditoria_herramienta_largo",
            caso("'ia'", "''", &persona, "'hecho'", nulo, nulo),
        ),
    ];
    for (restriccion, valores) in fallos {
        let error = auditar(&pool, e, valores).await.unwrap_err();
        assert!(
            es_restriccion(&error, restriccion),
            "debía saltar {restriccion}: {error}"
        );
    }
    // Los límites exactos sí pasan: 100 caracteres de pedido y 80 de herramienta.
    let (p100, h80) = (format!("'{}'", "p".repeat(100)), format!("'{}'", "h".repeat(80)));
    auditar(&pool, e, ("'ia'", &h80, &persona, "'hecho'", nulo, &p100))
        .await
        .unwrap();
}

#[tokio::test]
async fn todas_las_tablas_tienen_la_seguridad_por_fila_activa_y_forzada() {
    let Some(pool) = pool_migrado().await else { return };
    let filas: Vec<(String, bool, bool)> = sqlx::query_as(
        "SELECT c.relname::text, c.relrowsecurity, c.relforcerowsecurity
         FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace
         WHERE n.nspname = 'ia' AND c.relkind = 'r' AND c.relname <> '_sqlx_migrations' ORDER BY 1",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    let nombres: Vec<&str> = filas.iter().map(|(n, ..)| n.as_str()).collect();
    assert_eq!(
        nombres,
        [
            "auditoria",
            "conexiones_ia",
            "documento_fragmentos",
            "documento_roles",
            "documento_usos",
            "documentos",
            "ia_ejecuciones",
            "ia_llamadas",
            "ia_rutas",
            "ia_trabajos"
        ]
    );
    for (tabla, activa, forzada) in filas {
        assert!(
            activa && forzada,
            "{tabla}: RLS activa={activa} forzada={forzada}"
        );
    }
}
