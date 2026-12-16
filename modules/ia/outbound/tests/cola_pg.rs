//! La cola de trabajos de IA contra PostgreSQL 18 de prueba, con las piezas reales: encolar sin duplicar (también a la
//! vez), tomar con arriendo, dos tomadores que nunca toman lo mismo, retomar lo abandonado, esperar cupo que vuelve, el
//! intento como candado y la seguridad por fila (spec 012, T4).
//!
//! Necesita `TEST_DATABASE_URL` y `TEST_DATABASE_URL_MIGRACIONES`; sin ellas se salta, salvo con `EXIGIR_BD=1`. Todas las
//! pruebas toman un candado y vacían la cola antes: `tomar_siguiente` ve los trabajos de TODAS las empresas, así que dos
//! pruebas a la vez se quitarían trabajos entre sí.
#![allow(clippy::unwrap_used)]

mod comun;

use comun::{RelojDePrueba, empresa, es_codigo, filas_vistas_por, pool_migrado};
use ia_api::{ColaIa, MotivoFallo, NuevoTrabajo, Tarea, TrabajoTomado};
use ia_application::{ConfigCola, MARGEN_DEL_ARRIENDO, ServicioColaIa};
use ia_domain::Topes;
use ia_outbound::{EscrituraTrabajosPg, RelojDelSistema};
use kernel::EmpresaId;
use sqlx::PgPool;
use std::collections::HashSet;
use std::num::NonZeroU16;
use std::sync::Arc;
use std::time::Duration;
use uuid::Uuid;

const TIEMPO: Duration = Duration::from_secs(600);
/// Cuántas veces se retoma un trabajo abandonado en estas pruebas.
const TOPE_ABANDONOS: i16 = 2;

/// Una prueba a la vez en este proceso: comparten la cola global.
static CANDADO: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

type Servicio = ServicioColaIa<EscrituraTrabajosPg, EscrituraTrabajosPg, RelojDePrueba>;

fn config() -> ConfigCola {
    let topes = Topes::nuevos(NonZeroU16::new(10).unwrap(), TIEMPO, 4).unwrap();
    ConfigCola::nueva(TIEMPO + MARGEN_DEL_ARRIENDO, &topes, TOPE_ABANDONOS).unwrap()
}

/// El servicio con la cola real y un reloj que la prueba mueve.
fn servicio(pool: &PgPool, reloj: &RelojDePrueba) -> Servicio {
    let cola = EscrituraTrabajosPg::nuevo(pool.clone());
    ServicioColaIa::nuevo(cola.clone(), cola, reloj.clone(), config())
}

/// Cancela todo lo que quede vivo en la cola de pruebas anteriores, como trabajador (lo único que ve todas las empresas).
async fn vaciar_cola(pool: &PgPool) {
    let mut tx = pool.begin().await.unwrap();
    sqlx::query("SELECT set_config('app.trabajador', 'ia', true)")
        .execute(&mut *tx)
        .await
        .unwrap();
    sqlx::query(
        "UPDATE ia.ia_trabajos SET estado = 'cancelado', arrendado_hasta = NULL, siguiente_intento_en = NULL,
             terminado_en = now() WHERE estado IN ('en_cola', 'en_curso', 'espera_cupo')",
    )
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
}

fn pedido(empresa: EmpresaId, clave: &str) -> NuevoTrabajo {
    NuevoTrabajo {
        empresa,
        tarea: Tarea::Texto,
        referencia: Uuid::new_v4(),
        clave: clave.to_owned(),
        entrada: "{\"formato\": \"carrusel\", \"tema\": \"cómo invertir\"}".into(),
    }
}

/// Las columnas de un trabajo que las pruebas comparan.
#[derive(Debug, PartialEq, sqlx::FromRow)]
struct Fila {
    estado: String,
    intentos: i16,
    abandonos: i16,
    motivo_fallo: Option<String>,
    tiene_arriendo: bool,
    tiene_espera: bool,
    tiene_fin: bool,
}

