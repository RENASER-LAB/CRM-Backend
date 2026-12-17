//! La migración que agrega las claves foráneas de seguimiento (issue #51, `0007_claves_foraneas.sql`) sobre una base que ya tenía
//! datos. Cada prueba crea y borra una base aparte (`scripts/bd-prueba.sh`), migra seguimiento hasta la 0006, carga filas y aplica
//! la 0007:
//! * filas buenas: pasan, quedan intactas, las claves quedan validadas y todo sigue con FORCE;
//! * una fila vieja que no cumple (un id que no existe o uno de otra empresa): la migración falla a la vista, se deshace entera y no
//!   se pierde ni cambia ningún dato. Es la trampa del issue: con FORCE ROW LEVEL SECURITY quien migra no ve filas y PostgreSQL daría
//!   la clave por buena; la prueba falla si la migración deja de quitar FORCE mientras agrega las claves.
//!
//! Necesita `TEST_DATABASE_URL_MIGRACIONES`; sin ella se salta, salvo con `EXIGIR_BD=1`.
#![allow(clippy::unwrap_used)]

mod comun;

#[path = "../../../../platform/tests/apoyo/base_aparte.rs"]
mod base_aparte;

use base_aparte::{aplicadas, en_base_aparte, todas_forzadas};
use comun::{
    canal, contacto, empresa, lead, marca, migrar_seguimiento_hasta, migrar_todo, oportunidad, persona,
    publicacion,
};
use kernel::EmpresaId;
use plataforma::bd::transaccion_de;
use sqlx::PgPool;
use uuid::Uuid;

/// Nombre de las bases aparte que crea cada prueba.
const PREFIJO: &str = "crm_fk51";
/// La última migración de seguimiento de antes de las claves.
const ANTES: i64 = 6;
/// La migración que se prueba.
const LA_0007: i64 = 7;
/// Las tablas que la 0007 toca un momento: todas tienen que seguir con la seguridad por fila FORZADA.
const TABLAS_TOCADAS: [&str; 7] = [
    "seguimiento.oportunidades",
    "seguimiento.leads",
    "seguimiento.oportunidad_etapas",
    "seguimiento.interacciones",
    "empresas.marcas",
    "conversaciones.canales",
    "publicaciones.publicaciones",
];
/// Las cinco claves nuevas.
const CLAVES: [&str; 5] = [
    "oportunidades_marca",
    "leads_canal",
    "leads_publicacion",
    "etapas_cambiado_por",
    "interacciones_autor",
];

/// La base de antes de #51: todo migrado y seguimiento hasta la 0006.
async fn base_de_antes(pool: &PgPool) {
    migrar_todo(pool, Some(ANTES)).await;
}

/// Aplica la 0007 de seguimiento y nada más, con [`migrar_seguimiento_hasta`]: las migraciones posteriores no entran en lo que se mide.
async fn aplicar_la_0007(pool: &PgPool) -> Result<(), sqlx::Error> {
    migrar_seguimiento_hasta(pool, LA_0007).await
}

/// Lo cargado: la empresa con filas en cada tabla que gana una clave, y lo de otra empresa que sirve para armar huérfanas.
struct Cargado {
    empresa: EmpresaId,
    marca_ajena: Uuid,
    canal_ajeno: Uuid,
    publicacion_ajena: Uuid,
}

