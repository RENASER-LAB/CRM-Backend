//! Las claves foráneas de seguimiento a otros módulos (issue #51): cada relación del diseño cuyo destino existe rechaza un id que no
//! existe y, si la clave lleva `empresa_id`, uno de otra empresa. Todas van por SQL directo como `crm_app`: la restricción la hace la
//! base, no el código. También queda probado lo contrario: quien hizo un cambio (`cambiado_por`, `autor_id`) puede no ser miembro
//! de la empresa (un admin de plataforma), y un canal o una publicación vacíos no se comprueban.
//!
//! Necesita `TEST_DATABASE_URL` y `TEST_DATABASE_URL_MIGRACIONES`; sin ellas se salta, salvo con `EXIGIR_BD=1`.
#![allow(clippy::unwrap_used)]

mod comun;

use comun::{canal, contacto, empresa, marca, oportunidad, persona, pool_migrado, publicacion};
use kernel::EmpresaId;
use plataforma::bd::{transaccion_de, viola_foranea};
use sqlx::PgPool;
use uuid::Uuid;

/// Corre el `INSERT` en la transacción de la empresa (con la empresa en `$1`); confirma si salió bien. Devuelve el error de la base.
async fn insertar(
    pool: &PgPool,
    empresa: EmpresaId,
    sql: &'static str,
    enlazar: impl FnOnce(Consulta) -> Consulta,
) -> Result<(), sqlx::Error> {
    let mut tx = transaccion_de(pool, empresa).await.unwrap();
    let r = enlazar(sqlx::query(sql).bind(empresa.valor()))
        .execute(&mut *tx)
        .await
        .map(|_| ());
    if r.is_ok() {
        tx.commit().await.unwrap();
    }
    r
}

/// Un `INSERT` con su `bind` ya hecho.
type Consulta = sqlx::query::Query<'static, sqlx::Postgres, sqlx::postgres::PgArguments>;

const OPORTUNIDAD: &str =
    "INSERT INTO seguimiento.oportunidades (empresa_id, contacto_id, marca_id) VALUES ($1, $2, $3)";

/// Guarda una oportunidad del contacto en la marca dada (que puede no existir o ser de otra empresa).
async fn oportunidad_en(pool: &PgPool, e: EmpresaId, contacto: Uuid, marca: Uuid) -> Result<(), sqlx::Error> {
    insertar(pool, e, OPORTUNIDAD, |q| q.bind(contacto).bind(marca)).await
}

/// `oportunidades.marca_id` rechaza una marca que no existe y una de otra empresa (`oportunidades_marca`); acepta una de la empresa.
// Aceptación: 018-A32
// Aceptación: 018-A33
// Seguridad: una oportunidad no puede apuntar a la marca de otra empresa
#[tokio::test]
async fn la_marca_de_una_oportunidad_existe_y_es_de_su_empresa() {
    let Some(pool) = pool_migrado().await else { return };
    let (a, b) = (empresa(&pool).await, empresa(&pool).await);
    let contacto_a = contacto(&pool, a).await;
    let marca_de_b = marca(&pool, b).await;

    let inventada = oportunidad_en(&pool, a, contacto_a, Uuid::new_v4())
        .await
        .unwrap_err();
    assert!(viola_foranea(&inventada, "oportunidades_marca"), "{inventada:?}");
    let ajena = oportunidad_en(&pool, a, contacto_a, marca_de_b)
        .await
        .unwrap_err();
    assert!(viola_foranea(&ajena, "oportunidades_marca"), "{ajena:?}");
    oportunidad_en(&pool, a, contacto_a, marca(&pool, a).await)
        .await
        .unwrap();
}

const LEAD: &str = "INSERT INTO seguimiento.leads (empresa_id, contacto_id, canal_id, publicacion_id, origen)
    VALUES ($1, $2, $3, $4, 'landing')";

/// Guarda un lead con el canal y la publicación dados (vacíos o no).
async fn lead_con(
    pool: &PgPool,
    e: EmpresaId,
    contacto: Uuid,
    canal: Option<Uuid>,
    publicacion: Option<Uuid>,
) -> Result<(), sqlx::Error> {
    insertar(pool, e, LEAD, |q| q.bind(contacto).bind(canal).bind(publicacion)).await
}

/// `leads.canal_id` rechaza un canal que no existe y uno de otra empresa (`leads_canal`); acepta uno de la empresa y también vacío.
// Aceptación: 018-A32
// Aceptación: 018-A33
// Seguridad: un lead no puede apuntar al canal de otra empresa
#[tokio::test]
async fn el_canal_de_un_lead_existe_y_es_de_su_empresa() {
    let Some(pool) = pool_migrado().await else { return };
    let (a, b) = (empresa(&pool).await, empresa(&pool).await);
    let contacto_a = contacto(&pool, a).await;
    let canal_de_b = canal(&pool, b).await;

    let inventado = lead_con(&pool, a, contacto_a, Some(Uuid::new_v4()), None)
        .await
        .unwrap_err();
    assert!(viola_foranea(&inventado, "leads_canal"), "{inventado:?}");
    let ajeno = lead_con(&pool, a, contacto_a, Some(canal_de_b), None)
        .await
        .unwrap_err();
    assert!(viola_foranea(&ajeno, "leads_canal"), "{ajeno:?}");
    lead_con(&pool, a, contacto_a, Some(canal(&pool, a).await), None)
        .await
        .unwrap();
    lead_con(&pool, a, contacto_a, None, None).await.unwrap();
}

