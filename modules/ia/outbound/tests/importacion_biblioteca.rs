//! El script `specs/012-agente-publicaciones/datos/importar-biblioteca.sh` contra PostgreSQL 18 de prueba (spec 012, T7):
//! exporta de unas tablas de mentira con la forma de `source_item` y `source_chunk` de n8n y carga en `ia.documentos` y
//! `ia.documento_fragmentos` como `crm_app`. Comprueba que es idempotente, que respeta el texto literal, la marca, el
//! estado y la seguridad por fila, y que los caminos que deben fallar fallan sin guardar nada.
//!
//! Necesita `TEST_DATABASE_URL` y `TEST_DATABASE_URL_MIGRACIONES`, y `psql` (o Docker, que lo trae); sin las URL se salta,
//! salvo con `EXIGIR_BD=1`. NUNCA toca la base real de n8n: las tablas de n8n son de mentira, en un esquema desechable.
#![allow(clippy::unwrap_used)]

mod comun;

use comun::{empresa, filas_vistas_por, marca, pool_migrado};
use ia_api::BibliotecaIa;
use ia_application::ServicioBiblioteca;
use ia_outbound::{EscrituraBibliotecaPg, LecturaBibliotecaPg};
use kernel::EmpresaId;
use plataforma::bd::{self, transaccion_de};
use sqlx::PgPool;
use std::path::PathBuf;
use std::process::Command;
use uuid::Uuid;

/// El cliente de PostgreSQL: `psql` si está instalado; si no, el de la imagen oficial con la red del anfitrión.
fn cliente_psql() -> String {
    let hay_psql = Command::new("psql").arg("--version").output().is_ok();
    if hay_psql {
        "psql".into()
    } else {
        "docker run --rm -i --network host postgres:18 psql".into()
    }
}

fn script() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../../specs/012-agente-publicaciones/datos/importar-biblioteca.sh")
}

/// Un documento importado: título, estado, marca, tema, enlace y origen.
type FilaDocumento = (
    String,
    String,
    Option<Uuid>,
    Option<String>,
    Option<String>,
    String,
);

/// Lo que dejó una corrida del script.
struct Corrida {
    codigo: Option<i32>,
    salida: String,
    error: String,
}

/// Corre el script como lo haría una persona, con las URL en variables de entorno.
fn correr(url_n8n: &str, url_app: &str, empresa: &str, marcas: &str, extra: &[&str]) -> Corrida {
    let mut orden = Command::new("bash");
    orden
        .arg(script())
        .arg(empresa)
        .args(extra)
        .env("URL_N8N", url_n8n)
        .env("URL_CRM_APP", url_app)
        .env("MARCAS_POR_CUENTA", marcas)
        .env("PSQL", cliente_psql());
    let r = orden.output().unwrap();
    Corrida {
        codigo: r.status.code(),
        salida: String::from_utf8_lossy(&r.stdout).into_owned(),
        error: String::from_utf8_lossy(&r.stderr).into_owned(),
    }
}

impl Corrida {
    /// El número que sigue a la línea `titulo` en la salida (cada cuenta sale bajo su título).
    fn numero(&self, titulo: &str) -> i64 {
        let mut lineas = self.salida.lines();
        let encontrada = lineas.find(|l| l.starts_with(titulo));
        assert!(encontrada.is_some(), "falta «{titulo}» en:\n{}", self.salida);
        lineas.next().unwrap().trim().parse().unwrap()
    }
}

/// Las URL de las dos bases de prueba, del entorno.
fn urls() -> (String, String) {
    (
        std::env::var("TEST_DATABASE_URL").unwrap(),
        std::env::var("TEST_DATABASE_URL_MIGRACIONES").unwrap(),
    )
}

/// Crea, como dueño, un esquema desechable con las tablas de n8n de mentira y devuelve su nombre y la URL que lo usa.
async fn n8n_falso(dueno: &PgPool, url_dueno: &str) -> (String, String) {
    let esquema = format!("n8n_falso_{}", &Uuid::new_v4().simple().to_string()[..10]);
    for sql in [
        format!("CREATE SCHEMA {esquema}"),
        format!(
            "CREATE TABLE {esquema}.source_item (id uuid PRIMARY KEY DEFAULT gen_random_uuid(), title text NOT NULL, theme text,
               media_url text, transcript_url text, status text NOT NULL DEFAULT 'PENDING', account_hint text,
               created_at timestamptz NOT NULL DEFAULT now())"
        ),
        format!(
            "CREATE TABLE {esquema}.source_chunk (id bigserial PRIMARY KEY, source_id uuid NOT NULL REFERENCES {esquema}.source_item (id),
               idx int NOT NULL, content text NOT NULL, UNIQUE (source_id, idx))"
        ),
        format!("CREATE TABLE {esquema}.known_published_source (brand text, source_id uuid)"),
    ] {
        sqlx::query(sqlx::AssertSqlSafe(sql)).execute(dueno).await.unwrap();
    }
    // La URL del dueño con el esquema falso como ruta de búsqueda: el script escribe `source_item` sin esquema, como en n8n.
    let url = format!("{url_dueno}?options=-c%20search_path%3D{esquema}");
    (esquema, url)
}