/// Carga una fila en cada tabla que gana una clave, todas válidas: una oportunidad de una marca, un lead con su canal y su
/// publicación, un cambio de etapa y una nota de una persona que no es miembro de la empresa. Y, de otra empresa, una marca, un canal
/// y una publicación.
async fn cargar(pool: &PgPool) -> Cargado {
    let (e, otra) = (empresa(pool).await, empresa(pool).await);
    let persona = persona(pool).await;
    let marca_e = marca(pool, e).await;
    let contacto = contacto(pool, e).await;
    let oportunidad = oportunidad(pool, e, contacto, marca_e).await;
    let canal_e = canal(pool, e).await;
    let publicacion_e = publicacion(pool, e, marca_e, persona).await;
    lead(pool, e, contacto, Some(canal_e), Some(publicacion_e)).await;
    let marca_ajena = marca(pool, otra).await;
    let cargado = Cargado {
        empresa: e,
        marca_ajena,
        canal_ajeno: canal(pool, otra).await,
        publicacion_ajena: publicacion(pool, otra, marca_ajena, persona).await,
    };
    let mut tx = transaccion_de(pool, e).await.unwrap();
    sqlx::query(
        "INSERT INTO seguimiento.oportunidad_etapas (empresa_id, oportunidad_id, etapa, cambiado_por) VALUES ($1, $2, 'nuevo', $3)",
    )
    .bind(e.valor())
    .bind(oportunidad)
    .bind(persona)
    .execute(&mut *tx)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO seguimiento.interacciones (empresa_id, contacto_id, oportunidad_id, autor_tipo, autor_id, tipo, texto)
         VALUES ($1, $2, $3, 'equipo', $4, 'nota', 'vieja')",
    )
    .bind(e.valor())
    .bind(contacto)
    .bind(oportunidad)
    .bind(persona)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    cargado
}

/// Cuántas filas hay en cada tabla tocada, vistas desde la empresa (con la seguridad por fila aplicada).
async fn conteos(pool: &PgPool, e: EmpresaId) -> Vec<i64> {
    let mut tx = transaccion_de(pool, e).await.unwrap();
    let mut n = Vec::new();
    for tabla in TABLAS_TOCADAS {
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
        "SELECT count(*), count(*) FILTER (WHERE convalidated) FROM pg_constraint WHERE conname = ANY($1)",
    )
    .bind(CLAVES.map(String::from).to_vec())
    .fetch_one(pool)
    .await
    .unwrap()
}

/// Con filas buenas en cada tabla: las cinco claves entran validadas, no se pierde ninguna fila y todo queda con FORCE.
// Aceptación: 018-A35
#[tokio::test]
async fn con_datos_buenos_las_claves_entran_validadas_y_no_se_pierde_nada() {
    en_base_aparte(PREFIJO, |pool| async move {
        base_de_antes(&pool).await;
        assert_eq!(
            claves_nuevas(&pool).await,
            (0, 0),
            "antes de la 0007 no existe ninguna"
        );
        let cargado = cargar(&pool).await;
        let antes = conteos(&pool, cargado.empresa).await;
        assert_eq!(antes, vec![1, 1, 1, 1, 1, 1, 1]);

        aplicar_la_0007(&pool).await.unwrap();

        assert_eq!(
            claves_nuevas(&pool).await,
            (5, 5),
            "las cinco claves, todas validadas"
        );
        assert_eq!(aplicadas(&pool, "seguimiento").await, LA_0007);
        assert_eq!(conteos(&pool, cargado.empresa).await, antes);
        assert!(
            todas_forzadas(&pool, &TABLAS_TOCADAS).await,
            "alguna tabla quedó sin FORCE ROW LEVEL SECURITY"
        );
        // Volver a arrancar no cambia nada.
        aplicar_la_0007(&pool).await.unwrap();
        assert_eq!(claves_nuevas(&pool).await, (5, 5));
    })
    .await;
}

