//! El módulo de archivos de punta a punta contra PostgreSQL 18 de prueba y una carpeta temporal en disco: guardar sin
//! duplicar (también a la vez), leer, aislar por empresa con seguridad por fila y privilegios mínimos (spec 012, T2).
//!
//! Necesita `TEST_DATABASE_URL` (crm_app) y `TEST_DATABASE_URL_MIGRACIONES` (dueño de las tablas); sin ellas se salta, salvo
//! con `EXIGIR_BD=1` (lo pone `scripts/verificar.sh`), que la hace fallar. Base desechable: `scripts/bd-prueba.sh`.
#![allow(clippy::unwrap_used)]

use archivos_api::{ErrorGuardarArchivo, GuardarArchivo, LeerArchivo};
use archivos_application::{ServicioComandosArchivos, ServicioConsultasArchivos};
use archivos_outbound::{AlmacenEnDisco, EscrituraArchivosPg, LecturaArchivosPg};
use kernel::EmpresaId;
use plataforma::bd::{self, transaccion_de};
use sqlx::PgPool;
use std::num::NonZeroU64;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use uuid::Uuid;

/// SHA-256 de «abc», del vector de prueba de FIPS 180-4: comprueba que `sha256` de PostgreSQL da la huella correcta.
const SHA256_ABC: &str = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
const PNG: &str = "image/png";
const TOPE: u64 = 1_000_000;

type Comandos = ServicioComandosArchivos<EscrituraArchivosPg, EscrituraArchivosPg, AlmacenEnDisco>;
type Consultas = ServicioConsultasArchivos<LecturaArchivosPg, AlmacenEnDisco>;

/// Una carpeta nueva para la prueba, que se borra al terminar (también si la prueba falla).
struct Carpeta(PathBuf);

impl Carpeta {
    fn nueva() -> Self {
        Self(Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("archivos-bd-{}", Uuid::new_v4())))
    }
}

