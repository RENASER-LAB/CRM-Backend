//! Seguridad de la base de la spec 024 (B1 y B2) con `crm_app` contra PostgreSQL 18: seguridad por fila de cada tabla nueva (una
//! empresa no ve ni cambia lo de otra; sin empresa no se ve nada), `crm_app` sin `DELETE` ni dueño, la política de lectura pública
//! por código (plan §4.8: sus cuatro pruebas), el `CHECK` del descarte de un hallazgo y las 14 tablas de estos bloques más la de diseños de 037. Necesitan la base de prueba; sin ella se
//! saltan, salvo con `EXIGIR_BD=1`.
#![allow(clippy::unwrap_used, clippy::panic)]

mod comun;

use ia_api::landings::ColaPaginas;
use ia_application::ColaDeTrabajos;
use ia_outbound::EscrituraTrabajosPg;
use kernel::EmpresaId;
use plataforma::bd::transaccion_de;
use sqlx::{AssertSqlSafe, PgPool};
use uuid::Uuid;

/// Una empresa con una marca, un producto, un Pixel, una cuenta, una campaña (con el estado dado), su landing, una pregunta, un
/// paso, un hallazgo y una fila de la cola de salida, escritos por el dueño (la prueba mira lo que puede hacer `crm_app`).
async fn sembrar(dueno: &PgPool, estado: &str) -> (Uuid, Uuid, String) {
    let codigo: String = {
        let n = Uuid::now_v7().as_u128();
        (0..8)
            .map(|i| char::from(b"0123456789abcdefghjkmnpqrstvwxyz"[((n >> (i * 5)) & 31) as usize]))
            .collect()
    };
    let e: Uuid = sqlx::query_scalar(
        "INSERT INTO empresas.empresas (nombre, slug) VALUES ('Empresa', $1) RETURNING id",
    )
    .bind(format!("seg-024-{}", Uuid::now_v7().simple()))
    .fetch_one(dueno)
    .await
    .unwrap();
    // Las tablas fuerzan la seguridad por fila incluso al dueño. Cada semilla pertenece a una sola empresa.
    let mut tx = transaccion_de(dueno, EmpresaId::desde(e)).await.unwrap();
    let sql = format!(
        r#"
        WITH m AS (INSERT INTO empresas.marcas (empresa_id, nombre, nombre_corto, color) VALUES ('{e}', 'Marca', 'M', '#000000') RETURNING id),
        u AS (INSERT INTO usuarios.usuarios (email, nombre) VALUES ('seg{n}@x.pe', 'Usuario') RETURNING id),
        p AS (INSERT INTO ventas.productos (empresa_id, marca_id, nombre, tipo, precio, moneda, estado)
              SELECT '{e}', m.id, 'P', 'evento', 1, 'PEN', 'a_la_venta' FROM m RETURNING id),
        px AS (INSERT INTO anuncios.recursos (empresa_id, marca_id, tipo, nombre, texto, tiene_permiso)
               SELECT '{e}', m.id, 'pixel_meta', 'pixel', '{n}', true FROM m RETURNING id),
        c AS (INSERT INTO anuncios.cuentas_anuncios (empresa_id, plataforma, nombre, id_externo, estado, pixel_recurso_id)
              SELECT '{e}', 'meta', 'C', 'act_{n}', 'conectada', px.id FROM px RETURNING id),
        ca AS (INSERT INTO campanas.campanas (empresa_id, producto_id, cuenta_anuncios_id, nombre, codigo, estado, creado_por)
               SELECT '{e}', p.id, c.id, 'Campaña', '{codigo}', '{estado}', u.id FROM p, c, u RETURNING id)
        SELECT ca.id FROM ca"#,
        n = Uuid::now_v7().as_u128() % 1_000_000_000_000
    );
    let c: Uuid = sqlx::query_scalar(AssertSqlSafe(sql))
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    let a: Uuid = sqlx::query_scalar("INSERT INTO archivos.archivos (empresa_id, ruta, tipo_mime, bytes, huella) VALUES ($1, 'r', 'text/html', 1, repeat('a', 64)) RETURNING id")
        .bind(e).fetch_one(&mut *tx).await.unwrap();
    let filas: [(&str, &[u8]); 10] = [
        (
            "WITH r AS (INSERT INTO usuarios.roles (empresa_id, nombre) VALUES ($1, 'Conecta') RETURNING id), m AS (INSERT INTO usuarios.membresias (empresa_id, usuario_id, rol_id, nombre) SELECT $1, c.creado_por, r.id, 'Equipo' FROM campanas.campanas c, r WHERE c.id = $2 RETURNING id) INSERT INTO integraciones.integraciones (empresa_id, proveedor, tipo_token, id_externo, secreto_ref, conectada_por, estado, conectada_en) SELECT $1, 'meta', 'bisu', $2::uuid::text, 'ref', id, 'activa', now() FROM m",
            &[0, 1],
        ),
        (
            "INSERT INTO campanas.landings (empresa_id, campana_id, titular, descripcion, registro, archivo_id) VALUES ($1, $2, 'T', 'D', 'cuestionario', $3)",
            &[0, 1, 2],
        ),
        (
            "INSERT INTO campanas.formulario_preguntas (empresa_id, campana_id, orden, pregunta, tipo, obligatoria, paso) VALUES ($1, $2, 1, 'Nombre', 'nombre', true, 1)",
            &[0, 1],
        ),
        (
            "INSERT INTO campanas.landing_hallazgos (empresa_id, campana_id, archivo_id, tipo, severidad, origen, estado) VALUES ($1, $2, $3, 'formulario', 'bloqueante', 'determinista', 'abierto')",
            &[0, 1, 2],
        ),
        (
            "INSERT INTO campanas.landing_pasos (empresa_id, campana_id, paso, completado_por, completado_en) SELECT $1, $2, 'enlace', creado_por, now() FROM campanas.campanas WHERE id = $2",
            &[0, 1],
        ),
        (
            "INSERT INTO campanas.auditoria (empresa_id, actor_tipo, accion, entidad, resultado) VALUES ($1, 'sistema', 'x', 'campana', 'hecho')",
            &[0],
        ),
        (
            "INSERT INTO webhooks.eventos_salida (empresa_id, tipo, entidad_id, contenido) VALUES ($1, 'meta_lead', $2, '{}')",
            &[0, 1],
        ),
        (
            "INSERT INTO anuncios.pixel_conteos (empresa_id, pixel_recurso_id, evento, hora, conteo, leido_en) SELECT $1, id, 'PageView', date_trunc('hour', now()), 3, now() FROM anuncios.recursos WHERE empresa_id = $1",
            &[0],
        ),
        (
            "INSERT INTO anuncios.auditoria (empresa_id, actor_tipo, accion, entidad, resultado) VALUES ($1, 'sistema', 'x', 'recurso', 'hecho')",
            &[0],
        ),
        (
            "INSERT INTO generador.auditoria (empresa_id, actor_tipo, accion, entidad, resultado) VALUES ($1, 'sistema', 'x', 'generacion', 'hecho')",
            &[0],
        ),
    ];
    let valores = [e, c, a];
    for (sql, binds) in filas {
        let mut q = sqlx::query(sql);
        for i in binds {
            q = q.bind(valores[usize::from(*i)]);
        }
        q.execute(&mut *tx).await.unwrap_or_else(|x| panic!("{sql}: {x}"));
    }
    tx.commit().await.unwrap();
    (e, c, codigo)
}

