//! Las migraciones que agregan las claves foráneas (issue #46: archivos 0002, publicaciones 0005 e ia 0003) sobre una base que
//! ya tenía datos. Cada prueba crea y borra una base aparte (el dueño de las tablas puede crear bases, `scripts/bd-prueba.sh`),
//! la migra hasta antes de las claves, carga filas y aplica las migraciones nuevas:
//! * filas buenas: pasan, quedan intactas y las claves quedan validadas;
//! * una fila vieja que no cumple: la migración falla a la vista, se deshace entera y no se pierde ni cambia ningún dato.
//!
//! También las que quitan el chatbot: la ia 0004 (rutas) se detiene a la vista con una ruta `chatbot` y la ia 0005
//! (`ia_ejecuciones.conversacion_id`) con una ejecución que la tenga; ninguna borra nada.
//!
//! Necesita `TEST_DATABASE_URL_MIGRACIONES`; sin ella se salta, salvo con `EXIGIR_BD=1`.
#![allow(clippy::unwrap_used)]

use kernel::EmpresaId;
use plataforma::bd::{self, transaccion_de};
use sqlx::PgPool;
use sqlx::postgres::{PgConnectOptions, PgPoolOptions};
use std::str::FromStr;
use uuid::Uuid;

/// Migra un módulo solo hasta la migración `hasta` (la última de antes del cambio que se prueba, o la del cambio).
async fn migrar_hasta(
    pool: &PgPool,
    mut migraciones: sqlx::migrate::Migrator,
    esquema: &'static str,
    hasta: i64,
) -> Result<(), sqlx::Error> {
    migraciones.create_schema(esquema);
    migraciones.dangerous_set_table_name(format!("{esquema}._sqlx_migrations"));
    migraciones.run_to(hasta, pool).await?;
    Ok(())
}

/// La base de antes de #46: todo migrado hasta lo que había (archivos 0001, publicaciones 0004, ia 0002).
async fn base_de_antes(pool: &PgPool) {
    bd::migrar(pool, empresas_outbound::migraciones(), empresas_outbound::ESQUEMA)
        .await
        .unwrap();
    bd::migrar(pool, usuarios_outbound::migraciones(), usuarios_outbound::ESQUEMA)
        .await
        .unwrap();
    bd::migrar(
        pool,
        contactos_outbound::migraciones(),
        contactos_outbound::ESQUEMA,
    )
    .await
    .unwrap();
    migrar_hasta(
        pool,
        archivos_outbound::migraciones(),
        archivos_outbound::ESQUEMA,
        1,
    )
    .await
    .unwrap();
    migrar_hasta(
        pool,
        publicaciones_outbound::migraciones(),
        publicaciones_outbound::ESQUEMA,
        4,
    )
    .await
    .unwrap();
    bd::migrar(
        pool,
        conversaciones_outbound::migraciones(),
        conversaciones_outbound::ESQUEMA,
    )
    .await
    .unwrap();
    migrar_hasta(pool, ia_outbound::migraciones(), ia_outbound::ESQUEMA, 2)
        .await
        .unwrap();
}

/// Las migraciones de #46, en el orden de `crm_api::migrar`. Las de ia, solo hasta la 0003: la 0005 se detiene con el
/// `conversacion_id` que carga [`cargar`] (se prueba aparte).
async fn aplicar_las_de_el_issue(pool: &PgPool) -> Result<(), sqlx::Error> {
    bd::migrar(pool, archivos_outbound::migraciones(), archivos_outbound::ESQUEMA).await?;
    bd::migrar(
        pool,
        publicaciones_outbound::migraciones(),
        publicaciones_outbound::ESQUEMA,
    )
    .await?;
    migrar_hasta(pool, ia_outbound::migraciones(), ia_outbound::ESQUEMA, 3).await
}

/// Ids de lo cargado: la persona buena y la que se usa como `subido_por`/`autor`/… (la buena o una que no existe).
struct Cargado {
    empresa: EmpresaId,
}

