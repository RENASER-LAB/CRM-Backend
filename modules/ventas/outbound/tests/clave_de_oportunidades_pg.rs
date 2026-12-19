//! La migración 0004 de ventas (`0004_clave_de_oportunidades_a_productos.sql`), que agrega la clave del diseño
//! `seguimiento.oportunidades (empresa_id, marca_id, producto_id) → ventas.productos (empresa_id, marca_id, id)` por excepción a
//! ARCH-04 (aclarado 26 de la spec 020). Cada prueba crea y borra una base aparte (`scripts/bd-prueba.sh`), migra ventas hasta la
//! 0003, carga filas y aplica la 0004:
//! * filas buenas: pasan, quedan intactas, la clave queda validada, las dos tablas siguen con FORCE y desde entonces la base rechaza
//!   un producto de otra marca;
//! * una oportunidad vieja con un producto que no existe, de otra marca o de otra empresa: la migración falla a la vista nombrando la
//!   clave, se deshace entera y no se pierde ni cambia ningún dato. Falla si la migración deja de quitar FORCE mientras agrega la
//!   clave (con FORCE quien migra no ve filas y PostgreSQL la daría por buena).
//!
//! Necesita `TEST_DATABASE_URL_MIGRACIONES`; sin ella se salta, salvo con `EXIGIR_BD=1`.
#![allow(clippy::unwrap_used)]

mod comun;

#[path = "../../../../platform/tests/apoyo/base_aparte.rs"]
mod base_aparte;

use base_aparte::{aplicadas, en_base_aparte, todas_forzadas};
use comun::{migrar_todo, migrar_ventas_hasta};
use kernel::EmpresaId;
use plataforma::bd::{transaccion_de, viola_foranea};
use sqlx::PgPool;
use uuid::Uuid;

/// Nombre de las bases aparte que crea cada prueba.
const PREFIJO: &str = "crm_v0004";
/// La última migración de ventas de antes de la clave.
const ANTES: i64 = 3;
/// La migración que se prueba.
const LA_0004: i64 = 4;
/// La clave nueva.
const CLAVE: &str = "oportunidades_producto";
/// Las tablas que la 0004 toca un momento: las dos tienen que seguir con la seguridad por fila FORZADA.
const TABLAS_TOCADAS: [&str; 2] = ["seguimiento.oportunidades", "ventas.productos"];

/// Lo cargado: una oportunidad con un producto de su marca y, para armar huérfanas, un producto de otra marca de la misma empresa
/// y uno de otra empresa.
struct Cargado {
    empresa: EmpresaId,
    oportunidad: Uuid,
    producto: Uuid,
    de_otra_marca: Uuid,
    de_otra_empresa: Uuid,
}

/// Una empresa nueva, creada por el dueño (sin empresa fijada: `empresas.empresas` lo permite al dueño).
async fn empresa(pool: &PgPool) -> EmpresaId {
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO empresas.empresas (nombre, slug) VALUES ('Prueba 0004', $1) RETURNING id",
    )
    .bind(format!("v4-{}", &Uuid::new_v4().simple().to_string()[..12]))
    .fetch_one(pool)
    .await
    .unwrap();
    EmpresaId::desde(id)
}

/// Una marca nueva de la empresa (con nombre propio: es único por empresa) y un producto de esa marca: (marca, producto). Va por
/// la transacción de la empresa (seguridad por fila).
async fn marca_con_producto(pool: &PgPool, e: EmpresaId) -> (Uuid, Uuid) {
    let mut tx = transaccion_de(pool, e).await.unwrap();
    let marca: Uuid = sqlx::query_scalar(
        "INSERT INTO empresas.marcas (empresa_id, nombre, nombre_corto, color) VALUES ($1, $2, 'MAR', '#c8102e') RETURNING id",
    )
    .bind(e.valor())
    .bind(format!("Marca {}", &Uuid::new_v4().simple().to_string()[..8]))
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    let producto: Uuid = sqlx::query_scalar(
        "INSERT INTO ventas.productos (empresa_id, marca_id, nombre, tipo, precio, moneda, estado)
         VALUES ($1, $2, 'Taller', 'evento', 100, 'PEN', 'a_la_venta') RETURNING id",
    )
    .bind(e.valor())
    .bind(marca)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    (marca, producto)
}

/// Carga una oportunidad con un producto de su marca, otra marca con su producto en la misma empresa y una empresa ajena con el
/// suyo.
async fn cargar(pool: &PgPool) -> Cargado {
    let (e, otra) = (empresa(pool).await, empresa(pool).await);
    let (marca, producto) = marca_con_producto(pool, e).await;
    let (_, de_otra_marca) = marca_con_producto(pool, e).await;
    let (_, de_otra_empresa) = marca_con_producto(pool, otra).await;
    let mut tx = transaccion_de(pool, e).await.unwrap();
    let contacto: Uuid = sqlx::query_scalar(
        "INSERT INTO contactos.contactos (empresa_id, nombre) VALUES ($1, 'Ana Prueba') RETURNING id",
    )
    .bind(e.valor())
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    let oportunidad: Uuid = sqlx::query_scalar(
        "INSERT INTO seguimiento.oportunidades (empresa_id, contacto_id, marca_id, producto_id) VALUES ($1, $2, $3, $4) RETURNING id",
    )
    .bind(e.valor())
    .bind(contacto)
    .bind(marca)
    .bind(producto)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    Cargado {
        empresa: e,
        oportunidad,
        producto,
        de_otra_marca,
        de_otra_empresa,
    }
}