async fn fila(pool: &PgPool, empresa: EmpresaId, id: Uuid) -> Fila {
    let mut tx = plataforma::bd::transaccion_de(pool, empresa).await.unwrap();
    let f = sqlx::query_as(
        "SELECT estado, intentos, abandonos, motivo_fallo, arrendado_hasta IS NOT NULL AS tiene_arriendo,
                siguiente_intento_en IS NOT NULL AS tiene_espera, terminado_en IS NOT NULL AS tiene_fin
         FROM ia.ia_trabajos WHERE id = $1",
    )
    .bind(id)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    f
}

#[tokio::test]
async fn encolar_es_idempotente_por_clave_tambien_cuando_llegan_a_la_vez() {
    let Some(pool) = pool_migrado().await else { return };
    let _c = CANDADO.lock().await;
    vaciar_cola(&pool).await;
    let (a, b) = (empresa(&pool).await, empresa(&pool).await);
    let s = Arc::new(servicio(&pool, &RelojDePrueba::nuevo()));

    // Diez pedidos a la vez con la misma clave: un solo trabajo y el mismo id para todos.
    let tareas: Vec<_> = (0..10)
        .map(|_| {
            let s = Arc::clone(&s);
            tokio::spawn(async move { s.encolar(pedido(a, "pub-1")).await.unwrap() })
        })
        .collect();
    let mut ids = HashSet::new();
    for t in tareas {
        ids.insert(t.await.unwrap().valor());
    }
    assert_eq!(ids.len(), 1);
    assert_eq!(filas_vistas_por(&pool, a, "ia_trabajos").await, 1);
    // Repetirlo después devuelve el mismo; otra clave, otro; la misma clave en otra empresa, otro trabajo.
    assert!(ids.contains(&s.encolar(pedido(a, "pub-1")).await.unwrap().valor()));
    assert!(!ids.contains(&s.encolar(pedido(a, "pub-2")).await.unwrap().valor()));
    assert!(!ids.contains(&s.encolar(pedido(b, "pub-1")).await.unwrap().valor()));
    assert_eq!(filas_vistas_por(&pool, a, "ia_trabajos").await, 2);
    assert_eq!(filas_vistas_por(&pool, b, "ia_trabajos").await, 1);
}

#[tokio::test]
async fn un_pedido_invalido_no_llega_a_la_base() {
    let Some(pool) = pool_migrado().await else { return };
    let _c = CANDADO.lock().await;
    vaciar_cola(&pool).await;
    let e = empresa(&pool).await;
    let s = servicio(&pool, &RelojDePrueba::nuevo());
    assert!(s.encolar(pedido(e, "")).await.is_err());
    // JSON roto: lo rechaza la base (la entrada es jsonb) y sale como error del almacén.
    let mut roto = pedido(e, "pub-9");
    roto.entrada = "{no es json".into();
    assert!(s.encolar(roto).await.is_err());
    assert_eq!(filas_vistas_por(&pool, e, "ia_trabajos").await, 0);
}

#[tokio::test]
async fn tomar_da_el_mas_antiguo_de_cualquier_empresa_lo_arrienda_y_la_entrada_vuelve_igual() {
    let Some(pool) = pool_migrado().await else { return };
    let _c = CANDADO.lock().await;
    vaciar_cola(&pool).await;
    let (a, b) = (empresa(&pool).await, empresa(&pool).await);
    let reloj = RelojDePrueba::nuevo();
    let s = servicio(&pool, &reloj);
    let pa = pedido(a, "a-1");
    let ida = s.encolar(pa.clone()).await.unwrap();
    reloj.avanzar(1);
    let idb = s.encolar(pedido(b, "b-1")).await.unwrap();

    // Sin ningún contexto de empresa ni de trabajador, la seguridad por fila no deja ver nada.
    let sin_contexto: i64 = sqlx::query_scalar("SELECT count(*) FROM ia.ia_trabajos")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(sin_contexto, 0);

    let t1 = s.tomar_siguiente().await.unwrap().unwrap();
    assert_eq!((t1.id, t1.empresa, t1.intento), (ida, a, 1));
    assert_eq!(t1.referencia, pa.referencia);
    let entrada: serde_json::Value = serde_json::from_str(&t1.entrada).unwrap();
    assert_eq!(entrada["tema"], "cómo invertir");
    let t2 = s.tomar_siguiente().await.unwrap().unwrap();
    assert_eq!((t2.id, t2.empresa), (idb, b));
    assert_eq!(s.tomar_siguiente().await.unwrap(), None);
    let f = fila(&pool, a, ida.valor()).await;
    assert_eq!(
        (f.estado.as_str(), f.intentos, f.tiene_arriendo),
        ("en_curso", 1, true)
    );
}