/// Carga una fila en cada tabla que gana una clave. `actor` es el id que se guarda en `subido_por`, `autor_id`, `titular_id`,
/// `solicitado_por`, `revisor_id` y `aprobada_por`: una persona real o, si no, un id que no existe. El trabajo de IA lleva una
/// publicación que todavía no existe (así se encola) y sin lámina.
async fn cargar(pool: &PgPool, actor: Option<Uuid>) -> Cargado {
    let real: Uuid =
        sqlx::query_scalar("INSERT INTO usuarios.usuarios (email, nombre) VALUES ($1, 'Vieja') RETURNING id")
            .bind(format!("vieja-{}@prueba.test", Uuid::new_v4().simple()))
            .fetch_one(pool)
            .await
            .unwrap();
    let actor = actor.unwrap_or(real);
    let empresa: Uuid =
        sqlx::query_scalar("INSERT INTO empresas.empresas (nombre, slug) VALUES ('Vieja', $1) RETURNING id")
            .bind(format!("vieja-{}", &Uuid::new_v4().simple().to_string()[..10]))
            .fetch_one(pool)
            .await
            .unwrap();
    let e = EmpresaId::desde(empresa);
    let mut tx = transaccion_de(pool, e).await.unwrap();
    let marca: Uuid = sqlx::query_scalar(
        "INSERT INTO empresas.marcas (empresa_id, nombre, nombre_corto, color) VALUES ($1, 'Marca vieja', 'M', '#aabbcc') RETURNING id",
    )
    .bind(empresa)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO archivos.archivos (empresa_id, ruta, tipo_mime, bytes, huella, subido_por) VALUES
         ($1, 'r/1', 'image/png', 1, $2, $4), ($1, 'r/2', 'image/png', 1, $3, NULL)",
    )
    .bind(empresa)
    .bind("a".repeat(64))
    .bind("b".repeat(64))
    .bind(actor)
    .execute(&mut *tx)
    .await
    .unwrap();
    let publicacion: Uuid = sqlx::query_scalar(
        "INSERT INTO publicaciones.publicaciones (empresa_id, marca_id, autor_id, formato, origen, proporcion, titulo, texto, destino, estado)
         VALUES ($1, $2, $3, 'imagen', 'ia', 'cuadrada', 't', 't', 'ninguno', 'borrador') RETURNING id",
    )
    .bind(empresa)
    .bind(marca)
    .bind(actor)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO publicaciones.publicacion_revisiones (empresa_id, publicacion_id, revisor_id, decision, enviada_en, decidida_en)
         VALUES ($1, $2, $3, 'aprobada', now(), now())",
    )
    .bind(empresa)
    .bind(publicacion)
    .bind(actor)
    .execute(&mut *tx)
    .await
    .unwrap();
    sqlx::query("INSERT INTO publicaciones.publicacion_laminas (empresa_id, publicacion_id, orden) VALUES ($1, $2, 1)")
        .bind(empresa)
        .bind(publicacion)
        .execute(&mut *tx)
        .await
        .unwrap();
    let contacto: Uuid = sqlx::query_scalar(
        "INSERT INTO contactos.contactos (empresa_id, nombre) VALUES ($1, 'Contacto viejo') RETURNING id",
    )
    .bind(empresa)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    let canal: Uuid = sqlx::query_scalar(
        "INSERT INTO conversaciones.canales (empresa_id, plataforma, nombre, id_externo) VALUES ($1, 'instagram', 'Canal viejo', 'ext-viejo') RETURNING id",
    )
    .bind(empresa)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    let conversacion: Uuid = sqlx::query_scalar(
        "INSERT INTO conversaciones.conversaciones (empresa_id, contacto_id, canal_id) VALUES ($1, $2, $3) RETURNING id",
    )
    .bind(empresa)
    .bind(contacto)
    .bind(canal)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    let conexion: Uuid = sqlx::query_scalar(
        "INSERT INTO ia.conexiones_ia (empresa_id, nombre, proveedor, metodo, titular_id) VALUES ($1, 'Cuenta vieja', 'openai', 'siwc', $2) RETURNING id",
    )
    .bind(empresa)
    .bind(actor)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    // Un trabajo de una publicación que todavía no existe (así se encola) y otro de la lámina 1 de una que sí.
    sqlx::query(
        "INSERT INTO ia.ia_trabajos (empresa_id, tarea, publicacion_id, lamina_orden, solicitado_por, clave, entrada)
         VALUES ($1, 'imagen', $2, NULL, $4, 'vieja', '{}'::jsonb), ($1, 'imagen', $3, 1, $4, 'vieja-lamina', '{}'::jsonb)",
    )
    .bind(empresa)
    .bind(Uuid::new_v4())
    .bind(publicacion)
    .bind(actor)
    .execute(&mut *tx)
    .await
    .unwrap();
    let ejecucion: Uuid = sqlx::query_scalar(
        "INSERT INTO ia.ia_ejecuciones (empresa_id, conexion_id, solicitado_por, conversacion_id, agente, modelo, estado, iniciada_en)
         VALUES ($1, $2, $3, $4, 'a', 'm', 'en_curso', now()) RETURNING id",
    )
    .bind(empresa)
    .bind(conexion)
    .bind(actor)
    .bind(conversacion)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO ia.ia_llamadas (empresa_id, ejecucion_id, orden, herramienta, autorizada, aprobada_por, resultado)
         VALUES ($1, $2, 1, 'h', true, $3, 'ok')",
    )
    .bind(empresa)
    .bind(ejecucion)
    .bind(actor)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    Cargado { empresa: e }
}

