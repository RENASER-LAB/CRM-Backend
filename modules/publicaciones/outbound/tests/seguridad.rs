//! Seguridad de publicaciones contra PostgreSQL 18 de prueba: el aislamiento por empresa lo hace la política `por_empresa`,
//! no el código; `crm_app` tiene los privilegios mínimos; y la auditoría se guarda en la misma transacción que el cambio y no
//! se puede cambiar ni borrar (spec 012, T6; regla I-001).
#![allow(clippy::unwrap_used)]

mod comun;

use comun::{archivo, carrusel, empresa, marca, pool_migrado};
use kernel::{EmpresaId, MarcasVisibles};
use plataforma::bd::transaccion_de;
use publicaciones_application::ports::outbound::{
    ActorAuditoria, DatosAuditoria, DejarPorAprobar, ErrorGuardarPublicacion, GuardarArchivoDeLamina,
    GuardarPublicacion, LeerPublicaciones,
};
use publicaciones_outbound::{EscrituraPublicacionesPg, LecturaPublicacionesPg};
use sqlx::PgPool;

/// Las tablas del módulo que llevan `empresa_id` y la seguridad por fila.
const TABLAS: [&str; 6] = [
    "publicaciones",
    "publicacion_laminas",
    "publicacion_hashtags",
    "publicacion_revisiones",
    "reglas_red",
    "auditoria",
];

/// Cuántas filas ve la empresa en la tabla, sin ningún filtro propio.
async fn filas_vistas_por(pool: &PgPool, empresa: EmpresaId, tabla: &str) -> i64 {
    let mut tx = transaccion_de(pool, empresa).await.unwrap();
    let n = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "SELECT count(*) FROM publicaciones.{tabla}"
    )))
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    n
}

/// Datos de auditoría de una acción de la IA con su herramienta.
fn de_la_ia(accion: &str) -> DatosAuditoria {
    DatosAuditoria {
        actor: ActorAuditoria::Ia,
        // La IA siempre actúa en nombre de quien la activó (forma común de auditoría).
        usuario: Some(uuid::Uuid::from_u128(7)),
        accion: accion.into(),
        herramienta: Some("generar_imagen".into()),
        id_pedido: Some("pedido-1".into()),
    }
}

/// El aislamiento lo hace la política `por_empresa`: estas consultas no filtran por empresa. Si la política se rompe (por
/// ejemplo, `USING (true)`), esta prueba debe fallar (regla I-001).
#[tokio::test]
async fn la_seguridad_por_fila_aisla_cada_empresa_sin_ayuda_del_codigo() {
    let Some(pool) = pool_migrado().await else { return };
    let (a, b) = (empresa(&pool).await, empresa(&pool).await);
    let ma = marca(&pool, a).await;
    let escritura = EscrituraPublicacionesPg::nuevo(pool.clone());
    let mut nueva = carrusel(a, ma, 2);
    nueva.auditoria = Some(de_la_ia("crear"));
    escritura.guardar(&nueva).await.unwrap();
    let regla =
        publicaciones_domain::ReglaRed::nueva(publicaciones_domain::Plataforma::Instagram, 3, 100).unwrap();
    publicaciones_application::ports::outbound::GuardarReglaRed::guardar(
        &publicaciones_outbound::ReglasRedPg::nuevo(pool.clone()),
        a,
        ma,
        publicaciones_domain::Formato::Carrusel,
        &regla,
    )
    .await
    .unwrap();

    for tabla in [
        "publicaciones",
        "publicacion_laminas",
        "publicacion_hashtags",
        "reglas_red",
        "auditoria",
    ] {
        assert!(
            filas_vistas_por(&pool, a, tabla).await > 0,
            "A no ve lo suyo en {tabla}"
        );
        assert_eq!(
            filas_vistas_por(&pool, b, tabla).await,
            0,
            "B ve filas de A en {tabla}"
        );
    }
    // Sin empresa fijada no se ve nada.
    for tabla in TABLAS {
        let n: i64 = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
            "SELECT count(*) FROM publicaciones.{tabla}"
        )))
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(n, 0, "sin empresa fijada se ven filas de {tabla}");
    }
    // Por el adaptador, la publicación de A tampoco aparece para B.
    let lectura = LecturaPublicacionesPg::nuevo(pool.clone());
    assert_eq!(
        lectura.ver(b, nueva.id, &MarcasVisibles::Todas).await.unwrap(),
        None
    );
    // B no puede escribir una fila a nombre de A (WITH CHECK).
    let mut tx = transaccion_de(&pool, b).await.unwrap();
    let ajena = sqlx::query(
        "INSERT INTO publicaciones.auditoria (empresa_id, actor_tipo, accion, entidad, resultado)
         VALUES ($1, 'sistema', 'x', 'publicacion', 'hecho')",
    )
    .bind(a.valor())
    .execute(&mut *tx)
    .await;
    assert!(ajena.is_err(), "B escribió una fila de A");
}

