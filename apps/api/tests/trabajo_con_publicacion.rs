//! Issue #54: el trabajo de IA de una publicación nace sin publicación (`ia_trabajos.publicacion_id` vacío, de `para = 'publicacion'`),
//! y se conecta de verdad cuando la entrega la crea: el trabajador vincula el trabajo con la publicación que acaba de guardar. Contra
//! PostgreSQL de prueba, con el pedido real por HTTP, la cola real de `ia_trabajos` y el trabajador `Procesador`; solo el productor
//! es un doble (entrega una publicación real con el id que reservó el pedido, o falla), porque producir de punta a punta necesita
//! un modelo (eso es del E2E). Aceptación 54-A1 (nace vacío), 54-A2 (entregado queda con su publicación), 54-A3 (la entrega que falla
//! queda vacía y sin publicación).
//!
//! Los casos toman pedidos de la cola completa, así que corren de a uno (un candado). Necesitan `TEST_DATABASE_URL` y
//! `TEST_DATABASE_URL_MIGRACIONES`; sin ellas se saltan, salvo con `EXIGIR_BD=1`.
#![allow(clippy::unwrap_used)]

mod comun;
mod comun_pub;

use axum::Router;
use axum::http::{Method, StatusCode};
use comun::app_con;
use comun_pub::{Escenario, escenario, pedido_imagen, pedir_con_id, publicacion};
use ia_application::{ConfigCola, MARGEN_DEL_ARRIENDO, ServicioColaIa};
use ia_domain::Topes as TopesIa;
use ia_outbound::{EscrituraTrabajosPg, RelojDelSistema};
use kernel::{Actor, EmpresaId, ErrorAlmacen, Membresia, Permiso, UsuarioId};
use plataforma::bd::transaccion_de;
use publicaciones_application::ports::outbound::{
    AvisarCoordinacion, EstadoDeEmpresa, GuardarPublicacion, MotivoAviso, PublicacionId, Reloj, ResolverActor,
};
use publicaciones_application::use_cases::{
    EntradaTrabajo, ErrorProducir, Procesador, Producida, ProducirPublicacion, ResultadoProcesar,
};
use publicaciones_outbound::{ColaPedidosIa, EscrituraPublicacionesPg};
use sqlx::PgPool;
use std::num::NonZeroU16;
use std::time::Duration;
use time::OffsetDateTime;
use uuid::Uuid;

/// Un caso a la vez: todos toman pedidos de la misma cola.
static CANDADO: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// Quien pidió todavía puede pedir: el actor de cualquier persona, con un rol que tiene el permiso en la empresa dada. Los
/// pedidos de otras empresas que queden en la cola se cierran negados.
struct ActorQuePuede(EmpresaId);

impl ResolverActor for ActorQuePuede {
    async fn actor_de(&self, usuario: Uuid) -> Result<Option<Actor>, ErrorAlmacen> {
        Ok(Some(Actor {
            usuario: Some(UsuarioId::desde(usuario)),
            admin_plataforma: false,
            membresias: vec![Membresia {
                empresa: self.0,
                rol: "Marketing".into(),
                permisos: vec![Permiso::PublicacionesPedir],
                activa: true,
                marcas: None,
            }],
        }))
    }
}

/// La empresa del trabajo está activa siempre: el caso solo mira la cola.
struct EmpresaActiva;

impl EstadoDeEmpresa for EmpresaActiva {
    async fn esta_activa(&self, _: EmpresaId) -> Result<Option<bool>, ErrorAlmacen> {
        Ok(Some(true))
    }
}

/// Nadie recibe avisos en estos casos.
struct SinAvisos;

impl AvisarCoordinacion for SinAvisos {
    async fn avisar(&self, _: EmpresaId, _: MotivoAviso) -> Result<(), ErrorAlmacen> {
        Ok(())
    }
}

/// El reloj de pared.
struct RelojDePared;

impl Reloj for RelojDePared {
    fn ahora(&self) -> OffsetDateTime {
        OffsetDateTime::now_utc()
    }
}