/// Cuántas filas hay en cada tabla tocada, vistas desde la empresa (con la seguridad por fila aplicada).
async fn conteos(pool: &PgPool, e: EmpresaId) -> Vec<i64> {
    let mut tx = transaccion_de(pool, e).await.unwrap();
    let mut n = Vec::new();
    for tabla in [
        "archivos.archivos",
        "publicaciones.publicaciones",
        "publicaciones.publicacion_revisiones",
        "ia.conexiones_ia",
        "ia.ia_trabajos",
        "ia.ia_ejecuciones",
        "ia.ia_llamadas",
    ] {
        n.push(
            sqlx::query_scalar(sqlx::AssertSqlSafe(format!("SELECT count(*) FROM {tabla}")))
                .fetch_one(&mut *tx)
                .await
                .unwrap(),
        );
    }
    n
}

/// De las claves nuevas: cuántas existen y cuántas están validadas.
async fn claves_nuevas(pool: &PgPool) -> (i64, i64) {
    sqlx::query_as(
        "SELECT count(*), count(*) FILTER (WHERE convalidated) FROM pg_constraint
         WHERE conname IN ('archivos_subido_por', 'publicaciones_autor', 'publicacion_revisiones_revisor', 'conexiones_ia_titular',
                           'ia_trabajos_solicitado_por', 'ia_trabajos_lamina', 'ia_ejecuciones_solicitado_por',
                           'ia_ejecuciones_conversacion', 'ia_llamadas_aprobada_por')",
    )
    .fetch_one(pool)
    .await
    .unwrap()
}

/// ¿Todas las tablas que las migraciones tocan siguen con la seguridad por fila FORZADA? Las migraciones se la quitan un
/// momento para poder comprobar las filas viejas: nunca puede quedar sin ella.
async fn todas_forzadas(pool: &PgPool) -> bool {
    sqlx::query_scalar(
        "SELECT bool_and(relforcerowsecurity) FROM pg_class WHERE oid IN (
            'archivos.archivos'::regclass, 'publicaciones.publicaciones'::regclass, 'publicaciones.publicacion_revisiones'::regclass,
            'publicaciones.publicacion_laminas'::regclass, 'conversaciones.conversaciones'::regclass, 'ia.conexiones_ia'::regclass,
            'ia.ia_trabajos'::regclass, 'ia.ia_ejecuciones'::regclass, 'ia.ia_llamadas'::regclass, 'ia.ia_rutas'::regclass)",
    )
    .fetch_one(pool)
    .await
    .unwrap()
}

/// Cuántas migraciones de `esquema` quedaron aplicadas con éxito.
async fn aplicadas(pool: &PgPool, esquema: &str) -> i64 {
    sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "SELECT count(*) FROM {esquema}._sqlx_migrations WHERE success"
    )))
    .fetch_one(pool)
    .await
    .unwrap()
}

/// Crea una base aparte, corre `prueba` con su pool de dueño y la borra (también si la prueba falla). `None` si no hay base.
async fn en_base_aparte<F, Fut>(prueba: F)
where
    F: FnOnce(PgPool) -> Fut,
    Fut: std::future::Future<Output = ()> + Send + 'static,
{
    let Ok(url) = std::env::var("TEST_DATABASE_URL_MIGRACIONES") else {
        assert!(
            std::env::var("EXIGIR_BD").is_err(),
            "EXIGIR_BD=1 exige la base de prueba"
        );
        return;
    };
    // El nombre lo genera la prueba (letras y dígitos), no viene de fuera.
    let nombre = format!("crm_fk46_{}", &Uuid::new_v4().simple().to_string()[..12]);
    let general = bd::conectar_para_migrar(&url).await.unwrap();
    sqlx::query(sqlx::AssertSqlSafe(format!("CREATE DATABASE {nombre}")))
        .execute(&general)
        .await
        .unwrap();
    let pool = PgPoolOptions::new()
        .max_connections(2)
        .connect_with(PgConnectOptions::from_str(&url).unwrap().database(&nombre))
        .await
        .unwrap();
    let resultado = tokio::spawn(prueba(pool.clone())).await;
    pool.close().await;
    sqlx::query(sqlx::AssertSqlSafe(format!(
        "DROP DATABASE {nombre} WITH (FORCE)"
    )))
    .execute(&general)
    .await
    .unwrap();
    general.close().await;
    resultado.unwrap();
}