/// `leads.publicacion_id` rechaza una publicación que no existe y una de otra empresa (`leads_publicacion`); acepta una de la empresa.
// Aceptación: 018-A32
// Aceptación: 018-A33
// Seguridad: un lead no puede apuntar a la publicación de otra empresa
#[tokio::test]
async fn la_publicacion_de_un_lead_existe_y_es_de_su_empresa() {
    let Some(pool) = pool_migrado().await else { return };
    let (a, b) = (empresa(&pool).await, empresa(&pool).await);
    let contacto_a = contacto(&pool, a).await;
    let autor = persona(&pool).await;
    let publicacion_de_b = publicacion(&pool, b, marca(&pool, b).await, autor).await;

    let inventada = lead_con(&pool, a, contacto_a, None, Some(Uuid::new_v4()))
        .await
        .unwrap_err();
    assert!(viola_foranea(&inventada, "leads_publicacion"), "{inventada:?}");
    let ajena = lead_con(&pool, a, contacto_a, None, Some(publicacion_de_b))
        .await
        .unwrap_err();
    assert!(viola_foranea(&ajena, "leads_publicacion"), "{ajena:?}");
    let propia = publicacion(&pool, a, marca(&pool, a).await, autor).await;
    lead_con(&pool, a, contacto_a, None, Some(propia)).await.unwrap();
}

/// `oportunidad_etapas.cambiado_por` rechaza una persona que no existe (`etapas_cambiado_por`); acepta una que existe aunque no
/// sea miembro de la empresa (un admin de plataforma) y acepta vacío.
// Aceptación: 018-A32
// Aceptación: 018-A34
#[tokio::test]
async fn quien_cambio_la_etapa_es_una_persona_que_existe_aunque_no_sea_de_la_empresa() {
    let Some(pool) = pool_migrado().await else { return };
    let e = empresa(&pool).await;
    let contacto = contacto(&pool, e).await;
    let op = oportunidad(&pool, e, contacto, marca(&pool, e).await).await;
    let sql = "INSERT INTO seguimiento.oportunidad_etapas (empresa_id, oportunidad_id, etapa, cambiado_por)
               VALUES ($1, $2, 'contactado', $3)";

    let inventada = insertar(&pool, e, sql, |q| q.bind(op).bind(Uuid::new_v4()))
        .await
        .unwrap_err();
    assert!(viola_foranea(&inventada, "etapas_cambiado_por"), "{inventada:?}");
    let sin_membresia = persona(&pool).await;
    insertar(&pool, e, sql, |q| q.bind(op).bind(sin_membresia))
        .await
        .unwrap();
    insertar(&pool, e, sql, |q| q.bind(op).bind(None::<Uuid>))
        .await
        .unwrap();
}

/// `interacciones.autor_id` rechaza una persona que no existe (`interacciones_autor`); acepta una que existe aunque no sea miembro
/// de la empresa (un admin de plataforma) y acepta vacío (una nota del sistema, como las de la landing).
// Aceptación: 018-A32
// Aceptación: 018-A34
#[tokio::test]
async fn quien_anoto_una_interaccion_es_una_persona_que_existe_aunque_no_sea_de_la_empresa() {
    let Some(pool) = pool_migrado().await else { return };
    let e = empresa(&pool).await;
    let contacto = contacto(&pool, e).await;
    let op = oportunidad(&pool, e, contacto, marca(&pool, e).await).await;
    let sql = "INSERT INTO seguimiento.interacciones (empresa_id, contacto_id, oportunidad_id, autor_tipo, autor_id, tipo, texto)
               VALUES ($1, $2, $3, $5, $4, 'nota', 'texto')";

    let inventada = insertar(&pool, e, sql, |q| {
        q.bind(contacto).bind(op).bind(Uuid::new_v4()).bind("equipo")
    })
    .await
    .unwrap_err();
    assert!(viola_foranea(&inventada, "interacciones_autor"), "{inventada:?}");
    let sin_membresia = persona(&pool).await;
    insertar(&pool, e, sql, |q| {
        q.bind(contacto).bind(op).bind(sin_membresia).bind("equipo")
    })
    .await
    .unwrap();
    insertar(&pool, e, sql, |q| {
        q.bind(contacto).bind(op).bind(None::<Uuid>).bind("equipo")
    })
    .await
    .unwrap();
}

/// La clave de `leads_marca` (0006) sigue en pie y no se repitió: una sola clave de `leads` a `empresas.marcas`.
#[tokio::test]
async fn la_clave_de_la_marca_del_lead_no_se_repite() {
    let Some(pool) = pool_migrado().await else { return };
    let n: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM pg_constraint WHERE contype = 'f' AND conrelid = 'seguimiento.leads'::regclass
           AND confrelid = 'empresas.marcas'::regclass",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(n, 1);
}