#[tokio::test]
async fn dos_tomadores_a_la_vez_nunca_toman_el_mismo_trabajo() {
    let Some(pool) = pool_migrado().await else { return };
    let _c = CANDADO.lock().await;
    vaciar_cola(&pool).await;
    let e = empresa(&pool).await;
    let reloj = RelojDePrueba::nuevo();
    let s = Arc::new(servicio(&pool, &reloj));
    let mut esperados = HashSet::new();
    for n in 0..24 {
        esperados.insert(s.encolar(pedido(e, &format!("p-{n}"))).await.unwrap().valor());
    }
    // Ocho tomadores compiten por los 24 hasta vaciar la cola.
    let tomadores: Vec<_> = (0..8)
        .map(|_| {
            let s = Arc::clone(&s);
            tokio::spawn(async move {
                let mut mios: Vec<TrabajoTomado> = Vec::new();
                while let Some(t) = s.tomar_siguiente().await.unwrap() {
                    mios.push(t);
                }
                mios
            })
        })
        .collect();
    let mut tomados = Vec::new();
    for t in tomadores {
        tomados.extend(t.await.unwrap());
    }
    let ids: HashSet<Uuid> = tomados.iter().map(|t| t.id.valor()).collect();
    assert_eq!(tomados.len(), 24, "cada trabajo se toma exactamente una vez");
    assert_eq!(ids, esperados);
    assert!(tomados.iter().all(|t| t.intento == 1));
}

#[tokio::test]
async fn un_arriendo_vencido_se_retoma_y_al_pasar_el_tope_falla_sin_volver_a_ofrecerse() {
    let Some(pool) = pool_migrado().await else { return };
    let _c = CANDADO.lock().await;
    vaciar_cola(&pool).await;
    let e = empresa(&pool).await;
    let reloj = RelojDePrueba::nuevo();
    let s = servicio(&pool, &reloj);
    let id = s.encolar(pedido(e, "pub-1")).await.unwrap();
    let vuelta = (TIEMPO + MARGEN_DEL_ARRIENDO).as_secs() as i64;

    let t1 = s.tomar_siguiente().await.unwrap().unwrap();
    // Mientras el arriendo no vence, nadie más lo recibe.
    reloj.avanzar(vuelta - 1);
    assert_eq!(s.tomar_siguiente().await.unwrap(), None);
    reloj.avanzar(1);
    let t2 = s.tomar_siguiente().await.unwrap().unwrap();
    assert_eq!((t2.id, t2.intento), (id, 2));
    // El primero, que se había caído, vuelve tarde y no puede registrar nada: el intento ya no es el suyo.
    s.terminar(&t1, "{\"tarde\":true}".into()).await.unwrap();
    assert_eq!(fila(&pool, e, id.valor()).await.estado, "en_curso");

    reloj.avanzar(vuelta);
    let t3 = s.tomar_siguiente().await.unwrap().unwrap();
    assert_eq!(t3.intento, 3);
    reloj.avanzar(vuelta);
    // Ya se retomó dos veces (el tope): ahora pasa a fallido y no se ofrece.
    assert_eq!(s.tomar_siguiente().await.unwrap(), None);
    let f = fila(&pool, e, id.valor()).await;
    assert_eq!(
        (
            f.estado.as_str(),
            f.abandonos,
            f.motivo_fallo.as_deref(),
            f.tiene_arriendo,
            f.tiene_fin
        ),
        ("fallido", 2, Some("otro"), false, true)
    );
}