/// Las tablas nuevas con seguridad por fila y un cambio que una empresa ajena intentaría.
const TABLAS: [(&str, &str); 13] = [
    (
        "campanas.campanas",
        "UPDATE campanas.campanas SET nombre = 'robado'",
    ),
    (
        "campanas.landings",
        "UPDATE campanas.landings SET titular = 'robado'",
    ),
    (
        "campanas.landing_pasos",
        "UPDATE campanas.landing_pasos SET completado_en = now()",
    ),
    (
        "campanas.formulario_preguntas",
        "UPDATE campanas.formulario_preguntas SET pregunta = 'robado'",
    ),
    (
        "campanas.landing_hallazgos",
        "UPDATE campanas.landing_hallazgos SET estado = 'resuelto'",
    ),
    ("campanas.auditoria", "SELECT 1 FROM campanas.auditoria"),
    (
        "anuncios.recursos",
        "UPDATE anuncios.recursos SET nombre = 'robado'",
    ),
    (
        "anuncios.cuentas_anuncios",
        "UPDATE anuncios.cuentas_anuncios SET nombre = 'robado'",
    ),
    (
        "anuncios.pixel_conteos",
        "UPDATE anuncios.pixel_conteos SET conteo = 0",
    ),
    (
        "integraciones.integraciones",
        "SELECT 1 FROM integraciones.integraciones",
    ),
    ("anuncios.auditoria", "SELECT 1 FROM anuncios.auditoria"),
    ("generador.auditoria", "SELECT 1 FROM generador.auditoria"),
    (
        "webhooks.eventos_salida",
        "UPDATE webhooks.eventos_salida SET intentos = 9",
    ),
];