/// Privilegios mínimos: `crm_app` no borra nada, no cambia títulos ni textos y no toca la auditoría.
#[tokio::test]
async fn la_app_solo_tiene_los_privilegios_minimos() {
    let Some(pool) = pool_migrado().await else { return };
    let e = empresa(&pool).await;
    let m = marca(&pool, e).await;
    let escritura = EscrituraPublicacionesPg::nuevo(pool.clone());
    let mut nueva = carrusel(e, m, 1);
    nueva.auditoria = Some(de_la_ia("crear"));
    escritura.guardar(&nueva).await.unwrap();
    let prohibidas = [
        "UPDATE publicaciones.publicaciones SET titulo = 'otro'",
        "UPDATE publicaciones.publicaciones SET texto = 'otro'",
        "UPDATE publicaciones.publicacion_laminas SET titulo = 'otro'",
        "UPDATE publicaciones.publicacion_hashtags SET hashtag = '#otro'",
        "UPDATE publicaciones.auditoria SET accion = 'otra'",
        "UPDATE publicaciones.publicacion_revisiones SET nota = 'otra'",
        "UPDATE publicaciones.reglas_red SET max_caracteres = 5, marca_id = marca_id",
        "DELETE FROM publicaciones.publicaciones",
        "DELETE FROM publicaciones.publicacion_laminas",
        "DELETE FROM publicaciones.publicacion_hashtags",
        "DELETE FROM publicaciones.publicacion_revisiones",
        "DELETE FROM publicaciones.reglas_red",
        "DELETE FROM publicaciones.auditoria",
        "TRUNCATE publicaciones.auditoria",
        "TRUNCATE publicaciones.publicaciones CASCADE",
    ];
    for sql in prohibidas {
        let mut tx = transaccion_de(&pool, e).await.unwrap();
        let r = sqlx::query(sql).execute(&mut *tx).await;
        assert!(r.is_err(), "crm_app pudo: {sql}");
    }
    assert_eq!(filas_vistas_por(&pool, e, "publicaciones").await, 1);
    assert_eq!(filas_vistas_por(&pool, e, "auditoria").await, 1);
}