/// El productor de mentira: con `entrega` guarda una publicación real con el id que reservó el pedido; sin ella falla antes de
/// guardar nada, como un pedido sin regla de red.
struct Productor {
    pool: PgPool,
    entrega: bool,
}

impl ProducirPublicacion for Productor {
    async fn producir(
        &self,
        empresa: EmpresaId,
        entrada: &EntradaTrabajo,
    ) -> Result<Producida, ErrorProducir> {
        if !self.entrega {
            return Err(ErrorProducir::SinReglaDeRed);
        }
        let mut nueva = publicacion(
            &self.pool,
            empresa,
            kernel::MarcaId::desde(entrada.marca),
            1,
            vec![],
        )
        .await;
        nueva.id = PublicacionId::desde(entrada.publicacion);
        nueva.autor = entrada.solicitado_por;
        assert!(
            EscrituraPublicacionesPg::nuevo(self.pool.clone())
                .guardar(&nueva)
                .await
                .unwrap()
        );
        Ok(Producida {
            publicacion: entrada.publicacion,
            formato: publicaciones_domain::Formato::Imagen,
            laminas: 1,
            avisos: vec![],
            pasos: 1,
            imagenes: 0,
        })
    }
}

/// La cola de pedidos sobre la cola real de IA.
type ColaReal = ColaPedidosIa<ServicioColaIa<EscrituraTrabajosPg, EscrituraTrabajosPg, RelojDelSistema>>;

/// El trabajador sobre la cola real de IA y el productor dado.
fn procesador(
    pool: &PgPool,
    empresa: EmpresaId,
    entrega: bool,
) -> Procesador<ColaReal, ActorQuePuede, EmpresaActiva, SinAvisos, Productor, RelojDePared> {
    let topes = TopesIa::nuevos(NonZeroU16::MIN, Duration::from_secs(1), 0).unwrap();
    let config = ConfigCola::nueva(MARGEN_DEL_ARRIENDO * 2, &topes, 3).unwrap();
    let cola = ColaPedidosIa::nuevo(ServicioColaIa::nuevo(
        EscrituraTrabajosPg::nuevo(pool.clone()),
        EscrituraTrabajosPg::nuevo(pool.clone()),
        RelojDelSistema,
        config,
    ));
    Procesador::nuevo(
        cola,
        ActorQuePuede(empresa),
        EmpresaActiva,
        SinAvisos,
        Productor {
            pool: pool.clone(),
            entrega,
        },
        RelojDePared,
        Duration::from_secs(3600),
    )
}

/// Pide una imagen como Marketing y devuelve (id del trabajo, id reservado en la entrada).
async fn pedir(app: &Router, pool: &PgPool, e: &Escenario) -> (Uuid, Uuid) {
    let id = format!("t54-{}", &Uuid::new_v4().simple().to_string()[..10]);
    let (s, cuerpo) = pedir_con_id(
        app,
        Some(&e.marketing),
        Method::POST,
        &e.ruta("/pedidos"),
        Some(pedido_imagen(e)),
        Some(&id),
    )
    .await;
    assert_eq!(s, StatusCode::ACCEPTED, "{cuerpo}");
    let trabajo: Uuid = cuerpo["trabajo"].as_str().unwrap().parse().unwrap();
    let mut tx = transaccion_de(pool, e.empresa_id()).await.unwrap();
    let reservado: Uuid =
        sqlx::query_scalar("SELECT (entrada->>'publicacion')::uuid FROM ia.ia_trabajos WHERE id = $1")
            .bind(trabajo)
            .fetch_one(&mut *tx)
            .await
            .unwrap();
    tx.rollback().await.unwrap();
    (trabajo, reservado)
}

/// (para, publicacion_id, estado) del trabajo, visto desde su empresa.
async fn del_trabajo(pool: &PgPool, e: &Escenario, trabajo: Uuid) -> (String, Option<Uuid>, String) {
    let mut tx = transaccion_de(pool, e.empresa_id()).await.unwrap();
    let fila = sqlx::query_as("SELECT para, publicacion_id, estado FROM ia.ia_trabajos WHERE id = $1")
        .bind(trabajo)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    tx.rollback().await.unwrap();
    fila
}