async fn dueno() -> Option<PgPool> {
    comun::pool_migrado().await?;
    Some(
        plataforma::bd::conectar_para_migrar(&std::env::var("TEST_DATABASE_URL_MIGRACIONES").unwrap())
            .await
            .unwrap(),
    )
}

#[tokio::test]
async fn una_empresa_no_ve_ni_cambia_lo_de_otra_y_sin_empresa_no_se_ve_nada() {
    // Aceptación: 024-A40
    // Aceptación: 024-A74
    // Seguridad: seguridad por fila de las 13 tablas nuevas con datos.
    let Some(dueno) = dueno().await else { return };
    let app = comun::pool_migrado().await.unwrap();
    let (a, _, _) = sembrar(&dueno, "borrador").await;
    let (b, _, _) = sembrar(&dueno, "borrador").await;
    for (tabla, cambio) in TABLAS {
        let contar = format!("SELECT count(*) FROM {tabla} WHERE empresa_id = $1");
        let mut tx = transaccion_de(&app, EmpresaId::desde(b)).await.unwrap();
        let vistas: i64 = sqlx::query_scalar(AssertSqlSafe(contar.as_str()))
            .bind(a)
            .fetch_one(&mut *tx)
            .await
            .unwrap();
        assert_eq!(vistas, 0, "{tabla}: B ve filas de A");
        let propias: i64 = sqlx::query_scalar(AssertSqlSafe(contar))
            .bind(b)
            .fetch_one(&mut *tx)
            .await
            .unwrap();
        assert!(propias >= 1, "{tabla}: B no ve lo suyo");
        if cambio.starts_with("UPDATE") {
            let r = sqlx::query(AssertSqlSafe(format!("{cambio} WHERE empresa_id = $1")))
                .bind(a)
                .execute(&mut *tx)
                .await
                .unwrap();
            assert_eq!(r.rows_affected(), 0, "{tabla}: B cambió filas de A");
        }
        tx.rollback().await.unwrap();
        let mut sin = app.begin().await.unwrap();
        let todas: i64 = sqlx::query_scalar(AssertSqlSafe(format!("SELECT count(*) FROM {tabla}")))
            .fetch_one(&mut *sin)
            .await
            .unwrap();
        assert_eq!(todas, 0, "{tabla}: sin empresa fijada se ve algo");
    }
}

#[tokio::test]
async fn crm_app_no_borra_ni_es_duena_de_las_tablas() {
    // Aceptación: 024-A40
    // Seguridad: mínimo privilegio de crm_app.
    let Some(dueno) = dueno().await else { return };
    let app = comun::pool_migrado().await.unwrap();
    let (a, _, _) = sembrar(&dueno, "borrador").await;
    for tabla in TABLAS
        .iter()
        .map(|(t, _)| *t)
        .chain(["webhooks.webhooks_recibidos"])
    {
        let mut tx = transaccion_de(&app, EmpresaId::desde(a)).await.unwrap();
        let e = sqlx::query(AssertSqlSafe(format!("DELETE FROM {tabla}")))
            .execute(&mut *tx)
            .await
            .unwrap_err();
        assert_eq!(
            e.as_database_error().and_then(|d| d.code()).as_deref(),
            Some("42501"),
            "{tabla}: crm_app pudo borrar"
        );
        tx.rollback().await.unwrap();
        let mut tx = app.begin().await.unwrap();
        let e = sqlx::query(AssertSqlSafe(format!(
            "ALTER TABLE {tabla} DISABLE ROW LEVEL SECURITY"
        )))
        .execute(&mut *tx)
        .await
        .unwrap_err();
        assert_eq!(
            e.as_database_error().and_then(|d| d.code()).as_deref(),
            Some("42501"),
            "{tabla}: crm_app es dueña"
        );
    }
}

/// Ubica con la función pública en una transacción de `crm_app` sin empresa y devuelve lo que ve después de toda la tabla.
async fn ubicar(app: &PgPool, codigo: &str) -> (Vec<(Uuid, Uuid)>, i64) {
    let mut tx = app.begin().await.unwrap();
    let ids: Vec<(Uuid, Uuid)> =
        sqlx::query_as("SELECT empresa_id, campana_id FROM campanas.ubicar_publica($1)")
            .bind(codigo)
            .fetch_all(&mut *tx)
            .await
            .unwrap();
    let todas: i64 = sqlx::query_scalar("SELECT count(*) FROM campanas.campanas")
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    (ids, todas)
}