/// Un item de n8n con sus fragmentos; devuelve su id.
async fn item(
    dueno: &PgPool,
    esquema: &str,
    titulo: &str,
    estado: &str,
    cuenta: Option<&str>,
    fragmentos: &[&str],
) -> Uuid {
    let id: Uuid = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "INSERT INTO {esquema}.source_item (title, theme, media_url, status, account_hint)
         VALUES ($1, 'Liderazgo', 'https://ejemplo.pe/video', $2, $3) RETURNING id"
    )))
    .bind(titulo)
    .bind(estado)
    .bind(cuenta)
    .fetch_one(dueno)
    .await
    .unwrap();
    for (idx, texto) in fragmentos.iter().enumerate() {
        fragmento(dueno, esquema, id, i32::try_from(idx).unwrap(), texto).await;
    }
    id
}

async fn fragmento(dueno: &PgPool, esquema: &str, item: Uuid, idx: i32, texto: &str) {
    sqlx::query(sqlx::AssertSqlSafe(format!(
        "INSERT INTO {esquema}.source_chunk (source_id, idx, content) VALUES ($1, $2, $3)"
    )))
    .bind(item)
    .bind(idx)
    .bind(texto)
    .execute(dueno)
    .await
    .unwrap();
}

/// Cuántos documentos y fragmentos tiene la empresa, vistos como la propia empresa.
async fn conteo(pool: &PgPool, e: EmpresaId) -> (i64, i64) {
    (
        filas_vistas_por(pool, e, "documentos").await,
        filas_vistas_por(pool, e, "documento_fragmentos").await,
    )
}

