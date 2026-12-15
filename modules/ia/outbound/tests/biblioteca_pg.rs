//! La biblioteca contra PostgreSQL 18 de prueba (spec 012, T7): búsqueda en español (plural y singular), orden por
//! relevancia, filtro por marca, fragmentos ya usados, estado del documento, aislamiento por empresa (regla I-001),
//! privilegios mínimos y restricciones de la migración 0002.
//!
//! Necesita `TEST_DATABASE_URL` y `TEST_DATABASE_URL_MIGRACIONES`; sin ellas se salta, salvo con `EXIGIR_BD=1`.
#![allow(clippy::unwrap_used)]

mod comun;

use comun::{empresa, es_codigo, filas_vistas_por, marca, pool_migrado};
use ia_api::{BibliotecaIa, FragmentoEncontrado};
use ia_application::ServicioBiblioteca;
use ia_outbound::{EscrituraBibliotecaPg, LecturaBibliotecaPg};
use kernel::{EmpresaId, MarcaId};
use plataforma::bd::transaccion_de;
use sqlx::PgPool;
use uuid::Uuid;

/// El servicio real: el caso de uso con los dos adaptadores de PostgreSQL, como lo conecta `apps/api`.
fn servicio(pool: &PgPool) -> ServicioBiblioteca<LecturaBibliotecaPg, EscrituraBibliotecaPg> {
    ServicioBiblioteca::nuevo(
        LecturaBibliotecaPg::nuevo(pool.clone()),
        EscrituraBibliotecaPg::nuevo(pool.clone()),
    )
}

/// Guarda un documento (con `estado`) y sus fragmentos, uno por texto y con `orden` desde 0. Devuelve el id.
async fn documento(
    pool: &PgPool,
    empresa: EmpresaId,
    marca: Option<MarcaId>,
    titulo: &str,
    estado: &str,
    fragmentos: &[&str],
) -> Uuid {
    let mut tx = transaccion_de(pool, empresa).await.unwrap();
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO ia.documentos (empresa_id, marca_id, titulo, origen, estado)
         VALUES ($1, $2, $3, $4, $5) RETURNING id",
    )
    .bind(empresa.valor())
    .bind(marca.map(MarcaId::valor))
    .bind(titulo)
    .bind(format!("prueba:{}", Uuid::new_v4()))
    .bind(estado)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    for (orden, texto) in fragmentos.iter().enumerate() {
        sqlx::query(
            "INSERT INTO ia.documento_fragmentos (empresa_id, documento_id, orden, texto) VALUES ($1, $2, $3, $4)",
        )
        .bind(empresa.valor())
        .bind(id)
        .bind(i32::try_from(orden).unwrap())
        .bind(*texto)
        .execute(&mut *tx)
        .await
        .unwrap();
    }
    tx.commit().await.unwrap();
    id
}

/// Los títulos de lo encontrado, en el orden devuelto.
fn titulos(r: &[FragmentoEncontrado]) -> Vec<&str> {
    r.iter().map(|f| f.titulo.as_str()).collect()
}

#[tokio::test]
async fn busca_en_espanol_y_une_plural_y_singular() {
    let Some(pool) = pool_migrado().await else { return };
    let e = empresa(&pool).await;
    let s = servicio(&pool);
    let doc = documento(
        &pool,
        e,
        None,
        "Delegación",
        "listo",
        &[
            "Los líderes que delegan bien confían en sus equipos.",
            "Un presupuesto mensual ordena las finanzas.",
        ],
    )
    .await;

    // Singular en la consulta, plural en el texto; infinitivo contra conjugado.
    let r = s.buscar(e, None, "equipo", 5).await.unwrap();
    assert_eq!(r.len(), 1, "equipo debe encontrar equipos");
    assert_eq!((r[0].documento, r[0].orden), (doc, 0));
    assert_eq!(r[0].titulo, "Delegación");
    assert_eq!(
        r[0].texto, "Los líderes que delegan bien confían en sus equipos.",
        "texto literal"
    );
    assert_eq!(
        s.buscar(e, None, "delegar", 5).await.unwrap().len(),
        1,
        "delegar encuentra delegan"
    );
    // Plural en la consulta, singular en el texto.
    assert_eq!(s.buscar(e, None, "presupuestos", 5).await.unwrap().len(), 1);
    // Una palabra que no está no encuentra nada; las vacías del idioma tampoco (consulta sin lexemas: sin error).
    assert!(s.buscar(e, None, "astronomía", 5).await.unwrap().is_empty());
    assert!(s.buscar(e, None, "el de la los", 5).await.unwrap().is_empty());
    // Con la sintaxis de búsqueda web: las palabras se unen con Y, y `or` y `-` valen.
    assert!(
        s.buscar(e, None, "equipo presupuesto", 5)
            .await
            .unwrap()
            .is_empty(),
        "Y exige ambas"
    );
    assert_eq!(
        s.buscar(e, None, "equipo or presupuesto", 5).await.unwrap().len(),
        2
    );
    assert_eq!(s.buscar(e, None, "equipo -delegar", 5).await.unwrap().len(), 0);
}