#[tokio::test]
async fn la_politica_publica_por_codigo_solo_deja_ver_una_campana_publicada_y_solo_sus_ids() {
    // Aceptación: 024-A52
    // Seguridad: las cuatro pruebas de la política de lectura por código (plan §4.8).
    let Some(dueno) = dueno().await else { return };
    let app = comun::pool_migrado().await.unwrap();
    let (ea, ca, codigo_a) = sembrar(&dueno, "publicada").await;
    let (_, _, codigo_b) = sembrar(&dueno, "publicada").await;
    let (_, _, codigo_borrador) = sembrar(&dueno, "borrador").await;
    let (_, _, codigo_terminada) = sembrar(&dueno, "terminada").await;
    // 1. Sin código fijado no se ve nada.
    let mut tx = app.begin().await.unwrap();
    let n: i64 = sqlx::query_scalar("SELECT count(*) FROM campanas.campanas")
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    assert_eq!(n, 0, "sin código se ve alguna campaña");
    drop(tx);
    // El código de A da solo los ids de A; y con él fijado, toda la tabla es una fila.
    let (ids, todas) = ubicar(&app, &codigo_a).await;
    assert_eq!((ids, todas), (vec![(ea, ca)], 1));
    // 2. Con el código de B no se ve A.
    let (ids, todas) = ubicar(&app, &codigo_b).await;
    assert_eq!(todas, 1);
    assert!(ids.iter().all(|(_, c)| *c != ca), "con el código de B se ve A");
    // 3. Una no publicada no se ve, aunque el código sea el suyo.
    for codigo in [&codigo_borrador, &codigo_terminada] {
        assert_eq!(
            ubicar(&app, codigo).await,
            (vec![], 0),
            "{codigo}: no publicada y se ve"
        );
    }
    // 4. Nunca se listan varias: comodines no coinciden con otros.
    for comodin in ["%", "_", "%%%%%%%%", "________", "' OR true --"] {
        assert_eq!(ubicar(&app, comodin).await, (vec![], 0), "{comodin}");
    }
    // Y es solo lectura: con el código fijado no se cambia nada.
    let mut tx = app.begin().await.unwrap();
    sqlx::query("SELECT * FROM campanas.ubicar_publica($1)")
        .bind(&codigo_a)
        .execute(&mut *tx)
        .await
        .unwrap();
    let r = sqlx::query("UPDATE campanas.campanas SET nombre = 'robado'")
        .execute(&mut *tx)
        .await
        .unwrap();
    assert_eq!(r.rows_affected(), 0, "la política pública dejó cambiar");
}