#[tokio::test]
async fn esperar_cupo_no_se_toma_antes_de_su_hora_y_despues_vuelve_sin_gastar_abandonos() {
    let Some(pool) = pool_migrado().await else { return };
    let _c = CANDADO.lock().await;
    vaciar_cola(&pool).await;
    let e = empresa(&pool).await;
    let reloj = RelojDePrueba::nuevo();
    let s = servicio(&pool, &reloj);
    let id = s.encolar(pedido(e, "pub-1")).await.unwrap();
    let t = s.tomar_siguiente().await.unwrap().unwrap();
    let hasta = comun::RelojDePrueba::nuevo();
    hasta.avanzar(3600);
    let hasta = ia_application::Reloj::ahora(&hasta);
    s.esperar_cupo(&t, hasta).await.unwrap();
    let f = fila(&pool, e, id.valor()).await;
    assert_eq!(
        (f.estado.as_str(), f.tiene_espera, f.tiene_arriendo),
        ("espera_cupo", true, false)
    );

    reloj.avanzar(3500);
    assert_eq!(
        s.tomar_siguiente().await.unwrap(),
        None,
        "todavía no vuelve el cupo"
    );
    reloj.avanzar(200);
    let otra = s.tomar_siguiente().await.unwrap().unwrap();
    assert_eq!((otra.id, otra.intento), (id, 2));
    let f = fila(&pool, e, id.valor()).await;
    assert_eq!(
        (f.estado.as_str(), f.abandonos, f.tiene_espera),
        ("en_curso", 0, false)
    );
    // El intento viejo ya no sirve para dejarlo esperando de nuevo.
    s.esperar_cupo(&t, hasta).await.unwrap();
    assert_eq!(fila(&pool, e, id.valor()).await.estado, "en_curso");
}

#[tokio::test]
async fn terminar_y_fallar_guardan_su_resultado_y_un_final_no_se_vuelve_a_tomar() {
    let Some(pool) = pool_migrado().await else { return };
    let _c = CANDADO.lock().await;
    vaciar_cola(&pool).await;
    let e = empresa(&pool).await;
    let reloj = RelojDePrueba::nuevo();
    let s = servicio(&pool, &reloj);
    let (a, b) = (
        s.encolar(pedido(e, "ok")).await.unwrap(),
        s.encolar(pedido(e, "mal")).await.unwrap(),
    );
    let ta = s.tomar_siguiente().await.unwrap().unwrap();
    reloj.avanzar(1);
    let tb = s.tomar_siguiente().await.unwrap().unwrap();
    s.terminar(&ta, "{\"publicacion\": \"lista\"}".into())
        .await
        .unwrap();
    s.fallar(&tb, MotivoFallo::SesionVencida).await.unwrap();

    let fa = fila(&pool, e, a.valor()).await;
    assert_eq!(
        (fa.estado.as_str(), fa.tiene_arriendo, fa.tiene_fin),
        ("terminado", false, true)
    );
    let fb = fila(&pool, e, b.valor()).await;
    assert_eq!(
        (fb.estado.as_str(), fb.motivo_fallo.as_deref(), fb.tiene_fin),
        ("fallido", Some("sesion_vencida"), true)
    );
    let mut tx = plataforma::bd::transaccion_de(&pool, e).await.unwrap();
    let resultado: String = sqlx::query_scalar("SELECT resultado::text FROM ia.ia_trabajos WHERE id = $1")
        .bind(a.valor())
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    assert!(resultado.contains("lista"));
    // Un final no cambia: ni se puede terminar de nuevo ni se vuelve a ofrecer.
    reloj.avanzar(100_000);
    assert_eq!(s.tomar_siguiente().await.unwrap(), None);
    s.fallar(&ta, MotivoFallo::Otro).await.unwrap();
    assert_eq!(fila(&pool, e, a.valor()).await.estado, "terminado");
}