/// Una fila vieja que no cumple, cada vez en una sola columna (un id que no existe, o uno de otra empresa): arrancar falla a la
/// vista nombrando la clave y la migración se deshace entera, también el FORCE; los datos quedan como estaban. La huérfana de un lead
/// entra como un lead más (un lead completo ya no se puede actualizar: política `solo_completar` de la 0006).
// Aceptación: 018-A35
// Seguridad: una base con datos viejos de otra empresa no migra a medias ni queda sin seguridad por fila
#[tokio::test]
async fn una_fila_vieja_que_no_cumple_detiene_la_migracion_sin_perder_datos() {
    type Dato = fn(&Cargado) -> Uuid;
    const LEAD: &str = "INSERT INTO seguimiento.leads (empresa_id, contacto_id, origen, COLUMNA)
         SELECT empresa_id, contacto_id, 'landing', $1 FROM seguimiento.leads LIMIT 1";
    // (cómo se deja la fila huérfana con `$1`, de dónde sale su id, la clave que debe nombrar la falla, su tabla y su columna)
    let casos: [(String, Dato, &str, &str, &str); 8] = [
        (
            "UPDATE seguimiento.oportunidades SET marca_id = $1".into(),
            |_| Uuid::new_v4(),
            "oportunidades_marca",
            "seguimiento.oportunidades",
            "marca_id",
        ),
        (
            "UPDATE seguimiento.oportunidades SET marca_id = $1".into(),
            |c| c.marca_ajena,
            "oportunidades_marca",
            "seguimiento.oportunidades",
            "marca_id",
        ),
        (
            LEAD.replace("COLUMNA", "canal_id"),
            |_| Uuid::new_v4(),
            "leads_canal",
            "seguimiento.leads",
            "canal_id",
        ),
        (
            LEAD.replace("COLUMNA", "canal_id"),
            |c| c.canal_ajeno,
            "leads_canal",
            "seguimiento.leads",
            "canal_id",
        ),
        (
            LEAD.replace("COLUMNA", "publicacion_id"),
            |_| Uuid::new_v4(),
            "leads_publicacion",
            "seguimiento.leads",
            "publicacion_id",
        ),
        (
            LEAD.replace("COLUMNA", "publicacion_id"),
            |c| c.publicacion_ajena,
            "leads_publicacion",
            "seguimiento.leads",
            "publicacion_id",
        ),
        (
            "UPDATE seguimiento.oportunidad_etapas SET cambiado_por = $1".into(),
            |_| Uuid::new_v4(),
            "etapas_cambiado_por",
            "seguimiento.oportunidad_etapas",
            "cambiado_por",
        ),
        (
            "UPDATE seguimiento.interacciones SET autor_id = $1".into(),
            |_| Uuid::new_v4(),
            "interacciones_autor",
            "seguimiento.interacciones",
            "autor_id",
        ),
    ];
    for (arreglo, dato, clave, tabla, columna) in casos {
        en_base_aparte(PREFIJO, move |pool| async move {
            base_de_antes(&pool).await;
            let cargado = cargar(&pool).await;
            let huerfano = dato(&cargado);
            let mut tx = transaccion_de(&pool, cargado.empresa).await.unwrap();
            let tocadas = sqlx::query(sqlx::AssertSqlSafe(arreglo))
                .bind(huerfano)
                .execute(&mut *tx)
                .await
                .unwrap()
                .rows_affected();
            assert_eq!(tocadas, 1, "{clave}: la fila huérfana no quedó");
            tx.commit().await.unwrap();
            let antes = conteos(&pool, cargado.empresa).await;

            let e = aplicar_la_0007(&pool).await.unwrap_err();
            assert!(e.to_string().contains(clave), "{clave}: {e}");
            assert_eq!(
                aplicadas(&pool, "seguimiento").await,
                ANTES,
                "{clave}: la 0007 no quedó aplicada"
            );
            assert_eq!(
                claves_nuevas(&pool).await,
                (0, 0),
                "{clave}: ni una clave a medias"
            );
            assert!(
                todas_forzadas(&pool, &TABLAS_TOCADAS).await,
                "{clave}: quedó una tabla sin FORCE"
            );
            assert_eq!(
                conteos(&pool, cargado.empresa).await,
                antes,
                "{clave}: se perdió una fila"
            );
            // El dato viejo sigue como estaba: la migración no lo corrigió ni lo borró.
            let mut tx = transaccion_de(&pool, cargado.empresa).await.unwrap();
            let sigue: i64 = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
                "SELECT count(*) FROM {tabla} WHERE {columna} = $1"
            )))
            .bind(huerfano)
            .fetch_one(&mut *tx)
            .await
            .unwrap();
            assert_eq!(sigue, 1, "{clave}: el dato viejo cambió");
        })
        .await;
    }
}