/// ¿Existe esa publicación en la empresa?
async fn existe(pool: &PgPool, e: &Escenario, publicacion: Uuid) -> bool {
    let mut tx = transaccion_de(pool, e.empresa_id()).await.unwrap();
    let n: i64 = sqlx::query_scalar("SELECT count(*) FROM publicaciones.publicaciones WHERE id = $1")
        .bind(publicacion)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    tx.rollback().await.unwrap();
    n == 1
}

/// Procesa hasta vaciar la cola (los pedidos de otras pruebas quedan cerrados) y devuelve lo que pasó.
async fn vaciar(pool: &PgPool, empresa: EmpresaId, entrega: bool) -> Vec<ResultadoProcesar> {
    let p = procesador(pool, empresa, entrega);
    let mut hechos = Vec::new();
    for _ in 0..500 {
        match p.procesar_siguiente().await.unwrap() {
            ResultadoProcesar::SinTrabajo => return hechos,
            otro => hechos.push(otro),
        }
    }
    // Si la cola no se vació, las aserciones del caso fallan con lo que sí pasó.
    hechos
}

/// 54-A1 y 54-A2: el trabajo nace de publicación y sin publicación; al entregarse queda con la que se creó, y quien pidió lo ve
/// por el id del trabajo con esa publicación.
#[tokio::test]
async fn el_trabajo_nace_sin_publicacion_y_al_entregar_queda_con_la_que_se_creo() {
    let _uno_a_la_vez = CANDADO.lock().await;
    let Some((app, pool)) = app_con(comun::keycloak().await).await else {
        return;
    };
    let e = escenario(&app).await;
    let (trabajo, reservado) = pedir(&app, &pool, &e).await;
    assert_eq!(
        del_trabajo(&pool, &e, trabajo).await,
        ("publicacion".to_owned(), None, "en_cola".to_owned()),
        "54-A1: nace de publicación y sin publicación"
    );
    assert!(!existe(&pool, &e, reservado).await);

    let hechos = vaciar(&pool, e.empresa_id(), true).await;
    assert!(
        hechos.contains(&ResultadoProcesar::Terminado {
            publicacion: reservado
        }),
        "{hechos:?}"
    );
    assert_eq!(
        del_trabajo(&pool, &e, trabajo).await,
        ("publicacion".to_owned(), Some(reservado), "terminado".to_owned()),
        "54-A2: queda con la publicación que se creó"
    );
    assert!(existe(&pool, &e, reservado).await);
    // La respuesta HTTP no cambia: se consulta por el id del trabajo y trae la publicación.
    let (s, v) = pedir_con_id(
        &app,
        Some(&e.marketing),
        Method::GET,
        &e.ruta(&format!("/pedidos/{trabajo}")),
        None,
        None,
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(
        (v["estado"].as_str(), v["publicacion"].as_str()),
        (Some("terminado"), Some(reservado.to_string().as_str()))
    );
}

/// 54-A3: un trabajo cuya entrega falla queda fallido, sin publicación y sin ninguna fila de publicación.
#[tokio::test]
async fn el_trabajo_cuya_entrega_falla_queda_sin_publicacion() {
    let _uno_a_la_vez = CANDADO.lock().await;
    let Some((app, pool)) = app_con(comun::keycloak().await).await else {
        return;
    };
    let e = escenario(&app).await;
    let (trabajo, reservado) = pedir(&app, &pool, &e).await;

    let hechos = vaciar(&pool, e.empresa_id(), false).await;
    assert!(
        hechos
            .iter()
            .any(|h| matches!(h, ResultadoProcesar::Fallido { .. })),
        "{hechos:?}"
    );
    assert_eq!(
        del_trabajo(&pool, &e, trabajo).await,
        ("publicacion".to_owned(), None, "fallido".to_owned())
    );
    assert!(!existe(&pool, &e, reservado).await);
    let (s, v) = pedir_con_id(
        &app,
        Some(&e.marketing),
        Method::GET,
        &e.ruta(&format!("/pedidos/{trabajo}")),
        None,
        None,
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert!(v["publicacion"].is_null(), "{v}");
}