#[tokio::test]
async fn el_script_importa_sin_duplicar_y_respeta_lo_que_trae_n8n() {
    let Some(pool) = pool_migrado().await else { return };
    let (url_app, url_dueno) = urls();
    let dueno = bd::conectar(&url_dueno, 2).await.unwrap();
    let (esquema, url_n8n) = n8n_falso(&dueno, &url_dueno).await;
    let (e, otra) = (empresa(&pool).await, empresa(&pool).await);
    let (marca_a, marca_b) = (marca(&pool, e).await, marca(&pool, e).await);
    let mapa = format!("cuenta_a={},cuenta_b={}", marca_a.valor(), marca_b.valor());

    // Tres fuentes con fragmentos y una sin ellos. Los textos traen comas, comillas, saltos de línea, acentos y una línea
    // que es justo el marcador de fin de datos de COPY.
    let literal = "Primera línea, con \"comillas\" y coma.\nSegunda línea con ñ y tildes: delegación.\n\\.\nÚltima línea.";
    let largo = "palabra ".repeat(3000);
    let a = item(
        &dueno,
        &esquema,
        "Clase de delegación",
        "INDEXED",
        Some("cuenta_a"),
        &[literal, "Otro pasaje sobre equipos."],
    )
    .await;
    let b = item(
        &dueno,
        &esquema,
        "Clase común",
        "INDEXED",
        None,
        &["Un pasaje común sobre ventas.", "   ", &largo],
    )
    .await;
    let c = item(
        &dueno,
        &esquema,
        "En proceso",
        "PENDING",
        None,
        &["Texto de una fuente pendiente."],
    )
    .await;
    item(&dueno, &esquema, "Sin transcripción", "NO_TRANSCRIPT", None, &[]).await;
    sqlx::query(sqlx::AssertSqlSafe(format!(
        "INSERT INTO {esquema}.known_published_source VALUES ('cuenta_a', '{a}'), ('cuenta_a', '{b}'), ('cuenta_sin_marca', '{c}')"
    )))
    .execute(&dueno)
    .await
    .unwrap();

    // Simular no guarda nada.
    let sim = correr(&url_n8n, &url_app, &e.valor().to_string(), &mapa, &["--simular"]);
    assert_eq!(sim.codigo, Some(0), "{}\n{}", sim.salida, sim.error);
    assert_eq!(sim.numero("Documentos nuevos:"), 3);
    assert_eq!(conteo(&pool, e).await, (0, 0), "la simulación guardó algo");

    // Primera corrida real: 3 documentos y 4 fragmentos; el vacío y el de más de 20000 caracteres se omiten y se cuentan.
    let r = correr(&url_n8n, &url_app, &e.valor().to_string(), &mapa, &[]);
    assert_eq!(r.codigo, Some(0), "{}\n{}", r.salida, r.error);
    assert_eq!(r.numero("Documentos nuevos:"), 3);
    assert_eq!(r.numero("Fragmentos nuevos:"), 4);
    assert_eq!(r.numero("Fragmentos omitidos"), 2);
    assert_eq!(
        r.numero("Fuentes marcadas como usadas por su marca:"),
        0,
        "sin --publicadas no se marca nada"
    );
    assert!(
        !r.salida.contains("postgres://") && !r.error.contains("solo-pruebas"),
        "el script imprimió una URL"
    );
    assert_eq!(conteo(&pool, e).await, (3, 4));

    // Estado, marca, tema, enlace y origen de cada documento; el texto llega literal.
    let mut tx = transaccion_de(&pool, e).await.unwrap();
    let docs: Vec<FilaDocumento> = sqlx::query_as(
        "SELECT titulo, estado, marca_id, tema, enlace, origen FROM ia.documentos ORDER BY titulo",
    )
    .fetch_all(&mut *tx)
    .await
    .unwrap();
    let texto: String = sqlx::query_scalar(
        "SELECT texto FROM ia.documento_fragmentos f JOIN ia.documentos d ON d.id = f.documento_id
         WHERE d.titulo = 'Clase de delegación' AND f.orden = 0",
    )
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(docs.len(), 3);
    assert_eq!((docs[0].0.as_str(), docs[0].1.as_str()), ("Clase común", "listo"));
    assert_eq!(docs[0].2, None, "sin cuenta es común");
    assert_eq!(
        (docs[1].0.as_str(), docs[1].1.as_str()),
        ("Clase de delegación", "listo")
    );
    assert_eq!(
        docs[1].2,
        Some(marca_a.valor()),
        "la cuenta mapeada va a su marca"
    );
    assert_eq!(docs[1].3.as_deref(), Some("Liderazgo"));
    assert_eq!(docs[1].4.as_deref(), Some("https://ejemplo.pe/video"));
    assert_eq!(docs[1].5, format!("n8n:{a}"));
    assert_eq!(
        (docs[2].0.as_str(), docs[2].1.as_str()),
        ("En proceso", "procesando")
    );
    assert_eq!(docs[2].5, format!("n8n:{c}"));
    assert_eq!(texto, literal, "el texto debe llegar idéntico");

    // La biblioteca importada se busca: el documento «listo» sí; el «procesando» no.
    let s = ServicioBiblioteca::nuevo(
        LecturaBibliotecaPg::nuevo(pool.clone()),
        EscrituraBibliotecaPg::nuevo(pool.clone()),
    );
    assert_eq!(
        s.buscar(e, Some(marca_a), "delegación", 5).await.unwrap().len(),
        1
    );
    assert!(s.buscar(e, None, "pendiente", 5).await.unwrap().is_empty());

    // Idempotente: repetirla no duplica nada.
    let otra_vez = correr(&url_n8n, &url_app, &e.valor().to_string(), &mapa, &[]);
    assert_eq!(
        otra_vez.codigo,
        Some(0),
        "{}\n{}",
        otra_vez.salida,
        otra_vez.error
    );
    assert_eq!(otra_vez.numero("Documentos nuevos:"), 0);
    assert_eq!(otra_vez.numero("Fragmentos nuevos:"), 0);
    assert_eq!(conteo(&pool, e).await, (3, 4));

    // Un fragmento nuevo en n8n entra solo; lo que ya estaba no se toca.
    fragmento(&dueno, &esquema, a, 2, "Un pasaje nuevo sobre confianza.").await;
    let nuevo = correr(&url_n8n, &url_app, &e.valor().to_string(), &mapa, &[]);
    assert_eq!(
        (
            nuevo.numero("Documentos nuevos:"),
            nuevo.numero("Fragmentos nuevos:")
        ),
        (0, 1)
    );
    assert_eq!(conteo(&pool, e).await, (3, 5));

    // Con --publicadas, cada fuente ya publicada deja de servir SOLO a la marca que la usó (cuenta_a → marca_a).
    assert_eq!(s.buscar(e, Some(marca_a), "equipos", 5).await.unwrap().len(), 1);
    assert_eq!(s.buscar(e, Some(marca_a), "ventas", 5).await.unwrap().len(), 1);
    assert_eq!(s.buscar(e, Some(marca_b), "ventas", 5).await.unwrap().len(), 1);
    let pub1 = correr(
        &url_n8n,
        &url_app,
        &e.valor().to_string(),
        &mapa,
        &["--publicadas"],
    );
    assert_eq!(pub1.codigo, Some(0), "{}\n{}", pub1.salida, pub1.error);
    assert_eq!(
        pub1.numero("Fuentes marcadas como usadas por su marca:"),
        2,
        "{}",
        pub1.salida
    );
    assert_eq!(
        pub1.numero("Usos omitidos"),
        1,
        "la cuenta sin marca no se puede anotar"
    );
    assert!(s.buscar(e, Some(marca_a), "equipos", 5).await.unwrap().is_empty());
    assert!(s.buscar(e, Some(marca_a), "ventas", 5).await.unwrap().is_empty());
    assert_eq!(
        s.buscar(e, Some(marca_b), "ventas", 5).await.unwrap().len(),
        1,
        "la otra marca sigue viendo la fuente común"
    );
    assert_eq!(filas_vistas_por(&pool, e, "documento_usos").await, 2);
    // Repetirlo no anota de nuevo.
    let pub2 = correr(
        &url_n8n,
        &url_app,
        &e.valor().to_string(),
        &mapa,
        &["--publicadas"],
    );
    assert_eq!(pub2.numero("Fuentes marcadas como usadas por su marca:"), 0);
    assert_eq!(filas_vistas_por(&pool, e, "documento_usos").await, 2);

    // Otra empresa no ve nada de lo importado (seguridad por fila).
    assert_eq!(conteo(&pool, otra).await, (0, 0));

    // La base de n8n quedó como estaba (solo se leyó).
    let items: i64 = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "SELECT count(*) FROM {esquema}.source_item"
    )))
    .fetch_one(&dueno)
    .await
    .unwrap();
    assert_eq!(items, 4);
    sqlx::query(sqlx::AssertSqlSafe(format!("DROP SCHEMA {esquema} CASCADE")))
        .execute(&dueno)
        .await
        .unwrap();
    dueno.close().await;
}