/// La auditoría queda en la misma transacción: crear, poner imagen y dejar por aprobar dejan una fila cada una, con la forma
/// común; y si la fila no se puede guardar, tampoco se guarda el cambio.
#[tokio::test]
async fn la_auditoria_se_guarda_con_el_cambio_o_no_se_guarda_ninguno() {
    let Some(pool) = pool_migrado().await else { return };
    let e = empresa(&pool).await;
    let m = marca(&pool, e).await;
    let escritura = EscrituraPublicacionesPg::nuevo(pool.clone());
    let mut nueva = carrusel(e, m, 1);
    nueva.auditoria = Some(de_la_ia("crear"));
    escritura.guardar(&nueva).await.unwrap();
    escritura
        .asignar(
            e,
            nueva.id,
            1,
            archivo(&pool, e).await,
            Some(&de_la_ia("asignar_imagen")),
        )
        .await
        .unwrap();
    escritura
        .dejar_por_aprobar(e, nueva.id, Some(&de_la_ia("enviar_a_aprobacion")))
        .await
        .unwrap();

    let mut tx = transaccion_de(&pool, e).await.unwrap();
    let filas: Vec<(String, String, String, String, Option<String>, String)> = sqlx::query_as(
        "SELECT actor_tipo, accion, entidad, resultado, herramienta, cambios::text
         FROM publicaciones.auditoria WHERE entidad_id = $1 ORDER BY creado_en, accion",
    )
    .bind(nueva.id.valor())
    .fetch_all(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(filas.len(), 3);
    let acciones: Vec<_> = filas.iter().map(|f| f.1.as_str()).collect();
    for a in ["crear", "asignar_imagen", "enviar_a_aprobacion"] {
        assert!(acciones.contains(&a), "falta {a}: {acciones:?}");
    }
    assert!(
        filas
            .iter()
            .all(|f| (f.0.as_str(), f.2.as_str(), f.3.as_str()) == ("ia", "publicacion", "hecho"))
    );
    assert!(filas.iter().all(|f| f.4.as_deref() == Some("generar_imagen")));
    let envio = filas.iter().find(|f| f.1 == "enviar_a_aprobacion").unwrap();
    assert!(
        envio.5.contains("\"antes\"") && envio.5.contains("por_aprobar"),
        "{}",
        envio.5
    );

    // Una herramienta con un actor que no es la IA viola el CHECK de la auditoría: se deshace también la publicación.
    let mut mala = carrusel(e, m, 1);
    mala.auditoria = Some(DatosAuditoria {
        actor: ActorAuditoria::Equipo,
        ..de_la_ia("crear")
    });
    assert!(matches!(
        escritura.guardar(&mala).await.unwrap_err(),
        ErrorGuardarPublicacion::Almacen(_)
    ));
    let lectura = LecturaPublicacionesPg::nuevo(pool.clone());
    assert_eq!(
        lectura.ver(e, mala.id, &MarcasVisibles::Todas).await.unwrap(),
        None,
        "no quedó la publicación sin su rastro"
    );
}

/// Las reglas de la forma común de auditoría las pone la base: cada `INSERT` malo falla aunque el código se equivoque.
#[tokio::test]
async fn la_base_rechaza_auditorias_que_no_cumplen_la_forma_comun() {
    let Some(pool) = pool_migrado().await else { return };
    let a = empresa(&pool).await;
    let malas = [
        (
            "ia sin herramienta",
            "'ia', gen_random_uuid(), NULL, 'hecho', NULL, NULL",
        ),
        (
            "equipo con herramienta",
            "'equipo', NULL, 'redactar', 'hecho', NULL, NULL",
        ),
        ("ia sin usuario", "'ia', NULL, 'redactar', 'hecho', NULL, NULL"),
        (
            "negado con cambios",
            "'equipo', NULL, NULL, 'negado', '{\"antes\": null}', NULL",
        ),
        (
            "id de pedido largo",
            "'sistema', NULL, NULL, 'hecho', NULL, repeat('x', 101)",
        ),
        (
            "herramienta larga",
            "'ia', gen_random_uuid(), repeat('h', 81), 'hecho', NULL, NULL",
        ),
    ];
    for (caso, valores) in malas {
        let mut tx = transaccion_de(&pool, a).await.unwrap();
        let sql = format!(
            "INSERT INTO publicaciones.auditoria \
             (empresa_id, actor_tipo, usuario_id, herramienta, resultado, cambios, id_pedido, accion, entidad) \
             VALUES ($1, {valores}, 'probar', 'publicacion')"
        );
        let r = sqlx::query(sqlx::AssertSqlSafe(sql))
            .bind(a.valor())
            .execute(&mut *tx)
            .await;
        assert!(r.is_err(), "la base aceptó: {caso}");
    }
}