/// Con filas buenas en cada tabla: las nueve claves entran validadas, no se pierde ninguna fila y todo queda con FORCE.
#[tokio::test]
async fn con_datos_buenos_las_claves_entran_validadas_y_no_se_pierde_nada() {
    en_base_aparte(|pool| async move {
        base_de_antes(&pool).await;
        assert_eq!(
            claves_nuevas(&pool).await,
            (0, 0),
            "antes de las migraciones no existe ninguna"
        );
        let cargado = cargar(&pool, None).await;
        let antes = conteos(&pool, cargado.empresa).await;
        assert_eq!(antes, vec![2, 1, 1, 1, 2, 1, 1]);

        aplicar_las_de_el_issue(&pool).await.unwrap();

        assert_eq!(
            claves_nuevas(&pool).await,
            (9, 9),
            "las nueve claves, todas validadas"
        );
        assert_eq!(conteos(&pool, cargado.empresa).await, antes);
        assert!(
            todas_forzadas(&pool).await,
            "alguna tabla quedó sin FORCE ROW LEVEL SECURITY"
        );
        // Volver a arrancar no cambia nada.
        aplicar_las_de_el_issue(&pool).await.unwrap();
        assert_eq!(claves_nuevas(&pool).await, (9, 9));
    })
    .await;
}

/// Una fila vieja con un actor que no existe: arrancar falla a la vista y la migración se deshace entera.
#[tokio::test]
async fn una_fila_vieja_que_no_cumple_detiene_la_migracion_sin_perder_datos() {
    en_base_aparte(|pool| async move {
        base_de_antes(&pool).await;
        let fantasma = Uuid::new_v4();
        let cargado = cargar(&pool, Some(fantasma)).await;
        let antes = conteos(&pool, cargado.empresa).await;

        // La primera (archivos) ya falla: el error nombra la clave y la migración no queda aplicada.
        let e = aplicar_las_de_el_issue(&pool).await.unwrap_err();
        assert!(e.to_string().contains("archivos_subido_por"), "{e}");
        assert_eq!(aplicadas(&pool, "archivos").await, 1, "la 0002 no quedó aplicada");
        assert_eq!(claves_nuevas(&pool).await, (0, 0), "ni una clave a medias");
        assert!(
            todas_forzadas(&pool).await,
            "la migración fallida dejó una tabla sin FORCE"
        );
        assert_eq!(
            conteos(&pool, cargado.empresa).await,
            antes,
            "ningún dato se perdió"
        );
        let guardado: Option<Uuid> = {
            let mut tx = transaccion_de(&pool, cargado.empresa).await.unwrap();
            let v = sqlx::query_scalar("SELECT subido_por FROM archivos.archivos WHERE ruta = 'r/1'")
                .fetch_one(&mut *tx)
                .await
                .unwrap();
            tx.rollback().await.unwrap();
            v
        };
        assert_eq!(guardado, Some(fantasma), "el dato viejo sigue como estaba");
    })
    .await;
}