#[tokio::test]
async fn el_mas_relevante_va_primero_y_el_limite_corta() {
    let Some(pool) = pool_migrado().await else { return };
    let e = empresa(&pool).await;
    let s = servicio(&pool);
    // Insertado a propósito en orden inverso a la relevancia: la mención única y larga, y al final la que más repite.
    documento(
        &pool,
        e,
        None,
        "Una mención",
        "listo",
        &["Hablamos de muchas cosas en la clase, entre ellas la delegación, y luego pasamos a otros temas sin relación."],
    )
    .await;
    documento(
        &pool,
        e,
        None,
        "Dos menciones",
        "listo",
        &["Delegar poco y mal, siempre a medias: delegar."],
    )
    .await;
    documento(
        &pool,
        e,
        None,
        "Tres menciones",
        "listo",
        &["Delegar, delegar y delegar."],
    )
    .await;

    let r = s.buscar(e, None, "delegar", 10).await.unwrap();
    assert_eq!(titulos(&r), ["Tres menciones", "Dos menciones", "Una mención"]);
    let dos = s.buscar(e, None, "delegar", 2).await.unwrap();
    assert_eq!(
        titulos(&dos),
        ["Tres menciones", "Dos menciones"],
        "el límite corta por abajo"
    );
    assert_eq!(
        s.buscar(e, None, "delegar", 0).await.unwrap().len(),
        1,
        "límite 0 pasa a 1"
    );
}

#[tokio::test]
async fn con_marca_salen_primero_los_de_la_marca_luego_los_comunes_y_nunca_los_de_otra() {
    let Some(pool) = pool_migrado().await else { return };
    let e = empresa(&pool).await;
    let s = servicio(&pool);
    let (m1, m2) = (marca(&pool, e).await, marca(&pool, e).await);
    // El común y el de la otra marca son MÁS relevantes que el de la marca: aun así la marca pedida va primero.
    documento(
        &pool,
        e,
        Some(m1),
        "De la marca uno",
        "listo",
        &["La mención de delegar aparece una vez, entre otras cosas."],
    )
    .await;
    documento(&pool, e, None, "Común", "listo", &["Delegar, delegar, delegar."]).await;
    documento(
        &pool,
        e,
        Some(m2),
        "De la marca dos",
        "listo",
        &["Delegar, delegar, delegar y delegar."],
    )
    .await;

    let con_m1 = s.buscar(e, Some(m1), "delegar", 10).await.unwrap();
    assert_eq!(titulos(&con_m1), ["De la marca uno", "Común"]);
    let con_m2 = s.buscar(e, Some(m2), "delegar", 10).await.unwrap();
    assert_eq!(titulos(&con_m2), ["De la marca dos", "Común"]);
    let sin_marca = s.buscar(e, None, "delegar", 10).await.unwrap();
    assert_eq!(sin_marca.len(), 3, "sin marca pedida entran todos");
    assert_eq!(sin_marca[0].titulo, "De la marca dos", "y manda la relevancia");
}