#[tokio::test]
async fn una_empresa_no_ve_ni_toca_los_trabajos_de_otra() {
    let Some(pool) = pool_migrado().await else { return };
    let _c = CANDADO.lock().await;
    vaciar_cola(&pool).await;
    let (a, b) = (empresa(&pool).await, empresa(&pool).await);
    let reloj = RelojDePrueba::nuevo();
    let s = servicio(&pool, &reloj);
    let id = s.encolar(pedido(a, "pub-1")).await.unwrap();
    assert_eq!(filas_vistas_por(&pool, a, "ia_trabajos").await, 1);
    assert_eq!(filas_vistas_por(&pool, b, "ia_trabajos").await, 0);

    // Desde la empresa B no se puede actualizar ni leer el trabajo de A (0 filas), ni insertar a nombre de A.
    let mut tx = plataforma::bd::transaccion_de(&pool, b).await.unwrap();
    let tocadas =
        sqlx::query("UPDATE ia.ia_trabajos SET estado = 'cancelado', terminado_en = now() WHERE id = $1")
            .bind(id.valor())
            .execute(&mut *tx)
            .await
            .unwrap()
            .rows_affected();
    assert_eq!(tocadas, 0);
    let insertar = sqlx::query(
        "INSERT INTO ia.ia_trabajos (empresa_id, tarea, publicacion_id, clave, entrada)
         VALUES ($1, 'texto', $2, 'intruso', '{}'::jsonb)",
    )
    .bind(a.valor())
    .bind(Uuid::new_v4())
    .execute(&mut *tx)
    .await;
    assert!(
        es_codigo(&insertar.unwrap_err(), "42501"),
        "la política WITH CHECK debe negarlo"
    );
    drop(tx);

    // El trabajador no puede insertar: sus políticas son solo de ver y actualizar.
    let mut tx = pool.begin().await.unwrap();
    sqlx::query("SELECT set_config('app.trabajador', 'ia', true)")
        .execute(&mut *tx)
        .await
        .unwrap();
    let insertar = sqlx::query(
        "INSERT INTO ia.ia_trabajos (empresa_id, tarea, publicacion_id, clave, entrada)
         VALUES ($1, 'texto', $2, 'del-trabajador', '{}'::jsonb)",
    )
    .bind(a.valor())
    .bind(Uuid::new_v4())
    .execute(&mut *tx)
    .await;
    assert!(es_codigo(&insertar.unwrap_err(), "42501"));
    drop(tx);

    // Registrar el resultado con la empresa equivocada tampoco toca nada.
    let t = s.tomar_siguiente().await.unwrap().unwrap();
    let ajeno = TrabajoTomado {
        empresa: b,
        ..t.clone()
    };
    s.terminar(&ajeno, "{}".into()).await.unwrap();
    assert_eq!(fila(&pool, a, id.valor()).await.estado, "en_curso");
    s.terminar(&t, "{}".into()).await.unwrap();
    assert_eq!(fila(&pool, a, id.valor()).await.estado, "terminado");
}

#[tokio::test]
async fn el_reloj_del_sistema_tambien_arma_el_servicio_real() {
    let Some(pool) = pool_migrado().await else { return };
    let _c = CANDADO.lock().await;
    vaciar_cola(&pool).await;
    let e = empresa(&pool).await;
    let cola = EscrituraTrabajosPg::nuevo(pool.clone());
    let s = ServicioColaIa::nuevo(cola.clone(), cola, RelojDelSistema, config());
    let id = s.encolar(pedido(e, "real")).await.unwrap();
    let t = s.tomar_siguiente().await.unwrap().unwrap();
    assert_eq!(t.id, id);
    s.terminar(&t, "{}".into()).await.unwrap();
    assert_eq!(fila(&pool, e, id.valor()).await.estado, "terminado");
}
