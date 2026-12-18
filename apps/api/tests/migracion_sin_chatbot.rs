//! Las migraciones `0006_sin_chatbot.sql` de chats y `0008_sin_chatbot.sql` de seguimiento (el chatbot va aparte, 2026-12-17) contra PostgreSQL de verdad. Una base aparte (la crea y
//! la borra la prueba) se migra hasta la 0005 y se llena con datos «viejos»: chats en `bot`, uno cerrado con motivo `bot`, pases a `bot`,
//! mensajes de `ia`, calificaciones y números con su `client_id` y su marca. Después se aplica la 0006 y se comprueba qué se convirtió, qué
//! se borró, que la base ya rechaza lo retirado y que `crm_app` no puede más que antes. Cada prueba lleva el id de su escenario (`017-A#`).
//!
//! Necesitan la base de prueba; sin ella se saltan, salvo con `EXIGIR_BD=1`.
#![allow(clippy::unwrap_used)]

mod comun;

use kernel::EmpresaId;
use plataforma::bd::transaccion_de;
use sqlx::PgPool;
use sqlx::postgres::{PgConnectOptions, PgPoolOptions};
use std::collections::BTreeSet;
use std::str::FromStr;
use uuid::Uuid;

/// Lo que dejó la migración, para comparar fuera de la base.
struct Resultado {
    /// Estado y versión de cada chat viejo, en el orden en que se crearon.
    chats: Vec<(String, Option<String>, i32)>,
    /// Destino de cada pase viejo, en el orden en que se crearon.
    pases: Vec<String>,
    /// Autor de cada mensaje viejo, en el orden en que se crearon.
    autores: Vec<String>,
    /// La marca del canal del número que tenía marca en su línea.
    marca_del_canal: Option<Uuid>,
    marca_esperada: Uuid,
    /// La marca del canal que ya tenía otra (no se pisa) y la del canal cuya línea nombraba una marca que no existe (queda vacía).
    marcas_aparte: (Option<Uuid>, Option<Uuid>),
    otra_marca: Uuid,
    /// Si quedó forzada la seguridad por fila de todas las tablas tocadas.
    forzadas: bool,
    /// Lo que PostgreSQL responde al intentar guardar de nuevo lo retirado (código de error de cada intento).
    rechazos: Vec<(&'static str, Option<String>)>,
    /// Cuántas de estas cosas siguen existiendo: la tabla `calificaciones`, `client_id`, `marca_id` de la línea, la política y la función.
    restos: i64,
    /// Los privilegios de `crm_app` antes y después.
    antes: BTreeSet<String>,
    despues: BTreeSet<String>,
}

/// El código de error de PostgreSQL de una sentencia que falló (`None` si no falló).
fn codigo<T>(r: Result<T, sqlx::Error>) -> Option<String> {
    match r {
        Err(sqlx::Error::Database(d)) => d.code().map(|c| c.into_owned()),
        _ => None,
    }
}

/// Todo lo que `crm_app` puede hacer en el esquema: cada privilegio de tabla y de columna, como texto `tabla.columna:PRIVILEGIO`.
async fn privilegios_de_la_app(pool: &PgPool) -> BTreeSet<String> {
    let columnas: Vec<String> = sqlx::query_scalar(
        "SELECT c.table_name || '.' || c.column_name || ':' || p
         FROM information_schema.columns c, unnest(ARRAY['SELECT', 'INSERT', 'UPDATE', 'REFERENCES']) AS p
         WHERE c.table_schema = 'conversaciones'
           AND has_column_privilege('crm_app', format('conversaciones.%I', c.table_name), c.column_name, p)",
    )
    .fetch_all(pool)
    .await
    .unwrap();
    let tablas: Vec<String> = sqlx::query_scalar(
        "SELECT t.table_name || ':' || p
         FROM information_schema.tables t, unnest(ARRAY['DELETE', 'TRUNCATE', 'TRIGGER']) AS p
         WHERE t.table_schema = 'conversaciones'
           AND has_table_privilege('crm_app', format('conversaciones.%I', t.table_name), p)",
    )
    .fetch_all(pool)
    .await
    .unwrap();
    columnas.into_iter().chain(tablas).collect()
}

/// Crea una base aparte, la migra hasta la 0005 con datos viejos, aplica la 0006 y mide el resultado.
async fn aplicar_la_0006(url_dueno: &str) -> Resultado {
    let nombre = format!("crm_mig0006_{}", &Uuid::new_v4().simple().to_string()[..12]);
    let general = plataforma::bd::conectar(url_dueno, 1).await.unwrap();
    sqlx::query(sqlx::AssertSqlSafe(format!("CREATE DATABASE {nombre}")))
        .execute(&general)
        .await
        .unwrap();
    let pool = PgPoolOptions::new()
        .max_connections(2)
        .connect_with(PgConnectOptions::from_str(url_dueno).unwrap().database(&nombre))
        .await
        .unwrap();
    let resultado = async {
        plataforma::bd::migrar(&pool, empresas_outbound::migraciones(), empresas_outbound::ESQUEMA).await.unwrap();
        plataforma::bd::migrar(&pool, usuarios_outbound::migraciones(), usuarios_outbound::ESQUEMA).await.unwrap();
        plataforma::bd::migrar(&pool, contactos_outbound::migraciones(), contactos_outbound::ESQUEMA).await.unwrap();
        let mut hasta_la_0005 = conversaciones_outbound::migraciones();
        hasta_la_0005.create_schema(conversaciones_outbound::ESQUEMA);
        hasta_la_0005.dangerous_set_table_name(format!("{}._sqlx_migrations", conversaciones_outbound::ESQUEMA));
        hasta_la_0005.run_to(5, &pool).await.unwrap();

        let empresa: Uuid = sqlx::query_scalar("INSERT INTO empresas.empresas (nombre, slug) VALUES ('Vieja', 'vieja-sin-chatbot') RETURNING id")
            .fetch_one(&pool)
            .await
            .unwrap();
        let marca = Uuid::new_v4();
        let mut tx = transaccion_de(&pool, EmpresaId::desde(empresa)).await.unwrap();
        sqlx::query("INSERT INTO empresas.marcas (id, empresa_id, nombre, nombre_corto, color) VALUES ($1, $2, 'Escuela', 'E', '#112233')")
            .bind(marca).bind(empresa)
            .execute(&mut *tx).await.unwrap();
        // Dos números: el A con marca y cuenta en su línea (el canal sin marca); el B sin nada.
        let (canal_a, canal_b, canal_c, canal_d) = (Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4());
        let otra_marca = Uuid::new_v4();
        sqlx::query("INSERT INTO empresas.marcas (id, empresa_id, nombre, nombre_corto, color) VALUES ($1, $2, 'Kelin', 'K', '#445566')")
            .bind(otra_marca).bind(empresa)
            .execute(&mut *tx).await.unwrap();
        for canal in [canal_a, canal_b, canal_c, canal_d] {
            sqlx::query("INSERT INTO conversaciones.canales (id, empresa_id, plataforma, nombre, id_externo) VALUES ($1, $2, 'whatsapp', 'N', $3)")
                .bind(canal).bind(empresa).bind(format!("ext-{canal}"))
                .execute(&mut *tx).await.unwrap();
        }
        sqlx::query("INSERT INTO conversaciones.lineas_whatsapp (empresa_id, canal_id, telefono_e164, marca_id, client_id) VALUES ($1, $2, '+51900000601', $3, 'cuenta-vieja-a')")
            .bind(empresa).bind(canal_a).bind(marca)
            .execute(&mut *tx).await.unwrap();
        sqlx::query("INSERT INTO conversaciones.lineas_whatsapp (empresa_id, canal_id, telefono_e164) VALUES ($1, $2, '+51900000602')")
            .bind(empresa).bind(canal_b)
            .execute(&mut *tx).await.unwrap();
        // El número C: su canal ya tenía OTRA marca (no se pisa). El D: su línea nombra una marca que no existe (el canal queda sin marca y la
        // migración no se rompe).
        sqlx::query("UPDATE conversaciones.canales SET marca_id = $3 WHERE empresa_id = $1 AND id = $2")
            .bind(empresa).bind(canal_c).bind(otra_marca)
            .execute(&mut *tx).await.unwrap();
        sqlx::query("INSERT INTO conversaciones.lineas_whatsapp (empresa_id, canal_id, telefono_e164, marca_id) VALUES ($1, $2, '+51900000603', $3)")
            .bind(empresa).bind(canal_c).bind(marca)
            .execute(&mut *tx).await.unwrap();
        sqlx::query("INSERT INTO conversaciones.lineas_whatsapp (empresa_id, canal_id, telefono_e164, marca_id) VALUES ($1, $2, '+51900000604', $3)")
            .bind(empresa).bind(canal_d).bind(Uuid::new_v4())
            .execute(&mut *tx).await.unwrap();
        // Cuatro chats: en `bot`; en `esperando`; cerrado con motivo `bot` y cerrado con motivo `inscrito`. Cada uno con su contacto.
        let mut chats = Vec::new();
        for (estado, motivo) in [("bot", None), ("esperando", None), ("cerrada", Some("bot")), ("cerrada", Some("inscrito"))] {
            let c: Uuid = sqlx::query_scalar("INSERT INTO contactos.contactos (empresa_id) VALUES ($1) RETURNING id")
                .bind(empresa).fetch_one(&mut *tx).await.unwrap();
            let chat: Uuid = sqlx::query_scalar(
                "INSERT INTO conversaciones.conversaciones (empresa_id, contacto_id, canal_id, estado, motivo_cierre, cerrada_en)
                 VALUES ($1, $2, $3, $4, $5, CASE WHEN $4 = 'cerrada' THEN now() END) RETURNING id",
            )
            .bind(empresa).bind(c).bind(canal_a).bind(estado).bind(motivo)
            .fetch_one(&mut *tx).await.unwrap();
            chats.push(chat);
        }
        // Pases: uno «devolver al bot», uno a la cola (el bot pidió una persona).
        for (destino, motivo) in [("bot", "El equipo devolvió el chat al bot"), ("cola", "Pide hablar con una persona")] {
            sqlx::query("INSERT INTO conversaciones.conversacion_pases (empresa_id, conversacion_id, destino, motivo) VALUES ($1, $2, $3, $4)")
                .bind(empresa).bind(chats[0]).bind(destino).bind(motivo)
                .execute(&mut *tx).await.unwrap();
        }
        // Mensajes: del contacto, de la IA (el bot) y del sistema.
        for (autor, externo) in [("contacto", "m1"), ("ia", "m2"), ("sistema", "m3")] {
            sqlx::query("INSERT INTO conversaciones.mensajes (empresa_id, conversacion_id, canal_id, autor_tipo, tipo, contenido, id_externo) VALUES ($1, $2, $3, $4, 'texto', 'x', $5)")
                .bind(empresa).bind(chats[0]).bind(canal_a).bind(autor).bind(externo)
                .execute(&mut *tx).await.unwrap();
        }
        sqlx::query("INSERT INTO conversaciones.calificaciones (empresa_id, conversacion_id, temperatura, razon) VALUES ($1, $2, 'caliente', 'Pidió el enlace de pago')")
            .bind(empresa).bind(chats[0])
            .execute(&mut *tx).await.unwrap();
        tx.commit().await.unwrap();

        let antes = privilegios_de_la_app(&pool).await;
        plataforma::bd::migrar(&pool, conversaciones_outbound::migraciones(), conversaciones_outbound::ESQUEMA).await.unwrap();
        let despues = privilegios_de_la_app(&pool).await;

        let mut tx = transaccion_de(&pool, EmpresaId::desde(empresa)).await.unwrap();
        let filas: Vec<(String, Option<String>, i32)> = sqlx::query_as(
            "SELECT estado, motivo_cierre, version FROM conversaciones.conversaciones ORDER BY iniciada_en, id",
        )
        .fetch_all(&mut *tx).await.unwrap();
        let pases: Vec<String> = sqlx::query_scalar("SELECT destino FROM conversaciones.conversacion_pases ORDER BY creado_en, id")
            .fetch_all(&mut *tx).await.unwrap();
        let autores: Vec<String> = sqlx::query_scalar("SELECT autor_tipo FROM conversaciones.mensajes ORDER BY id_externo")
            .fetch_all(&mut *tx).await.unwrap();
        let marca_del_canal: Option<Uuid> =
            sqlx::query_scalar("SELECT marca_id FROM conversaciones.canales WHERE id = $1").bind(canal_a)
                .fetch_one(&mut *tx).await.unwrap();
        let marca_de = |canal: Uuid| {
            sqlx::query_scalar::<_, Option<Uuid>>("SELECT marca_id FROM conversaciones.canales WHERE id = $1").bind(canal)
        };
        let marcas_aparte = (
            marca_de(canal_c).fetch_one(&mut *tx).await.unwrap(),
            marca_de(canal_d).fetch_one(&mut *tx).await.unwrap(),
        );
        tx.rollback().await.unwrap();

        // La base ya rechaza lo retirado (23514 = viola un CHECK).
        let mut rechazos = Vec::new();
        for (que, sentencia) in [
            ("un chat en bot", "UPDATE conversaciones.conversaciones SET estado = 'bot' WHERE id = $1"),
            ("un motivo bot", "UPDATE conversaciones.conversaciones SET motivo_cierre = 'bot' WHERE id = $1"),
            ("un pase al bot", "INSERT INTO conversaciones.conversacion_pases (empresa_id, conversacion_id, destino, motivo) SELECT empresa_id, id, 'bot', 'x' FROM conversaciones.conversaciones WHERE id = $1"),
            ("un mensaje de ia", "INSERT INTO conversaciones.mensajes (empresa_id, conversacion_id, canal_id, autor_tipo, tipo, contenido) SELECT empresa_id, id, canal_id, 'ia', 'texto', 'x' FROM conversaciones.conversaciones WHERE id = $1"),
        ] {
            let mut tx = transaccion_de(&pool, EmpresaId::desde(empresa)).await.unwrap();
            let r = sqlx::query(sentencia).bind(chats[1]).execute(&mut *tx).await;
            rechazos.push((que, codigo(r)));
            tx.rollback().await.unwrap();
        }
        // Un chat nuevo nace esperando.
        let mut tx = transaccion_de(&pool, EmpresaId::desde(empresa)).await.unwrap();
        let c: Uuid = sqlx::query_scalar("INSERT INTO contactos.contactos (empresa_id) VALUES ($1) RETURNING id")
            .bind(empresa).fetch_one(&mut *tx).await.unwrap();
        let nuevo: String = sqlx::query_scalar(
            "INSERT INTO conversaciones.conversaciones (empresa_id, contacto_id, canal_id) VALUES ($1, $2, $3) RETURNING estado",
        )
        .bind(empresa).bind(c).bind(canal_b)
        .fetch_one(&mut *tx).await.unwrap();
        tx.rollback().await.unwrap();
        rechazos.push(("el estado de un chat nuevo", Some(nuevo)));

        let restos: i64 = sqlx::query_scalar(
            "SELECT (SELECT count(*) FROM pg_class WHERE oid = to_regclass('conversaciones.calificaciones'))
                  + (SELECT count(*) FROM information_schema.columns WHERE table_schema = 'conversaciones'
                       AND table_name = 'lineas_whatsapp' AND column_name IN ('client_id', 'marca_id'))
                  + (SELECT count(*) FROM pg_policy WHERE polname = 'del_cliente_bot')
                  + (SELECT count(*) FROM pg_proc WHERE proname = 'linea_del_cliente')",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        let forzadas: bool = sqlx::query_scalar(
            "SELECT bool_and(relforcerowsecurity) FROM pg_class WHERE oid IN (
                'conversaciones.conversaciones'::regclass, 'conversaciones.conversacion_pases'::regclass,
                'conversaciones.mensajes'::regclass, 'conversaciones.lineas_whatsapp'::regclass, 'conversaciones.canales'::regclass)",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        Resultado { chats: filas, pases, autores, marca_del_canal, marca_esperada: marca, marcas_aparte, otra_marca, forzadas, rechazos, restos, antes, despues }
    }
    .await;
    pool.close().await;
    sqlx::query(sqlx::AssertSqlSafe(format!(
        "DROP DATABASE {nombre} WITH (FORCE)"
    )))
    .execute(&general)
    .await
    .unwrap();
    general.close().await;
    resultado
}

#[tokio::test]
async fn la_migracion_0006_convierte_lo_viejo_borra_lo_del_chatbot_y_no_da_mas_privilegios() {
    // Aceptación: 017-A51
    // Seguridad: la base rechaza de nuevo lo retirado y `crm_app` no puede más que antes de migrar.
    let Ok(url_dueno) = std::env::var("TEST_DATABASE_URL_MIGRACIONES") else {
        assert!(
            std::env::var("EXIGIR_BD").is_err(),
            "EXIGIR_BD=1 exige la base de prueba"
        );
        return;
    };
    let r = aplicar_la_0006(&url_dueno).await;
    // Convertir: bot → esperando (con la versión subida), motivo bot → no_responde, lo demás igual.
    assert_eq!(
        r.chats,
        vec![
            ("esperando".to_owned(), None, 2),
            ("esperando".to_owned(), None, 1),
            ("cerrada".to_owned(), Some("no_responde".to_owned()), 2),
            ("cerrada".to_owned(), Some("inscrito".to_owned()), 1),
        ]
    );
    assert_eq!(
        r.pases,
        vec!["cola", "cola"],
        "el pase al bot pasa a la cola; el que ya era de la cola no cambia"
    );
    assert_eq!(
        r.autores,
        vec!["contacto", "sistema", "sistema"],
        "los mensajes de la IA pasan a sistema"
    );
    assert_eq!(
        r.marca_del_canal,
        Some(r.marca_esperada),
        "la marca de la línea pasó a su canal"
    );
    assert_eq!(
        r.marcas_aparte,
        (Some(r.otra_marca), None),
        "un canal que ya tenía otra marca no la pierde y una marca que no existe no se copia ni rompe la migración"
    );
    // Borrar.
    assert_eq!(
        r.restos, 0,
        "no quedó ni la tabla de calificaciones, ni client_id, ni la marca de la línea, ni la política ni la función"
    );
    // Rechazar de nuevo lo retirado, y el estado de un chat nuevo.
    for (que, codigo) in &r.rechazos[..4] {
        assert_eq!(codigo.as_deref(), Some("23514"), "{que}");
    }
    assert_eq!(
        r.rechazos[4].1.as_deref(),
        Some("esperando"),
        "un chat nuevo nace esperando"
    );
    assert!(
        r.forzadas,
        "la 0006 dejó sin FORCE la seguridad por fila de alguna tabla"
    );
    // crm_app no puede más que antes.
    let de_mas: Vec<_> = r.despues.difference(&r.antes).collect();
    assert!(de_mas.is_empty(), "privilegios nuevos de crm_app: {de_mas:?}");
    assert!(r.despues.len() < r.antes.len(), "y pierde los de lo que se borró");
}

/// Convierte las interacciones viejas de seguimiento: devuelve (autor, persona, texto) de cada una, el código de error de guardar de nuevo
/// el autor retirado, si siguió forzada la seguridad por fila y los privilegios de `crm_app` antes y después.
async fn aplicar_la_0008_de_seguimiento(
    url_dueno: &str,
) -> (
    Vec<(String, Option<Uuid>, String)>,
    Option<String>,
    bool,
    BTreeSet<String>,
    BTreeSet<String>,
    Option<time::OffsetDateTime>,
) {
    let nombre = format!("crm_seg0008_{}", &Uuid::new_v4().simple().to_string()[..12]);
    let general = plataforma::bd::conectar(url_dueno, 1).await.unwrap();
    sqlx::query(sqlx::AssertSqlSafe(format!("CREATE DATABASE {nombre}")))
        .execute(&general)
        .await
        .unwrap();
    let pool = PgPoolOptions::new()
        .max_connections(2)
        .connect_with(PgConnectOptions::from_str(url_dueno).unwrap().database(&nombre))
        .await
        .unwrap();
    let resultado = async {
        plataforma::bd::migrar(&pool, empresas_outbound::migraciones(), empresas_outbound::ESQUEMA).await.unwrap();
        plataforma::bd::migrar(&pool, usuarios_outbound::migraciones(), usuarios_outbound::ESQUEMA).await.unwrap();
        plataforma::bd::migrar(&pool, contactos_outbound::migraciones(), contactos_outbound::ESQUEMA).await.unwrap();
        // La 0007 de seguimiento pone claves foráneas a publicaciones y a canales: van antes, en el orden de `crm_api::migrar`.
        plataforma::bd::migrar(&pool, archivos_outbound::migraciones(), archivos_outbound::ESQUEMA).await.unwrap();
        plataforma::bd::migrar(&pool, conversaciones_outbound::migraciones(), conversaciones_outbound::ESQUEMA).await.unwrap();
        plataforma::bd::migrar_hasta(&pool, publicaciones_outbound::migraciones(), publicaciones_outbound::ESQUEMA, publicaciones_outbound::ANTES_DE_CAMPANAS).await.unwrap();
        // Hasta la anterior a la 0008 (la 0006 de la landing y la 0007 de las claves foráneas): así `antes` ya cuenta sus privilegios y la
        // comparación solo ve lo que cambia la 0008.
        let mut antes_de_la_0008 = seguimiento_outbound::migraciones();
        antes_de_la_0008.create_schema(seguimiento_outbound::ESQUEMA);
        antes_de_la_0008.dangerous_set_table_name(format!("{}._sqlx_migrations", seguimiento_outbound::ESQUEMA));
        antes_de_la_0008.run_to(7, &pool).await.unwrap();
        let empresa: Uuid = sqlx::query_scalar("INSERT INTO empresas.empresas (nombre, slug) VALUES ('Vieja', 'vieja-seg-sin-chatbot') RETURNING id")
            .fetch_one(&pool)
            .await
            .unwrap();
        let marca = Uuid::new_v4();
        let mut tx = transaccion_de(&pool, EmpresaId::desde(empresa)).await.unwrap();
        sqlx::query("INSERT INTO empresas.marcas (id, empresa_id, nombre, nombre_corto, color) VALUES ($1, $2, 'Escuela', 'E', '#112233')")
            .bind(marca).bind(empresa)
            .execute(&mut *tx).await.unwrap();
        let contacto: Uuid = sqlx::query_scalar("INSERT INTO contactos.contactos (empresa_id) VALUES ($1) RETURNING id")
            .bind(empresa).fetch_one(&mut *tx).await.unwrap();
        let oportunidad: Uuid = sqlx::query_scalar(
            "INSERT INTO seguimiento.oportunidades (empresa_id, contacto_id, marca_id) VALUES ($1, $2, $3) RETURNING id",
        )
        .bind(empresa).bind(contacto).bind(marca)
        .fetch_one(&mut *tx).await.unwrap();
        // Dos interacciones del equipo sin persona (una es como la nota del sistema que escribirá la landing) y dos del bot, una de ellas con un texto de 2 000 caracteres.
        for (autor, texto) in [("equipo", "Llamé".to_owned()), ("equipo", "Se volvió a registrar".to_owned()), ("bot", "Le envió fechas y precio".to_owned()), ("bot", "x".repeat(2000))] {
            sqlx::query("INSERT INTO seguimiento.interacciones (empresa_id, contacto_id, oportunidad_id, autor_tipo, tipo, texto) VALUES ($1, $2, $3, $4, 'nota', $5)")
                .bind(empresa).bind(contacto).bind(oportunidad).bind(autor).bind(texto)
                .execute(&mut *tx).await.unwrap();
        }
        tx.commit().await.unwrap();
        let privilegios = |pool: PgPool| async move {
            let v: Vec<String> = sqlx::query_scalar(
                "SELECT c.table_name || '.' || c.column_name || ':' || p
                 FROM information_schema.columns c, unnest(ARRAY['SELECT', 'INSERT', 'UPDATE', 'REFERENCES']) AS p
                 WHERE c.table_schema = 'seguimiento'
                   AND has_column_privilege('crm_app', format('seguimiento.%I', c.table_name), c.column_name, p)",
            )
            .fetch_all(&pool)
            .await
            .unwrap();
            v.into_iter().collect::<BTreeSet<_>>()
        };
        let antes = privilegios(pool.clone()).await;
        plataforma::bd::migrar_hasta(&pool, seguimiento_outbound::migraciones(), seguimiento_outbound::ESQUEMA, seguimiento_outbound::ANTES_DE_CAMPANAS).await.unwrap();
        let despues = privilegios(pool.clone()).await;
        let mut tx = transaccion_de(&pool, EmpresaId::desde(empresa)).await.unwrap();
        let filas: Vec<(String, Option<Uuid>, String)> = sqlx::query_as(
            "SELECT autor_tipo, autor_id, texto FROM seguimiento.interacciones ORDER BY length(texto), texto",
        )
        .fetch_all(&mut *tx).await.unwrap();
        let atendido: Option<time::OffsetDateTime> =
            sqlx::query_scalar("SELECT atendido_en FROM seguimiento.oportunidades WHERE id = $1").bind(oportunidad)
                .fetch_one(&mut *tx).await.unwrap();
        tx.rollback().await.unwrap();
        let mut tx = transaccion_de(&pool, EmpresaId::desde(empresa)).await.unwrap();
        let r = sqlx::query("INSERT INTO seguimiento.interacciones (empresa_id, contacto_id, oportunidad_id, autor_tipo, tipo, texto) VALUES ($1, $2, $3, 'bot', 'nota', 'x')")
            .bind(empresa).bind(contacto).bind(oportunidad)
            .execute(&mut *tx).await;
        let rechazo = codigo(r);
        tx.rollback().await.unwrap();
        let forzada: bool = sqlx::query_scalar("SELECT relforcerowsecurity FROM pg_class WHERE oid = 'seguimiento.interacciones'::regclass")
            .fetch_one(&pool)
            .await
            .unwrap();
        (filas, rechazo, forzada, antes, despues, atendido)
    }
    .await;
    pool.close().await;
    sqlx::query(sqlx::AssertSqlSafe(format!(
        "DROP DATABASE {nombre} WITH (FORCE)"
    )))
    .execute(&general)
    .await
    .unwrap();
    general.close().await;
    resultado
}

#[tokio::test]
async fn la_migracion_0008_de_seguimiento_convierte_las_interacciones_del_bot_sin_dar_mas_privilegios() {
    // Aceptación: 018-A38
    // Seguridad: la base rechaza de nuevo el autor retirado y `crm_app` no gana privilegios.
    let Ok(url_dueno) = std::env::var("TEST_DATABASE_URL_MIGRACIONES") else {
        assert!(
            std::env::var("EXIGIR_BD").is_err(),
            "EXIGIR_BD=1 exige la base de prueba"
        );
        return;
    };
    let (filas, rechazo, forzada, antes, despues, atendido) =
        aplicar_la_0008_de_seguimiento(&url_dueno).await;
    let esperadas = vec![
        ("equipo".to_owned(), None, "Llamé".to_owned()),
        ("equipo".to_owned(), None, "Se volvió a registrar".to_owned()),
        (
            "equipo".to_owned(),
            None,
            "(mensaje automático) Le envió fechas y precio".to_owned(),
        ),
        (
            "equipo".to_owned(),
            None,
            format!(
                "(mensaje automático) {}",
                "x".repeat(2000 - "(mensaje automático) ".chars().count())
            ),
        ),
    ];
    assert_eq!(
        filas, esperadas,
        "el autor pasa a equipo sin persona; el texto dice que fue automático y cabe en 2 000; las que ya eran de equipo no se tocan"
    );
    assert_eq!(rechazo.as_deref(), Some("23514"), "el autor retirado ya no entra");
    assert!(
        forzada,
        "la 0008 dejó sin FORCE la seguridad por fila de interacciones"
    );
    assert_eq!(atendido, None, "convertir no marca la atención de nadie");
    assert_eq!(despues, antes, "crm_app queda con los mismos privilegios");
}