#[tokio::test]
async fn un_fragmento_usado_no_vuelve_y_los_demas_del_documento_si() {
    let Some(pool) = pool_migrado().await else { return };
    let e = empresa(&pool).await;
    let s = servicio(&pool);
    let doc = documento(
        &pool,
        e,
        None,
        "Liderazgo",
        "listo",
        &[
            "El liderazgo se entrena cada día.",
            "Otro pasaje sobre liderazgo y confianza.",
        ],
    )
    .await;
    assert_eq!(s.buscar(e, None, "liderazgo", 10).await.unwrap().len(), 2);

    s.marcar_usado(e, doc, 0).await.unwrap();
    let r = s.buscar(e, None, "liderazgo", 10).await.unwrap();
    assert_eq!(
        r.iter().map(|f| f.orden).collect::<Vec<_>>(),
        [1],
        "solo queda el no usado"
    );

    // Repetirlo no cambia la hora ni da error; marcar uno que no existe tampoco.
    let hora = |pool: PgPool| async move {
        let mut tx = transaccion_de(&pool, e).await.unwrap();
        let h: Option<time::OffsetDateTime> =
            sqlx::query_scalar("SELECT usado_en FROM ia.documento_fragmentos WHERE orden = 0")
                .fetch_one(&mut *tx)
                .await
                .unwrap();
        h
    };
    let antes = hora(pool.clone()).await;
    assert!(antes.is_some());
    s.marcar_usado(e, doc, 0).await.unwrap();
    s.marcar_usado(e, doc, 99).await.unwrap();
    s.marcar_usado(e, Uuid::new_v4(), 0).await.unwrap();
    assert_eq!(hora(pool.clone()).await, antes, "se conserva la primera hora");
    assert_eq!(s.buscar(e, None, "liderazgo", 10).await.unwrap().len(), 1);
}

#[tokio::test]
async fn solo_los_documentos_listos_se_buscan() {
    let Some(pool) = pool_migrado().await else { return };
    let e = empresa(&pool).await;
    let s = servicio(&pool);
    documento(
        &pool,
        e,
        None,
        "Procesando",
        "procesando",
        &["Texto sobre estrategia de ventas."],
    )
    .await;
    documento(
        &pool,
        e,
        None,
        "Fallido",
        "fallido",
        &["Texto sobre estrategia de ventas."],
    )
    .await;
    assert!(s.buscar(e, None, "estrategia", 10).await.unwrap().is_empty());
    documento(
        &pool,
        e,
        None,
        "Listo",
        "listo",
        &["Texto sobre estrategia de ventas."],
    )
    .await;
    assert_eq!(
        titulos(&s.buscar(e, None, "estrategia", 10).await.unwrap()),
        ["Listo"]
    );
}

/// El aislamiento lo hace la política `por_empresa`, no el código: la búsqueda del adaptador filtra por empresa, pero estas
/// consultas directas no filtran por nada. Si la política se rompe (por ejemplo, `USING (true)`), esta prueba debe fallar
/// (regla I-001).
#[tokio::test]
async fn la_seguridad_por_fila_aisla_cada_empresa_sin_ayuda_del_codigo() {
    let Some(pool) = pool_migrado().await else { return };
    let (a, b) = (empresa(&pool).await, empresa(&pool).await);
    let s = servicio(&pool);
    let doc = documento(
        &pool,
        a,
        None,
        "Solo de A",
        "listo",
        &["Contenido reservado sobre delegación."],
    )
    .await;

    // B no ve nada de A: ni con la búsqueda, ni contando filas sin filtro, ni leyendo el documento por su id.
    assert!(s.buscar(b, None, "delegación", 10).await.unwrap().is_empty());
    assert_eq!(
        filas_vistas_por(&pool, b, "documentos").await,
        0,
        "B ve documentos de A"
    );
    assert_eq!(
        filas_vistas_por(&pool, b, "documento_fragmentos").await,
        0,
        "B ve fragmentos de A"
    );
    assert_eq!(filas_vistas_por(&pool, a, "documentos").await, 1);
    // Sin empresa fijada tampoco se ve nada.
    let sin_empresa: i64 = sqlx::query_scalar("SELECT count(*) FROM ia.documento_fragmentos")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(sin_empresa, 0, "sin empresa fijada se ven filas");
    // B no puede marcar como usado un fragmento de A (ni siquiera lo ve)...
    s.marcar_usado(b, doc, 0).await.unwrap();
    assert_eq!(
        s.buscar(a, None, "delegación", 10).await.unwrap().len(),
        1,
        "A lo sigue encontrando"
    );
    // ...ni escribir un documento o un fragmento a nombre de A (WITH CHECK).
    let mut tx = transaccion_de(&pool, b).await.unwrap();
    let doc_de_a =
        sqlx::query("INSERT INTO ia.documentos (empresa_id, titulo, origen) VALUES ($1, 'x', 'x')")
            .bind(a.valor())
            .execute(&mut *tx)
            .await
            .unwrap_err();
    assert!(
        es_codigo(&doc_de_a, "42501"),
        "B escribió un documento de A: {doc_de_a}"
    );
    drop(tx);
    let mut tx = transaccion_de(&pool, b).await.unwrap();
    let frag_de_a = sqlx::query(
        "INSERT INTO ia.documento_fragmentos (empresa_id, documento_id, orden, texto) VALUES ($1, $2, 5, 'x')",
    )
    .bind(a.valor())
    .bind(doc)
    .execute(&mut *tx)
    .await
    .unwrap_err();
    assert!(
        es_codigo(&frag_de_a, "42501"),
        "B escribió un fragmento de A: {frag_de_a}"
    );
}