/// Las de ia agregan varias claves en una sola migración: si una no se puede, ninguna queda (transacción única) y las tablas
/// ajenas que se tocaron un momento (láminas y conversaciones) siguen con FORCE. Cada caso deja huérfana una sola columna.
#[tokio::test]
async fn la_migracion_de_ia_se_deshace_entera_si_una_clave_no_se_puede_validar() {
    for (arreglo, clave) in [
        (
            "UPDATE ia.conexiones_ia SET titular_id = gen_random_uuid()",
            "conexiones_ia_titular",
        ),
        (
            "UPDATE ia.ia_trabajos SET solicitado_por = gen_random_uuid()",
            "ia_trabajos_solicitado_por",
        ),
        (
            "UPDATE ia.ia_trabajos SET lamina_orden = 9 WHERE lamina_orden = 1",
            "ia_trabajos_lamina",
        ),
        (
            "UPDATE ia.ia_ejecuciones SET solicitado_por = gen_random_uuid()",
            "ia_ejecuciones_solicitado_por",
        ),
        (
            "UPDATE ia.ia_ejecuciones SET conversacion_id = gen_random_uuid()",
            "ia_ejecuciones_conversacion",
        ),
        (
            "UPDATE ia.ia_llamadas SET aprobada_por = gen_random_uuid()",
            "ia_llamadas_aprobada_por",
        ),
    ] {
        en_base_aparte(move |pool| async move {
            base_de_antes(&pool).await;
            let cargado = cargar(&pool, None).await;
            let mut tx = transaccion_de(&pool, cargado.empresa).await.unwrap();
            sqlx::query(arreglo).execute(&mut *tx).await.unwrap();
            tx.commit().await.unwrap();
            let antes = conteos(&pool, cargado.empresa).await;
            bd::migrar(
                &pool,
                archivos_outbound::migraciones(),
                archivos_outbound::ESQUEMA,
            )
            .await
            .unwrap();
            bd::migrar(
                &pool,
                publicaciones_outbound::migraciones(),
                publicaciones_outbound::ESQUEMA,
            )
            .await
            .unwrap();

            let e = bd::migrar(&pool, ia_outbound::migraciones(), ia_outbound::ESQUEMA)
                .await
                .unwrap_err();
            assert!(e.to_string().contains(clave), "{clave}: {e}");
            assert_eq!(
                aplicadas(&pool, "ia").await,
                2,
                "{clave}: la 0003 no quedó aplicada"
            );
            // Las tres de archivos y publicaciones sí entraron; las de ia, ninguna.
            assert_eq!(claves_nuevas(&pool).await, (3, 3), "{clave}");
            assert!(todas_forzadas(&pool).await, "{clave}: quedó una tabla sin FORCE");
            assert_eq!(conteos(&pool, cargado.empresa).await, antes, "{clave}");
        })
        .await;
    }
}

/// Inserta una conexión y una ruta de la empresa con los valores dados (como dueño, en la transacción de la empresa) y devuelve el
/// error de la base si lo hay. `proveedor`/`metodo` son los de la conexión que se crea.
async fn ruta_de(
    pool: &PgPool,
    e: EmpresaId,
    tarea: &str,
    proveedor: &str,
    metodo: &str,
) -> Result<(), sqlx::Error> {
    let mut tx = transaccion_de(pool, e).await.unwrap();
    let conexion: Uuid = sqlx::query_scalar(
        "INSERT INTO ia.conexiones_ia (empresa_id, nombre, proveedor, metodo) VALUES ($1, $2, $3, $4) RETURNING id",
    )
    .bind(e.valor())
    .bind(format!("c-{}", Uuid::new_v4()))
    .bind(proveedor)
    .bind(metodo)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    let r = sqlx::query(
        "INSERT INTO ia.ia_rutas (empresa_id, tarea, orden, conexion_id, proveedor, metodo, modelo) VALUES ($1, $2, 1, $3, $4, $5, 'm')",
    )
    .bind(e.valor())
    .bind(tarea)
    .bind(conexion)
    .bind(proveedor)
    .bind(metodo)
    .execute(&mut *tx)
    .await
    .map(|_| ());
    if r.is_ok() {
        tx.commit().await.unwrap();
    }
    r
}

/// Corre las migraciones de ia en un pool propio de una conexión y lo cierra, como un arranque que se detiene. Hace falta
/// porque `Migrator::run` de sqlx 0.9.1 sale con `?` sin soltar su candado de sesión (`pg_advisory_lock`) cuando una
/// migración falla: si la conexión volviera al pool compartido, la siguiente [`bd::migrar`] esperaría ese candado.
async fn migrar_ia_y_cerrar(pool: &PgPool) -> Result<(), sqlx::Error> {
    let base: String = sqlx::query_scalar("SELECT current_database()")
        .fetch_one(pool)
        .await
        .unwrap();
    let url = std::env::var("TEST_DATABASE_URL_MIGRACIONES").unwrap();
    let aparte = PgPoolOptions::new()
        .max_connections(1)
        .connect_with(PgConnectOptions::from_str(&url).unwrap().database(&base))
        .await
        .unwrap();
    let r = bd::migrar(&aparte, ia_outbound::migraciones(), ia_outbound::ESQUEMA).await;
    aparte.close().await;
    r
}