#[tokio::test]
async fn el_script_falla_sin_guardar_nada_si_algo_esta_mal() {
    let Some(pool) = pool_migrado().await else { return };
    let (url_app, url_dueno) = urls();
    let dueno = bd::conectar(&url_dueno, 2).await.unwrap();
    let (esquema, url_n8n) = n8n_falso(&dueno, &url_dueno).await;
    let (e, otra) = (empresa(&pool).await, empresa(&pool).await);
    let marca_ajena = marca(&pool, otra).await;
    item(
        &dueno,
        &esquema,
        "Clase",
        "INDEXED",
        Some("cuenta_a"),
        &["Un pasaje sobre equipos."],
    )
    .await;
    let id = e.valor().to_string();

    // Argumentos mal: una empresa que no es uuid, un mapa de marcas mal escrito, una opción desconocida, sin URL.
    assert_eq!(correr(&url_n8n, &url_app, "no-es-uuid", "", &[]).codigo, Some(2));
    assert_eq!(
        correr(&url_n8n, &url_app, &id, "cuenta_a=no-uuid", &[]).codigo,
        Some(2)
    );
    assert_eq!(
        correr(&url_n8n, &url_app, &id, "'; DROP TABLE x; --=1", &[]).codigo,
        Some(2),
        "el mapa se valida"
    );
    assert_eq!(
        correr(&url_n8n, &url_app, &id, "", &["--borrar-todo"]).codigo,
        Some(2)
    );
    assert_eq!(correr("", &url_app, &id, "", &[]).codigo, Some(2));

    // Una empresa que no existe: la seguridad por fila y la clave foránea lo impiden y no queda nada a medias.
    let inexistente = Uuid::new_v4().to_string();
    let r = correr(&url_n8n, &url_app, &inexistente, "", &[]);
    assert_ne!(
        r.codigo,
        Some(0),
        "importó a una empresa que no existe:\n{}",
        r.salida
    );
    // Una marca de otra empresa: la clave foránea compuesta lo rechaza y la transacción deshace los documentos.
    let r = correr(
        &url_n8n,
        &url_app,
        &id,
        &format!("cuenta_a={}", marca_ajena.valor()),
        &[],
    );
    assert_ne!(
        r.codigo,
        Some(0),
        "aceptó una marca de otra empresa:\n{}",
        r.salida
    );
    assert_eq!(
        conteo(&pool, e).await,
        (0, 0),
        "quedó algo guardado tras un fallo"
    );
    assert_eq!(conteo(&pool, otra).await, (0, 0));

    // Una base de n8n inalcanzable también corta, sin guardar nada.
    let r = correr("postgres://nadie@127.0.0.1:1/x", &url_app, &id, "", &[]);
    assert_ne!(r.codigo, Some(0));
    assert_eq!(conteo(&pool, e).await, (0, 0));
    sqlx::query(sqlx::AssertSqlSafe(format!("DROP SCHEMA {esquema} CASCADE")))
        .execute(&dueno)
        .await
        .unwrap();
    dueno.close().await;
}