#[tokio::test]
async fn la_app_solo_tiene_los_privilegios_minimos() {
    let Some(pool) = pool_migrado().await else { return };
    let e = empresa(&pool).await;
    let doc = documento(
        &pool,
        e,
        None,
        "Intocable",
        "procesando",
        &["Texto intocable de la clase."],
    )
    .await;

    // Cambiar el estado del documento y marcar un fragmento usado sí se puede.
    let mut tx = transaccion_de(&pool, e).await.unwrap();
    sqlx::query("UPDATE ia.documentos SET estado = 'listo' WHERE id = $1")
        .bind(doc)
        .execute(&mut *tx)
        .await
        .unwrap();
    sqlx::query("UPDATE ia.documento_fragmentos SET usado_en = now() WHERE documento_id = $1")
        .bind(doc)
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();

    // Todo lo demás no: el título, el origen, la marca, el texto, la columna calculada, ni borrar ni vaciar.
    for sql in [
        "UPDATE ia.documentos SET titulo = 'otro'",
        "UPDATE ia.documentos SET origen = 'otro'",
        "UPDATE ia.documentos SET marca_id = NULL",
        "UPDATE ia.documentos SET empresa_id = empresa_id",
        "UPDATE ia.documento_fragmentos SET texto = 'otro'",
        "UPDATE ia.documento_fragmentos SET orden = 9",
        "DELETE FROM ia.documentos",
        "DELETE FROM ia.documento_fragmentos",
        "TRUNCATE ia.documento_fragmentos",
    ] {
        let mut tx = transaccion_de(&pool, e).await.unwrap();
        let err = sqlx::query(sqlx::AssertSqlSafe(sql.to_owned()))
            .execute(&mut *tx)
            .await
            .unwrap_err();
        assert!(es_codigo(&err, "42501"), "{sql}: {err}");
    }
    // La columna calculada ni siquiera la acepta el SQL, con o sin permiso.
    let mut tx = transaccion_de(&pool, e).await.unwrap();
    let err = sqlx::query("UPDATE ia.documento_fragmentos SET busqueda = to_tsvector('spanish', 'otro')")
        .execute(&mut *tx)
        .await
        .unwrap_err();
    assert!(es_codigo(&err, "428C9"), "columna calculada: {err}");
    assert_eq!(filas_vistas_por(&pool, e, "documento_fragmentos").await, 1);
}