/// Le pone `producto` a la oportunidad cargada, por la transacción de su empresa.
async fn poner_producto(pool: &PgPool, c: &Cargado, producto: Uuid) -> Result<u64, sqlx::Error> {
    let mut tx = transaccion_de(pool, c.empresa).await.unwrap();
    let tocadas = sqlx::query("UPDATE seguimiento.oportunidades SET producto_id = $2 WHERE id = $1")
        .bind(c.oportunidad)
        .bind(producto)
        .execute(&mut *tx)
        .await?
        .rows_affected();
    tx.commit().await?;
    Ok(tocadas)
}

/// El producto que tiene hoy la oportunidad cargada (visto desde su empresa).
async fn producto_de(pool: &PgPool, c: &Cargado) -> Option<Uuid> {
    let mut tx = transaccion_de(pool, c.empresa).await.unwrap();
    sqlx::query_scalar("SELECT producto_id FROM seguimiento.oportunidades WHERE id = $1")
        .bind(c.oportunidad)
        .fetch_one(&mut *tx)
        .await
        .unwrap()
}

/// De la clave nueva: (existe, validada), contadas.
async fn clave_nueva(pool: &PgPool) -> (i64, i64) {
    sqlx::query_as(
        "SELECT count(*), count(*) FILTER (WHERE convalidated) FROM pg_constraint WHERE conname = $1",
    )
    .bind(CLAVE)
    .fetch_one(pool)
    .await
    .unwrap()
}

/// Con una oportunidad buena: la clave entra validada, el dato queda igual, las dos tablas siguen con FORCE y, desde entonces, la
/// base rechaza un producto de otra marca o de otra empresa (y deja uno vacío).
// Aceptación: 020-V15
#[tokio::test]
async fn con_datos_buenos_la_clave_entra_validada_y_despues_exige_la_marca() {
    en_base_aparte(PREFIJO, |pool| async move {
        migrar_todo(&pool, Some(ANTES)).await;
        assert_eq!(clave_nueva(&pool).await, (0, 0), "antes de la 0004 no existe");
        let c = cargar(&pool).await;

        migrar_ventas_hasta(&pool, LA_0004).await.unwrap();

        assert_eq!(clave_nueva(&pool).await, (1, 1), "la clave, validada");
        assert_eq!(aplicadas(&pool, "ventas").await, LA_0004);
        assert_eq!(producto_de(&pool, &c).await, Some(c.producto));
        assert!(
            todas_forzadas(&pool, &TABLAS_TOCADAS).await,
            "alguna tabla quedó sin FORCE ROW LEVEL SECURITY"
        );
        for ajeno in [c.de_otra_marca, c.de_otra_empresa, Uuid::new_v4()] {
            let e = poner_producto(&pool, &c, ajeno).await.unwrap_err();
            assert!(viola_foranea(&e, CLAVE), "{e}");
        }
        assert_eq!(producto_de(&pool, &c).await, Some(c.producto));
        // Volver a arrancar no cambia nada.
        migrar_ventas_hasta(&pool, LA_0004).await.unwrap();
        assert_eq!(clave_nueva(&pool).await, (1, 1));
    })
    .await;
}

/// Una oportunidad vieja con un producto que no existe, de otra marca o de otra empresa: arrancar falla a la vista nombrando la
/// clave y la migración se deshace entera, también el FORCE; el dato queda como estaba.
// Aceptación: 020-V15
// Seguridad: una base con una oportunidad que apunta al producto de otra empresa no migra a medias ni queda sin seguridad por fila
#[tokio::test]
async fn una_oportunidad_vieja_con_producto_ajeno_detiene_la_migracion_sin_perder_datos() {
    type Dato = fn(&Cargado) -> Uuid;
    let casos: [(&str, Dato); 3] = [
        ("no existe", |_| Uuid::new_v4()),
        ("de otra marca", |c| c.de_otra_marca),
        ("de otra empresa", |c| c.de_otra_empresa),
    ];
    for (caso, dato) in casos {
        en_base_aparte(PREFIJO, move |pool| async move {
            migrar_todo(&pool, Some(ANTES)).await;
            let c = cargar(&pool).await;
            let huerfano = dato(&c);
            assert_eq!(poner_producto(&pool, &c, huerfano).await.unwrap(), 1, "{caso}");

            let e = migrar_ventas_hasta(&pool, LA_0004).await.unwrap_err();
            assert!(e.to_string().contains(CLAVE), "{caso}: {e}");
            assert_eq!(
                aplicadas(&pool, "ventas").await,
                ANTES,
                "{caso}: la 0004 no quedó"
            );
            assert_eq!(clave_nueva(&pool).await, (0, 0), "{caso}: ni una clave a medias");
            assert!(
                todas_forzadas(&pool, &TABLAS_TOCADAS).await,
                "{caso}: quedó una tabla sin FORCE"
            );
            // El dato viejo sigue como estaba: la migración no lo corrigió ni lo borró.
            assert_eq!(producto_de(&pool, &c).await, Some(huerfano), "{caso}");
        })
        .await;
    }
}