#[tokio::test]
async fn descartar_un_hallazgo_exige_quien_cuando_y_motivo_y_el_del_formulario_no_se_descarta() {
    // Aceptación: 024-A51
    let Some(dueno) = dueno().await else { return };
    let app = comun::pool_migrado().await.unwrap();
    let (a, _, _) = sembrar(&dueno, "borrador").await;
    let mut tx = transaccion_de(&app, EmpresaId::desde(a)).await.unwrap();
    let e = sqlx::query("UPDATE campanas.landing_hallazgos SET estado = 'descartado' WHERE empresa_id = $1")
        .bind(a)
        .execute(&mut *tx)
        .await
        .unwrap_err();
    assert_eq!(
        e.as_database_error().and_then(|d| d.code()).as_deref(),
        Some("23514"),
        "sin motivo ni quién"
    );
    tx.rollback().await.unwrap();
    let mut tx = transaccion_de(&app, EmpresaId::desde(a)).await.unwrap();
    let e = sqlx::query("UPDATE campanas.landing_hallazgos h SET estado = 'descartado', motivo_descarte = 'x', descartado_en = now(),
            descartado_por = (SELECT creado_por FROM campanas.campanas c WHERE c.id = h.campana_id) WHERE empresa_id = $1")
        .bind(a).execute(&mut *tx).await.unwrap_err();
    assert_eq!(
        e.as_database_error().and_then(|d| d.constraint()),
        Some("landing_hallazgos_formulario_no_se_descarta")
    );
}

#[tokio::test]
async fn campanas_y_disenos_crean_solo_las_tablas_aprobadas_con_claves_foraneas() {
    // Aceptación: 024-A45-B1
    let Some(dueno) = dueno().await else { return };
    let tablas: Vec<(String,)> = sqlx::query_as(
        "SELECT table_schema || '.' || table_name FROM information_schema.tables
         WHERE table_schema IN ('anuncios', 'campanas', 'webhooks', 'captacion', 'generador') AND table_name <> '_sqlx_migrations'
         ORDER BY 1")
        .fetch_all(&dueno).await.unwrap();
    let tablas: Vec<String> = tablas.into_iter().map(|(t,)| t).collect();
    let esperadas = [
        "anuncios.auditoria",
        "anuncios.cuentas_anuncios",
        "anuncios.pixel_conteos",
        "anuncios.recursos",
        "campanas.auditoria",
        "campanas.campanas",
        "campanas.formulario_preguntas",
        "campanas.landing_disenos",
        "campanas.landing_hallazgos",
        "campanas.landing_pasos",
        "campanas.landings",
        "generador.auditoria",
        "webhooks.eventos_salida",
        "webhooks.webhooks_recibidos",
    ];
    assert_eq!(
        tablas, esperadas,
        "13 tablas de la 024 más los diseños de la 037; las integraciones son de la 023"
    );
    // Cada relación con otra tabla es una clave foránea real: ninguna columna *_id de estas tablas queda sin la suya, salvo
    // las que el plan deja genéricas (eventos_salida.entidad_id) y la auditoría (usuario_id y entidad_id, como en todos los módulos).
    let sueltas: Vec<(String,)> = sqlx::query_as(
        "SELECT c.table_schema || '.' || c.table_name || '.' || c.column_name FROM information_schema.columns c
         WHERE c.table_schema IN ('anuncios', 'campanas', 'webhooks', 'generador') AND (c.column_name LIKE '%\\_id' OR c.column_name IN ('creado_por', 'completado_por', 'descartado_por', 'meta_visto_por', 'conectada_por'))
           AND NOT (c.table_name = 'auditoria' AND c.column_name IN ('usuario_id', 'entidad_id'))
           AND NOT (c.table_schema = 'webhooks' AND c.table_name = 'eventos_salida' AND c.column_name = 'entidad_id')
           AND NOT EXISTS (SELECT 1 FROM pg_constraint k JOIN pg_attribute at ON at.attrelid = k.conrelid AND at.attnum = ANY (k.conkey)
                           WHERE k.contype = 'f' AND k.conrelid = (quote_ident(c.table_schema) || '.' || quote_ident(c.table_name))::regclass
                             AND at.attname = c.column_name)
         ORDER BY 1")
        .fetch_all(&dueno).await.unwrap();
    assert!(sueltas.is_empty(), "columnas sin clave foránea: {sueltas:?}");
}

/// Aun con una fecha futura, la purga solo alcanza salidas enviadas hace más de 90 días.
#[tokio::test]
async fn la_purga_respeta_el_plazo_y_los_pendientes() {
    // Seguridad: nadie puede convertir la purga en un borrado general de la cola.
    let Some(dueno) = dueno().await else { return };
    let app = comun::pool_migrado().await.unwrap();
    let (empresa, _, _) = sembrar(&dueno, "borrador").await;
    let mut tx = transaccion_de(&app, EmpresaId::desde(empresa)).await.unwrap();
    sqlx::query(
        "INSERT INTO webhooks.eventos_salida (empresa_id, tipo, entidad_id, contenido, enviado_en)
         VALUES ($1, 'meta_lead', uuidv7(), '{}', now() - interval '91 days'),
                ($1, 'meta_lead', uuidv7(), '{}', now() - interval '89 days')",
    )
    .bind(empresa)
    .execute(&mut *tx)
    .await
    .unwrap();
    const PURGAR: &str = "SELECT webhooks.purgar_enviados(now() + interval '1 day')";
    let borradas: i64 = sqlx::query_scalar(PURGAR).fetch_one(&mut *tx).await.unwrap();
    assert_eq!(borradas, 0);
    sqlx::query(
        "SELECT set_config('app.empresa_id', '', true), set_config('app.trabajador','webhooks',true)",
    )
    .execute(&mut *tx)
    .await
    .unwrap();
    let _: i64 = sqlx::query_scalar(PURGAR).fetch_one(&mut *tx).await.unwrap();
    let quedan: (i64, i64) = sqlx::query_as(
        "SELECT count(*) FILTER (WHERE enviado_en IS NULL),
                count(*) FILTER (WHERE enviado_en > now() - interval '90 days')
         FROM webhooks.eventos_salida WHERE empresa_id = $1",
    )
    .bind(empresa)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    assert_eq!(quedan, (1, 1));
    let total: i64 = sqlx::query_scalar("SELECT count(*) FROM webhooks.eventos_salida WHERE empresa_id = $1")
        .bind(empresa)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    assert_eq!(total, 2);
    tx.rollback().await.unwrap();
}

/// Solo una campaña de la empresa puede acompañar a su publicación, incluso al escribir directamente con crm_app.
#[tokio::test]
async fn la_publicacion_solo_admite_campanas_de_su_empresa() {
    // Seguridad: la clave incluye la empresa incluso cuando el id de la campaña ajena existe (#103).
    let Some(dueno) = dueno().await else { return };
    let app = comun::pool_migrado().await.unwrap();
    let (empresa, propia, _) = sembrar(&dueno, "borrador").await;
    let (_, ajena, _) = sembrar(&dueno, "borrador").await;
    let mut tx = transaccion_de(&app, EmpresaId::desde(empresa)).await.unwrap();
    // crm_app puede elegir campaña al insertar. Al actualizar solo puede cambiar el estado.
    let insertar = "INSERT INTO publicaciones.publicaciones
         (empresa_id, marca_id, autor_id, campana_id, formato, origen, proporcion, titulo, texto, destino, estado)
         SELECT c.empresa_id, p.marca_id, c.creado_por, $2, 'imagen', 'subida', 'cuadrada', 'T', 'D', 'landing', 'borrador'
         FROM campanas.campanas c JOIN ventas.productos p ON (p.empresa_id, p.id) = (c.empresa_id, c.producto_id)
         WHERE c.id = $1 RETURNING id";
    let _: Uuid = sqlx::query_scalar(insertar)
        .bind(propia)
        .bind(propia)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    let error = sqlx::query(insertar)
        .bind(propia)
        .bind(ajena)
        .execute(&mut *tx)
        .await
        .unwrap_err();
    let error = error.as_database_error().unwrap();
    assert_eq!(error.code().as_deref(), Some("23503"));
    assert_eq!(error.constraint(), Some("publicaciones_campana"));
    tx.rollback().await.unwrap();
}

/// El destino de un trabajo de IA (ia 0009, issue #54): uno de campaña lleva campaña y nunca publicación; uno de publicación no lleva
/// campaña y su publicación puede estar vacía. La campaña debe existir en la empresa solicitante y `para` es obligatorio.
#[tokio::test]
async fn la_cola_rechaza_destinos_mezclados_sin_dueno_y_una_campana_ajena() {
    // Seguridad: el CHECK y la clave externa siguen siendo necesarios con seguridad por fila.
    let Some(dueno) = dueno().await else { return };
    let app = comun::pool_migrado().await.unwrap();
    let (e, c, _) = sembrar(&dueno, "borrador").await;
    let (_, ajena, _) = sembrar(&dueno, "borrador").await;
    // (para, campaña, publicación, lo que debe rechazar): el nombre de la restricción, o `None` si pasa.
    for (para, campana, publicacion, esperada) in [
        (
            Some("campana"),
            Some(c),
            Some(Uuid::now_v7()),
            Some("ia_trabajos_destino"),
        ),
        (Some("campana"), None, None, Some("ia_trabajos_destino")),
        (Some("publicacion"), Some(c), None, Some("ia_trabajos_destino")),
        (Some("campana"), Some(ajena), None, Some("ia_trabajos_campana")),
        (Some("otra"), None, None, Some("ia_trabajos_destino")),
        (None, None, None, None),
        (Some("publicacion"), None, None, None),
        (Some("campana"), Some(c), None, None),
    ] {
        let mut tx = transaccion_de(&app, EmpresaId::desde(e)).await.unwrap();
        let r = sqlx::query("INSERT INTO ia.ia_trabajos (empresa_id,para,campana_id,publicacion_id,solicitado_por,tarea,clave,entrada)
          SELECT $1,$2,$3,$4,creado_por,'texto','prueba-031','{}' FROM campanas.campanas WHERE empresa_id=$1 AND id=$5")
          .bind(e).bind(para).bind(campana).bind(publicacion).bind(c).execute(&mut *tx).await;
        match (para, esperada, r) {
            (None, _, Err(error)) => assert_eq!(
                error.as_database_error().and_then(|d| d.code()).as_deref(),
                Some("23502"),
                "sin `para` no hay dueño: {error}"
            ),
            (_, Some(esperada), Err(error)) => assert_eq!(
                error.as_database_error().and_then(|d| d.constraint()),
                Some(esperada),
                "{error}"
            ),
            (_, None, Ok(r)) => assert_eq!(r.rows_affected(), 1),
            (p, esperada, r) => panic!("{p:?} {esperada:?}: {r:?}"),
        }
        tx.rollback().await.unwrap();
    }
}

/// 54-A4: las dos colas de `ia_trabajos` se separan por `para` y ya no por `publicacion_id`: el turno de publicaciones nunca toma un trabajo
/// de campaña (que lleva campaña y su publicación vacía), y el de páginas nunca toma uno de publicación (que también nace con la
/// publicación vacía). Cada cola recorre lo que haya hasta vaciarse: lo de otras pruebas se toma también, pero no cruza.
#[tokio::test]
async fn la_cola_de_publicaciones_y_la_de_paginas_no_se_toman_trabajos_entre_si() {
    // Seguridad: separar por el dueño del trabajo, no por una columna que ahora nace vacía en las dos.
    let Some(dueno) = dueno().await else { return };
    let app = comun::pool_migrado().await.unwrap();
    let (e, c, _) = sembrar(&dueno, "borrador").await;
    let mut tx = transaccion_de(&app, EmpresaId::desde(e)).await.unwrap();
    let publicacion: Uuid = sqlx::query_scalar(
        "INSERT INTO ia.ia_trabajos (empresa_id,para,tarea,clave,entrada) VALUES ($1,'publicacion','texto','cruce-pub','{}') RETURNING id",
    )
    .bind(e)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    let pagina: Uuid = sqlx::query_scalar(
        "INSERT INTO ia.ia_trabajos (empresa_id,para,campana_id,solicitado_por,tarea,clave,entrada)
         SELECT $1,'campana',$2,creado_por,'texto','cruce-pag','{}' FROM campanas.campanas WHERE empresa_id=$1 AND id=$2 RETURNING id",
    )
    .bind(e)
    .bind(c)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let cola = EscrituraTrabajosPg::nuevo(app.clone());

    let mut de_publicaciones = Vec::new();
    while let Some(t) = cola
        .tomar_siguiente(
            time::OffsetDateTime::now_utc(),
            std::time::Duration::from_secs(600),
            3,
        )
        .await
        .unwrap()
    {
        de_publicaciones.push(t.id.valor());
    }
    assert!(
        de_publicaciones.contains(&publicacion),
        "el turno de publicaciones toma el suyo"
    );
    assert!(!de_publicaciones.contains(&pagina), "y no toma el de la campaña");

    let mut de_paginas = Vec::new();
    while let Some(t) = cola.tomar().await.unwrap() {
        de_paginas.push(t.id);
    }
    assert!(de_paginas.contains(&pagina), "el turno de páginas toma el suyo");
    assert!(
        !de_paginas.contains(&publicacion),
        "y no toma el de la publicación"
    );
}

/// Un paquete solo se guarda una vez por campaña y permanece visible únicamente para su empresa.
#[tokio::test]
async fn un_diseno_guardado_es_unico_inmutable_y_aislado() {
    // Seguridad: el rol de la aplicación no puede modificar el historial ni leer o crear diseños ajenos.
    let Some(dueno) = dueno().await else { return };
    let app = comun::pool_migrado().await.unwrap();
    let (empresa, campana, _) = sembrar(&dueno, "borrador").await;
    let (otra, _, _) = sembrar(&dueno, "borrador").await;
    let mut propia = transaccion_de(&app, EmpresaId::desde(empresa)).await.unwrap();
    let (archivo, autor): (Uuid, Uuid) = sqlx::query_as(
        "WITH paquete AS (INSERT INTO archivos.archivos (empresa_id, ruta, tipo_mime, bytes, huella)
         VALUES ($1, 'kit.zip', 'application/zip', 100, repeat('b', 64)) RETURNING id)
         SELECT paquete.id, c.creado_por FROM paquete, campanas.campanas c WHERE c.id=$2",
    )
    .bind(empresa)
    .bind(campana)
    .fetch_one(&mut *propia)
    .await
    .unwrap();
    const GUARDAR: &str = "INSERT INTO campanas.landing_disenos
        (empresa_id, campana_id, archivo_id, creado_por, nombre, huella)
        VALUES ($1, $2, $3, $4, 'Taller', repeat('c', 64)) RETURNING id";
    let guardar = || {
        sqlx::query_scalar::<_, Uuid>(GUARDAR)
            .bind(empresa)
            .bind(campana)
            .bind(archivo)
            .bind(autor)
    };
    // Aceptación: 039-R4
    let id = guardar().fetch_one(&mut *propia).await.unwrap();
    let tipo: (String, String) =
        sqlx::query_as("SELECT origen,formato FROM campanas.landing_disenos WHERE id=$1")
            .bind(id)
            .fetch_one(&mut *propia)
            .await
            .unwrap();
    assert_eq!(tipo, ("generador".into(), "zip".into()));
    let permisos: (bool, bool, bool) = sqlx::query_as(
        "SELECT relforcerowsecurity, has_table_privilege(oid,'UPDATE'), has_table_privilege(oid,'DELETE')
         FROM pg_class WHERE oid='campanas.landing_disenos'::regclass",
    )
    .fetch_one(&mut *propia)
    .await
    .unwrap();
    assert_eq!(permisos, (true, false, false));
    propia.commit().await.unwrap();

    // La misma inserción de la 037 no puede atribuir al generador un HTML ni introducir formatos nuevos.
    for (origen, formato) in [("generador", "html"), ("otro", "zip"), ("subida", "js")] {
        let mut invalida = transaccion_de(&app, EmpresaId::desde(empresa)).await.unwrap();
        let error = sqlx::query(
            "INSERT INTO campanas.landing_disenos
            (empresa_id,campana_id,archivo_id,creado_por,nombre,huella,origen,formato)
            SELECT empresa_id,campana_id,archivo_id,creado_por,nombre,huella,$2,$3
            FROM campanas.landing_disenos WHERE id=$1",
        )
        .bind(id)
        .bind(origen)
        .bind(formato)
        .execute(&mut *invalida)
        .await
        .unwrap_err();
        assert_eq!(
            error.as_database_error().unwrap().constraint(),
            Some("landing_disenos_tipo")
        );
        invalida.rollback().await.unwrap();
    }
    let mut repetida = transaccion_de(&app, EmpresaId::desde(empresa)).await.unwrap();
    let error = guardar().fetch_one(&mut *repetida).await.unwrap_err();
    assert_eq!(
        error.as_database_error().unwrap().constraint(),
        Some("landing_disenos_version")
    );
    repetida.rollback().await.unwrap();

    let mut ajena = transaccion_de(&app, EmpresaId::desde(otra)).await.unwrap();
    let filtrada = sqlx::query_scalar::<_, Uuid>("SELECT id FROM campanas.landing_disenos WHERE id=$1")
        .bind(id)
        .fetch_optional(&mut *ajena)
        .await
        .unwrap();
    assert_eq!(filtrada, None);
    let error = guardar().fetch_one(&mut *ajena).await.unwrap_err();
    assert_eq!(
        error.as_database_error().unwrap().code().as_deref(),
        Some("42501")
    );
}

/// Una imagen de la 034 pertenece a una campaña y exige un solicitante sin número de lámina.
#[tokio::test]
async fn fotos_de_campana_con_solicitante_y_sin_lamina() {
    // Seguridad: una imagen destinada a una campaña no usa el vínculo de las publicaciones.
    let Some(dueno) = dueno().await else { return };
    let app = comun::pool_migrado().await.unwrap();
    let (e, c, _) = sembrar(&dueno, "borrador").await;
    for (solicitante, lamina, correcto) in [
        (true, None, true),
        (false, None, false),
        (true, Some(1i16), false),
    ] {
        let mut tx = transaccion_de(&app, EmpresaId::desde(e)).await.unwrap();
        let r=sqlx::query("INSERT INTO ia.ia_trabajos (empresa_id,para,campana_id,solicitado_por,lamina_orden,tarea,clave,entrada)
            SELECT $1,'campana',$2,CASE WHEN $3 THEN creado_por END,$4,'imagen','foto-034','{}' FROM campanas.campanas WHERE empresa_id=$1 AND id=$2")
            .bind(e).bind(c).bind(solicitante).bind(lamina).execute(&mut *tx).await;
        if correcto {
            assert_eq!(r.unwrap().rows_affected(), 1);
        } else {
            assert_eq!(
                r.unwrap_err().as_database_error().and_then(|d| d.constraint()),
                Some("ia_trabajos_destino")
            );
        }
        tx.rollback().await.unwrap();
    }
}