/// Cuántas rutas ve la empresa, con la tarea dada.
async fn rutas_de(pool: &PgPool, e: EmpresaId, tarea: &str) -> i64 {
    let mut tx = transaccion_de(pool, e).await.unwrap();
    let n = sqlx::query_scalar("SELECT count(*) FROM ia.ia_rutas WHERE tarea = $1")
        .bind(tarea)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    tx.rollback().await.unwrap();
    n
}

/// La ia 0004 (el chatbot sale de las rutas): con una ruta `chatbot` en la base se detiene a la vista, sin borrar ni cambiar
/// nada y sin dejar la seguridad por fila sin FORCE; borrada esa ruta a mano, pasa, conserva las demás y ya no acepta `chatbot`
/// ni deja de exigir clave de API a los vectores.
#[tokio::test]
async fn una_ruta_de_chatbot_detiene_la_0004_y_sin_ella_el_chatbot_ya_no_entra() {
    en_base_aparte(|pool| async move {
        base_de_antes(&pool).await;
        let cargado = cargar(&pool, None).await;
        let e = cargado.empresa;
        bd::migrar(&pool, archivos_outbound::migraciones(), archivos_outbound::ESQUEMA).await.unwrap();
        bd::migrar(&pool, publicaciones_outbound::migraciones(), publicaciones_outbound::ESQUEMA).await.unwrap();
        migrar_hasta(&pool, ia_outbound::migraciones(), ia_outbound::ESQUEMA, 3).await.unwrap();
        // Hasta la 0003 el chatbot existe: una ruta suya (DeepSeek con clave) y otra de texto.
        ruta_de(&pool, e, "chatbot", "deepseek", "clave_api").await.unwrap();
        ruta_de(&pool, e, "texto", "openai", "siwc").await.unwrap();

        let error = migrar_ia_y_cerrar(&pool).await.unwrap_err();
        assert!(error.to_string().contains("tarea chatbot"), "{error}");
        assert_eq!(aplicadas(&pool, "ia").await, 3, "la 0004 no quedó aplicada");
        assert_eq!((rutas_de(&pool, e, "chatbot").await, rutas_de(&pool, e, "texto").await), (1, 1), "no se borró nada");
        assert!(todas_forzadas(&pool).await, "la migración fallida dejó una tabla sin FORCE");
        let forzada: bool = sqlx::query_scalar("SELECT relforcerowsecurity FROM pg_class WHERE oid = 'ia.ia_rutas'::regclass")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert!(forzada, "ia_rutas quedó sin FORCE");

        // Quien administra la base las borra a mano y vuelve a arrancar.
        let mut tx = transaccion_de(&pool, e).await.unwrap();
        sqlx::query("DELETE FROM ia.ia_rutas WHERE tarea = 'chatbot'").execute(&mut *tx).await.unwrap();
        tx.commit().await.unwrap();
        // Hasta la 0004: la 0005 se detendría con el `conversacion_id` que carga [`cargar`].
        migrar_hasta(&pool, ia_outbound::migraciones(), ia_outbound::ESQUEMA, 4).await.unwrap();
        assert_eq!(aplicadas(&pool, "ia").await, 4);
        assert_eq!(rutas_de(&pool, e, "texto").await, 1, "las demás rutas siguen");
        let forzada: bool = sqlx::query_scalar("SELECT relforcerowsecurity FROM pg_class WHERE oid = 'ia.ia_rutas'::regclass")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert!(forzada, "ia_rutas quedó sin FORCE");

        // Ya no entra `chatbot` (ni con DeepSeek y clave); lo demás sigue igual: DeepSeek con clave sirve para los vectores
        // y los vectores con la suscripción siguen prohibidos.
        let rechazo = ruta_de(&pool, e, "chatbot", "deepseek", "clave_api").await.unwrap_err();
        assert!(
            matches!(&rechazo, sqlx::Error::Database(d) if d.code().as_deref() == Some("23514") && d.constraint() == Some("ia_rutas_tarea_valida")),
            "{rechazo:?}"
        );
        ruta_de(&pool, e, "embeddings", "deepseek", "clave_api").await.unwrap();
        let sin_clave = ruta_de(&pool, e, "embeddings", "openai", "siwc").await.unwrap_err();
        assert!(
            matches!(&sin_clave, sqlx::Error::Database(d) if d.constraint() == Some("ia_rutas_embeddings_con_clave")),
            "{sin_clave:?}"
        );
        let regla_vieja: i64 = sqlx::query_scalar("SELECT count(*) FROM pg_constraint WHERE conname = 'ia_rutas_chatbot_deepseek'")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(regla_vieja, 0);
    })
    .await;
}