impl Drop for Carpeta {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// El pool de `crm_app` ya migrado por el dueño (empresas y luego archivos); `None` si no hay base y no se exige.
async fn pool_migrado() -> Option<PgPool> {
    let (Ok(url), Ok(url_dueno)) = (
        std::env::var("TEST_DATABASE_URL"),
        std::env::var("TEST_DATABASE_URL_MIGRACIONES"),
    ) else {
        assert!(
            std::env::var("EXIGIR_BD").is_err(),
            "faltan las URL de la base de prueba y EXIGIR_BD=1 las exige"
        );
        eprintln!("sin TEST_DATABASE_URL y TEST_DATABASE_URL_MIGRACIONES: se salta la prueba de integración");
        return None;
    };
    let dueno = bd::conectar_para_migrar(&url_dueno).await.unwrap();
    bd::migrar(
        &dueno,
        empresas_outbound::migraciones(),
        empresas_outbound::ESQUEMA,
    )
    .await
    .unwrap();
    bd::migrar(
        &dueno,
        usuarios_outbound::migraciones(),
        usuarios_outbound::ESQUEMA,
    )
    .await
    .unwrap();
    bd::migrar(
        &dueno,
        archivos_outbound::migraciones(),
        archivos_outbound::ESQUEMA,
    )
    .await
    .unwrap();
    dueno.close().await;
    Some(bd::conectar(&url, 8).await.unwrap())
}

/// Crea una empresa directamente (crm_app puede insertar) y devuelve su id.
async fn empresa(pool: &PgPool) -> EmpresaId {
    let slug = format!("arch-{}", &Uuid::new_v4().simple().to_string()[..12]);
    let id: Uuid =
        sqlx::query_scalar("INSERT INTO empresas.empresas (nombre, slug) VALUES ('Prueba', $1) RETURNING id")
            .bind(slug)
            .fetch_one(pool)
            .await
            .unwrap();
    EmpresaId::desde(id)
}

/// Los dos servicios armados con las piezas reales: PostgreSQL y el disco en `carpeta`.
fn servicios(pool: &PgPool, carpeta: &Carpeta, tope: u64) -> (Comandos, Consultas) {
    let escritura = EscrituraArchivosPg::nuevo(pool.clone());
    let almacen = AlmacenEnDisco::nuevo(&carpeta.0);
    (
        ServicioComandosArchivos::nuevo(
            escritura.clone(),
            escritura,
            almacen.clone(),
            NonZeroU64::new(tope).unwrap(),
        ),
        ServicioConsultasArchivos::nuevo(LecturaArchivosPg::nuevo(pool.clone()), almacen),
    )
}

/// Cuántos registros ve la empresa (con la seguridad por fila aplicada, sin ningún filtro propio).
async fn registros_vistos_por(pool: &PgPool, empresa: EmpresaId) -> i64 {
    let mut tx = transaccion_de(pool, empresa).await.unwrap();
    let n = sqlx::query_scalar("SELECT count(*) FROM archivos.archivos")
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    n
}

/// Los nombres de lo que hay dentro de la carpeta de una empresa en el disco, en orden.
fn en_disco(carpeta: &Carpeta, empresa: EmpresaId) -> Vec<String> {
    let mut n: Vec<String> = std::fs::read_dir(carpeta.0.join(empresa.to_string()))
        .map(|d| d.map(|e| e.unwrap().file_name().into_string().unwrap()).collect())
        .unwrap_or_default();
    n.sort();
    n
}

#[tokio::test]
async fn guarda_con_la_huella_sha256_de_postgresql_y_lo_lee_de_vuelta() {
    let Some(pool) = pool_migrado().await else { return };
    let carpeta = Carpeta::nueva();
    let empresa = empresa(&pool).await;
    let (comandos, consultas) = servicios(&pool, &carpeta, TOPE);
    // Quien sube es una persona que existe: `subido_por` es una clave foránea a `usuarios.usuarios`.
    let quien: Uuid = sqlx::query_scalar(
        "INSERT INTO usuarios.usuarios (email, nombre) VALUES ($1, 'Persona de prueba') RETURNING id",
    )
    .bind(format!("sube-{}@prueba.test", Uuid::new_v4().simple()))
    .fetch_one(&pool)
    .await
    .unwrap();
    let id = comandos
        .guardar(empresa, b"abc".to_vec(), PNG, Some(quien))
        .await
        .unwrap();

    let mut tx = transaccion_de(&pool, empresa).await.unwrap();
    let (huella, ruta, tipo, bytes, subido_por): (String, String, String, i64, Option<Uuid>) =
        sqlx::query_as(
            "SELECT huella, ruta, tipo_mime, bytes, subido_por FROM archivos.archivos WHERE id = $1",
        )
        .bind(id.valor())
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(huella, SHA256_ABC);
    assert_eq!(ruta, format!("{empresa}/{SHA256_ABC}"));
    assert_eq!((tipo.as_str(), bytes, subido_por), (PNG, 3, Some(quien)));
    assert_eq!(std::fs::read(carpeta.0.join(&ruta)).unwrap(), b"abc");

    let leido = consultas.leer(empresa, id).await.unwrap().unwrap();
    assert_eq!((leido.bytes, leido.tipo_mime.as_str()), (b"abc".to_vec(), PNG));
}

#[tokio::test]
async fn guardar_lo_mismo_dos_veces_deja_un_solo_registro_y_un_solo_archivo() {
    let Some(pool) = pool_migrado().await else { return };
    let carpeta = Carpeta::nueva();
    let empresa = empresa(&pool).await;
    let (comandos, _) = servicios(&pool, &carpeta, TOPE);
    let a = comandos
        .guardar_con_detalle(empresa, b"repetido", PNG, None)
        .await
        .unwrap();
    let b = comandos
        .guardar_con_detalle(empresa, b"repetido", PNG, None)
        .await
        .unwrap();
    assert_eq!((a.nuevo, b.nuevo, a.id), (true, false, b.id));
    assert_eq!(registros_vistos_por(&pool, empresa).await, 1);
    assert_eq!(
        en_disco(&carpeta, empresa).len(),
        1,
        "un solo archivo y ningún temporal"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn ocho_pedidos_a_la_vez_del_mismo_contenido_dejan_un_solo_registro() {
    let Some(pool) = pool_migrado().await else { return };
    let carpeta = Carpeta::nueva();
    let empresa = empresa(&pool).await;
    let comandos = Arc::new(servicios(&pool, &carpeta, TOPE).0);
    let tareas: Vec<_> = (0..8)
        .map(|_| {
            let c = comandos.clone();
            tokio::spawn(async move { c.guardar(empresa, b"a la vez".to_vec(), PNG, None).await })
        })
        .collect();
    let mut ids = Vec::new();
    for t in tareas {
        ids.push(t.await.unwrap().unwrap());
    }
    assert!(
        ids.iter().all(|i| *i == ids[0]),
        "todos reciben el mismo id: {ids:?}"
    );
    assert_eq!(registros_vistos_por(&pool, empresa).await, 1);
    assert_eq!(en_disco(&carpeta, empresa).len(), 1);
}

#[tokio::test]
async fn el_mismo_contenido_en_otra_empresa_es_otro_archivo() {
    let Some(pool) = pool_migrado().await else { return };
    let carpeta = Carpeta::nueva();
    let (a, b) = (empresa(&pool).await, empresa(&pool).await);
    let (comandos, _) = servicios(&pool, &carpeta, TOPE);
    let ia = comandos
        .guardar(a, b"compartido".to_vec(), PNG, None)
        .await
        .unwrap();
    let ib = comandos
        .guardar(b, b"compartido".to_vec(), PNG, None)
        .await
        .unwrap();
    assert_ne!(ia, ib);
    assert_eq!(
        (
            registros_vistos_por(&pool, a).await,
            registros_vistos_por(&pool, b).await
        ),
        (1, 1)
    );
    assert_eq!((en_disco(&carpeta, a).len(), en_disco(&carpeta, b).len()), (1, 1));
}

#[tokio::test]
async fn un_tipo_no_permitido_o_un_archivo_vacio_o_enorme_no_deja_nada() {
    let Some(pool) = pool_migrado().await else { return };
    let carpeta = Carpeta::nueva();
    let empresa = empresa(&pool).await;
    let (comandos, _) = servicios(&pool, &carpeta, 10);
    for (bytes, tipo) in [
        (b"x".to_vec(), "image/gif"),
        (b"x".to_vec(), "application/pdf"),
        (Vec::new(), PNG),
        (vec![1; 11], PNG),
    ] {
        let e = comandos.guardar(empresa, bytes, tipo, None).await.unwrap_err();
        assert!(matches!(e, ErrorGuardarArchivo::Invalido(_)), "{tipo}: {e:?}");
    }
    assert_eq!(registros_vistos_por(&pool, empresa).await, 0);
    assert!(en_disco(&carpeta, empresa).is_empty());
}

#[tokio::test]
async fn una_empresa_que_no_existe_se_dice() {
    let Some(pool) = pool_migrado().await else { return };
    let carpeta = Carpeta::nueva();
    let (comandos, _) = servicios(&pool, &carpeta, TOPE);
    let fantasma = EmpresaId::desde(Uuid::new_v4());
    let e = comandos
        .guardar(fantasma, b"x".to_vec(), PNG, None)
        .await
        .unwrap_err();
    assert_eq!(e, ErrorGuardarArchivo::EmpresaNoExiste);
    assert!(
        en_disco(&carpeta, fantasma).is_empty(),
        "los bytes del intento se quitaron del disco"
    );
}

#[tokio::test]
async fn leer_el_archivo_de_otra_empresa_o_inexistente_da_nada() {
    let Some(pool) = pool_migrado().await else { return };
    let carpeta = Carpeta::nueva();
    let (a, b) = (empresa(&pool).await, empresa(&pool).await);
    let (comandos, consultas) = servicios(&pool, &carpeta, TOPE);
    let id = comandos.guardar(a, b"privado".to_vec(), PNG, None).await.unwrap();
    assert!(consultas.leer(a, id).await.unwrap().is_some());
    assert_eq!(consultas.leer(b, id).await.unwrap(), None, "de otra empresa");
    let otro = archivos_api::ArchivoId::desde(Uuid::new_v4());
    assert_eq!(consultas.leer(a, otro).await.unwrap(), None, "inexistente");
}

/// El aislamiento lo hace la política `por_empresa`, no el código: estas consultas no filtran por empresa. Si la política
/// se rompe (por ejemplo, `USING (true)`), esta prueba debe fallar (regla I-001).
#[tokio::test]
async fn la_seguridad_por_fila_aisla_cada_empresa_sin_ayuda_del_codigo() {
    let Some(pool) = pool_migrado().await else { return };
    let carpeta = Carpeta::nueva();
    let (a, b) = (empresa(&pool).await, empresa(&pool).await);
    let (comandos, _) = servicios(&pool, &carpeta, TOPE);
    comandos
        .guardar(a, b"solo de a".to_vec(), PNG, None)
        .await
        .unwrap();

    // La empresa B no ve nada de A, sin ningún filtro en la consulta.
    assert_eq!(registros_vistos_por(&pool, b).await, 0, "B ve filas de A");
    // Sin empresa fijada no se ve nada.
    let sin_empresa: i64 = sqlx::query_scalar("SELECT count(*) FROM archivos.archivos")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(sin_empresa, 0, "sin empresa fijada se ven filas");
    // B no puede escribir una fila a nombre de A (WITH CHECK).
    let mut tx = transaccion_de(&pool, b).await.unwrap();
    let escribir_a_nombre_de_a = sqlx::query(
        "INSERT INTO archivos.archivos (empresa_id, ruta, tipo_mime, bytes, huella) VALUES ($1, 'x', 'image/png', 1, $2)",
    )
    .bind(a.valor())
    .bind("0".repeat(64))
    .execute(&mut *tx)
    .await;
    assert!(escribir_a_nombre_de_a.is_err(), "B escribió una fila de A");
    drop(tx);
    // Y A sigue viendo la suya.
    assert_eq!(registros_vistos_por(&pool, a).await, 1);
}

/// Privilegios mínimos: `crm_app` ni edita ni borra un archivo guardado.
#[tokio::test]
async fn la_app_no_puede_editar_ni_borrar_archivos() {
    let Some(pool) = pool_migrado().await else { return };
    let carpeta = Carpeta::nueva();
    let empresa = empresa(&pool).await;
    let (comandos, _) = servicios(&pool, &carpeta, TOPE);
    comandos
        .guardar(empresa, b"intocable".to_vec(), PNG, None)
        .await
        .unwrap();
    for sql in [
        "UPDATE archivos.archivos SET ruta = 'otra'",
        "DELETE FROM archivos.archivos",
        "TRUNCATE archivos.archivos",
    ] {
        let mut tx = transaccion_de(&pool, empresa).await.unwrap();
        assert!(sqlx::query(sql).execute(&mut *tx).await.is_err(), "{sql}");
    }
    assert_eq!(registros_vistos_por(&pool, empresa).await, 1);
}

/// Las restricciones de la tabla frenan lo que el código no debería mandar nunca.
#[tokio::test]
async fn la_base_rechaza_tipos_huellas_y_tamanos_invalidos() {
    let Some(pool) = pool_migrado().await else { return };
    let empresa = empresa(&pool).await;
    let casos = [
        ("image/gif", 5_i64, "1".repeat(64), "archivos_tipo_permitido"),
        (PNG, 0, "1".repeat(64), "archivos_bytes_positivos"),
        (PNG, 5, "XYZ".to_owned(), "archivos_huella_sha256"),
        (PNG, 5, "A".repeat(64), "archivos_huella_sha256"),
    ];
    for (tipo, bytes, huella, restriccion) in casos {
        let mut tx = transaccion_de(&pool, empresa).await.unwrap();
        let e = sqlx::query(
            "INSERT INTO archivos.archivos (empresa_id, ruta, tipo_mime, bytes, huella) VALUES ($1, 'r', $2, $3, $4)",
        )
        .bind(empresa.valor())
        .bind(tipo)
        .bind(bytes)
        .bind(huella)
        .execute(&mut *tx)
        .await
        .unwrap_err();
        let sqlx::Error::Database(d) = &e else {
            panic!("no es de la base: {e:?}")
        };
        assert_eq!(d.constraint(), Some(restriccion), "{e}");
    }
}

/// Inserta una fila de archivo como `crm_app` con el `subido_por` dado y devuelve el error de la base, si lo hay. Va directo
/// al SQL: la restricción la hace la base, no el código (issue #46).
async fn insertar_archivo_de(
    pool: &PgPool,
    empresa: EmpresaId,
    subido_por: Option<Uuid>,
) -> Result<(), sqlx::Error> {
    let mut tx = transaccion_de(pool, empresa).await.unwrap();
    let r = sqlx::query(
        "INSERT INTO archivos.archivos (empresa_id, ruta, tipo_mime, bytes, huella, subido_por)
         VALUES ($1, $2, 'image/png', 1, $3, $4)",
    )
    .bind(empresa.valor())
    .bind(format!("{}/{}", empresa.valor(), Uuid::new_v4().simple()))
    .bind(format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple()))
    .bind(subido_por)
    .execute(&mut *tx)
    .await
    .map(|_| ());
    if r.is_ok() {
        tx.commit().await.unwrap();
    }
    r
}

/// Issue #46: `subido_por` es una clave foránea a `usuarios.usuarios`. Una persona inventada no entra, ni por SQL directo ni
/// por el puerto (y no queda ningún registro); una real o ninguna sí.
#[tokio::test]
async fn quien_sube_tiene_que_ser_una_persona_que_existe() {
    let Some(pool) = pool_migrado().await else { return };
    let carpeta = Carpeta::nueva();
    let empresa = empresa(&pool).await;
    let fantasma = Uuid::new_v4();

    let e = insertar_archivo_de(&pool, empresa, Some(fantasma))
        .await
        .unwrap_err();
    assert!(
        matches!(&e, sqlx::Error::Database(d) if d.code().as_deref() == Some("23503")
            && d.constraint() == Some("archivos_subido_por")),
        "{e:?}"
    );
    let (comandos, _) = servicios(&pool, &carpeta, TOPE);
    assert_eq!(
        comandos
            .guardar(empresa, b"x".to_vec(), PNG, Some(fantasma))
            .await
            .unwrap_err(),
        ErrorGuardarArchivo::PersonaNoExiste
    );
    assert!(
        en_disco(&carpeta, empresa).is_empty(),
        "los bytes del intento se quitaron del disco"
    );
    assert_eq!(registros_vistos_por(&pool, empresa).await, 0);

    let persona: Uuid = sqlx::query_scalar(
        "INSERT INTO usuarios.usuarios (email, nombre) VALUES ($1, 'Persona real') RETURNING id",
    )
    .bind(format!("real-{}@prueba.test", Uuid::new_v4().simple()))
    .fetch_one(&pool)
    .await
    .unwrap();
    insertar_archivo_de(&pool, empresa, Some(persona)).await.unwrap();
    insertar_archivo_de(&pool, empresa, None).await.unwrap();
    assert_eq!(registros_vistos_por(&pool, empresa).await, 2);
}