#[tokio::test]
async fn la_base_rechaza_lo_que_el_diseno_prohibe() {
    let Some(pool) = pool_migrado().await else { return };
    let (a, b) = (empresa(&pool).await, empresa(&pool).await);
    let m_de_b = marca(&pool, b).await;
    let doc = documento(&pool, a, None, "Base", "listo", &["Un fragmento."]).await;

    /// Intenta una sentencia con un parámetro de texto en la empresa `e` y devuelve su error.
    async fn falla(pool: &PgPool, e: EmpresaId, sql: &str, extra: Option<Uuid>) -> sqlx::Error {
        let mut tx = transaccion_de(pool, e).await.unwrap();
        sqlx::query(sqlx::AssertSqlSafe(sql.to_owned()))
            .bind(e.valor())
            .bind(extra)
            .execute(&mut *tx)
            .await
            .unwrap_err()
    }
    let doc_sql = |columnas: &str, valores: &str| {
        format!("INSERT INTO ia.documentos (empresa_id, {columnas}) VALUES ($1, {valores})")
    };

    // Estado fuera de la lista, título vacío, origen vacío.
    let e = falla(
        &pool,
        a,
        &doc_sql("titulo, origen, estado", "'t', 'o1', 'borrado'"),
        None,
    )
    .await;
    assert!(es_codigo(&e, "23514"), "estado: {e}");
    let e = falla(&pool, a, &doc_sql("titulo, origen", "'   ', 'o2'"), None).await;
    assert!(es_codigo(&e, "23514"), "título vacío: {e}");
    let e = falla(&pool, a, &doc_sql("titulo, origen", "'t', ''"), None).await;
    assert!(es_codigo(&e, "23514"), "origen vacío: {e}");
    // El mismo origen dos veces en la empresa (importar sin duplicar).
    let ok = doc_sql("titulo, origen", "'t', 'n8n:1'");
    let mut tx = transaccion_de(&pool, a).await.unwrap();
    sqlx::query(sqlx::AssertSqlSafe(ok.clone()))
        .bind(a.valor())
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let e = falla(&pool, a, &ok, None).await;
    assert!(es_codigo(&e, "23505"), "origen repetido: {e}");
    // Una marca de otra empresa no se puede poner a un documento.
    let e = falla(
        &pool,
        a,
        &doc_sql("titulo, origen, marca_id", "'t', 'o3', $2"),
        Some(m_de_b.valor()),
    )
    .await;
    assert!(es_codigo(&e, "23503"), "marca de otra empresa: {e}");

    // Fragmentos: orden repetido, orden negativo, texto vacío, documento que no existe, y la columna calculada no se escribe.
    let frag = |orden: &str, texto: &str| {
        format!(
            "INSERT INTO ia.documento_fragmentos (empresa_id, documento_id, orden, texto) VALUES ($1, $2, {orden}, '{texto}')"
        )
    };
    let e = falla(&pool, a, &frag("0", "otro"), Some(doc)).await;
    assert!(es_codigo(&e, "23505"), "orden repetido: {e}");
    let e = falla(&pool, a, &frag("-1", "otro"), Some(doc)).await;
    assert!(es_codigo(&e, "23514"), "orden negativo: {e}");
    let e = falla(&pool, a, &frag("7", "  "), Some(doc)).await;
    assert!(es_codigo(&e, "23514"), "texto vacío: {e}");
    let e = falla(&pool, a, &frag("7", "x"), Some(Uuid::new_v4())).await;
    assert!(es_codigo(&e, "23503"), "documento inexistente: {e}");
    let e = falla(
        &pool,
        a,
        "INSERT INTO ia.documento_fragmentos (empresa_id, documento_id, orden, texto, busqueda)
         VALUES ($1, $2, 8, 'x', to_tsvector('spanish', 'otra cosa'))",
        Some(doc),
    )
    .await;
    assert!(es_codigo(&e, "428C9"), "la columna calculada no se escribe: {e}");
}

#[tokio::test]
async fn las_dos_tablas_nuevas_tienen_la_seguridad_por_fila_activa_y_forzada() {
    let Some(pool) = pool_migrado().await else { return };
    let filas: Vec<(String, bool, bool)> = sqlx::query_as(
        "SELECT c.relname::text, c.relrowsecurity, c.relforcerowsecurity
         FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace
         WHERE n.nspname = 'ia' AND c.relname IN ('documentos', 'documento_fragmentos') ORDER BY 1",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(filas.len(), 2);
    for (tabla, activa, forzada) in filas {
        assert!(
            activa && forzada,
            "{tabla}: RLS activa={activa} forzada={forzada}"
        );
    }
}