/// ¿Siguen en la base `ia.ia_ejecuciones.conversacion_id`, su clave y su índice? Devuelve (columna, clave, índice).
async fn rastro_de_conversacion(pool: &PgPool) -> (bool, bool, bool) {
    sqlx::query_as(
        "SELECT EXISTS (SELECT 1 FROM information_schema.columns
                         WHERE table_schema = 'ia' AND table_name = 'ia_ejecuciones' AND column_name = 'conversacion_id'),
                EXISTS (SELECT 1 FROM pg_constraint WHERE conname = 'ia_ejecuciones_conversacion'),
                to_regclass('ia.ia_ejecuciones_por_conversacion') IS NOT NULL",
    )
    .fetch_one(pool)
    .await
    .unwrap()
}

/// La ia 0005 (`conversacion_id` era del chatbot): con una ejecución que la tiene se detiene a la vista sin cambiar nada y sin
/// dejar la tabla sin FORCE; vaciada a mano, pasa, quita la columna con su clave y su índice, y no se pierde ninguna fila.
#[tokio::test]
async fn una_ejecucion_con_conversacion_detiene_la_0005_y_vaciada_la_columna_sale() {
    en_base_aparte(|pool| async move {
        base_de_antes(&pool).await;
        let cargado = cargar(&pool, None).await;
        let e = cargado.empresa;
        bd::migrar(
            &pool,
            archivos_outbound::migraciones(),
            archivos_outbound::ESQUEMA,
        )
        .await
        .unwrap();
        bd::migrar(
            &pool,
            publicaciones_outbound::migraciones(),
            publicaciones_outbound::ESQUEMA,
        )
        .await
        .unwrap();
        migrar_hasta(&pool, ia_outbound::migraciones(), ia_outbound::ESQUEMA, 4)
            .await
            .unwrap();
        let antes = conteos(&pool, e).await;
        let con_conversacion = |pool: PgPool| async move {
            let mut tx = transaccion_de(&pool, e).await.unwrap();
            let n: i64 = sqlx::query_scalar(
                "SELECT count(*) FROM ia.ia_ejecuciones WHERE conversacion_id IS NOT NULL",
            )
            .fetch_one(&mut *tx)
            .await
            .unwrap();
            tx.rollback().await.unwrap();
            n
        };
        assert_eq!(
            con_conversacion(pool.clone()).await,
            1,
            "cargar deja una ejecución con conversación"
        );

        let error = migrar_ia_y_cerrar(&pool).await.unwrap_err();
        assert!(error.to_string().contains("con conversacion_id"), "{error}");
        assert_eq!(aplicadas(&pool, "ia").await, 4, "la 0005 no quedó aplicada");
        assert_eq!(
            rastro_de_conversacion(&pool).await,
            (true, true, true),
            "la columna sigue con su clave y su índice"
        );
        assert_eq!(
            con_conversacion(pool.clone()).await,
            1,
            "el dato sigue como estaba"
        );
        assert!(
            todas_forzadas(&pool).await,
            "la migración fallida dejó una tabla sin FORCE"
        );

        // Quien administra la base guarda el dato si sirve, lo vacía a mano y vuelve a arrancar.
        let mut tx = transaccion_de(&pool, e).await.unwrap();
        sqlx::query("UPDATE ia.ia_ejecuciones SET conversacion_id = NULL WHERE conversacion_id IS NOT NULL")
            .execute(&mut *tx)
            .await
            .unwrap();
        tx.commit().await.unwrap();
        bd::migrar(&pool, ia_outbound::migraciones(), ia_outbound::ESQUEMA)
            .await
            .unwrap();
        assert_eq!(aplicadas(&pool, "ia").await, 5);
        assert_eq!(
            rastro_de_conversacion(&pool).await,
            (false, false, false),
            "sin columna, clave ni índice"
        );
        assert_eq!(conteos(&pool, e).await, antes, "no se perdió ninguna fila");
        assert!(todas_forzadas(&pool).await, "la 0005 dejó una tabla sin FORCE");
    })
    .await;
}
