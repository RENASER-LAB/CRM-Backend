//! La cola del trabajador en PostgreSQL: dos tomas a la vez no toman la misma producción, una con el arriendo vencido se
//! retoma, y el avance solo se guarda mientras la producción siga siendo del trabajador.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod comun_pg;

use comun_pg::{empresa, guardada, marca, pool_migrado};
use plataforma::bd::transaccion_de;
use studios_application::ports::outbound::{
    Arriendo, BuscarProduccion, ColaProducciones, EscribirProducciones,
};
use studios_domain::Etapa;
use studios_outbound::{ColaProduccionesPg, EscrituraProduccionesPg};
use time::{Duration, OffsetDateTime};

/// La cola es de toda la base: estas pruebas la vacían, así que corren una detrás de otra.
static EN_SERIE: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

#[tokio::test]
async fn dos_trabajadores_a_la_vez_no_toman_la_misma_produccion() {
    // Aceptación: 041-R11
    // Seguridad: dos trabajadores no procesan lo mismo
    let _serie = EN_SERIE.lock().await;
    let Some(pool) = pool_migrado().await else { return };
    let e = empresa(&pool).await;
    let m = marca(&pool, e).await;
    // Vacía la cola de otras pruebas: toma todo lo pendiente antes de crear las dos de esta.
    let cola = ColaProduccionesPg::nuevo(pool.clone());
    let ahora = OffsetDateTime::now_utc();
    while cola
        .tomar_siguiente(ahora, ahora + Duration::minutes(10))
        .await
        .unwrap()
        .is_some()
    {}
    let (a, b) = (guardada(&pool, e, m).await, guardada(&pool, e, m).await);
    let (c1, c2) = (cola.clone(), cola.clone());
    let hasta = ahora + Duration::minutes(10);
    let (x, y) = tokio::join!(c1.tomar_siguiente(ahora, hasta), c2.tomar_siguiente(ahora, hasta));
    let (x, y) = (x.unwrap().unwrap(), y.unwrap().unwrap());
    assert_ne!(x.id(), y.id(), "cada trabajador toma una distinta");
    assert!([a, b].contains(&x.id()) && [a, b].contains(&y.id()));
    assert_eq!((x.intento(), x.estado().como_texto()), (1, "procesando"));
    assert_eq!(x.materiales().len(), 1, "la toma trae sus materiales");
    assert!(
        cola.tomar_siguiente(ahora, hasta).await.unwrap().is_none(),
        "ya no queda nada listo"
    );
}

#[tokio::test]
async fn una_produccion_con_el_arriendo_vencido_se_retoma_y_el_dueno_viejo_ya_no_guarda() {
    // Aceptación: 041-R11
    let _serie = EN_SERIE.lock().await;
    let Some(pool) = pool_migrado().await else { return };
    let e = empresa(&pool).await;
    let m = marca(&pool, e).await;
    let cola = ColaProduccionesPg::nuevo(pool.clone());
    let ahora = OffsetDateTime::now_utc();
    while cola
        .tomar_siguiente(ahora, ahora + Duration::minutes(10))
        .await
        .unwrap()
        .is_some()
    {}
    let id = guardada(&pool, e, m).await;
    let mut primera = cola
        .tomar_siguiente(ahora, ahora + Duration::minutes(1))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(primera.id(), id);
    // Con el arriendo vigente nadie más la toma; vencido, otro trabajador la retoma con intento 2.
    assert!(
        cola.tomar_siguiente(ahora, ahora + Duration::minutes(1))
            .await
            .unwrap()
            .is_none()
    );
    let despues = ahora + Duration::minutes(5);
    let mut segunda = loop {
        let x = cola
            .tomar_siguiente(despues, despues + Duration::minutes(1))
            .await
            .unwrap()
            .unwrap();
        if x.id() == id {
            break x;
        }
    };
    assert_eq!((segunda.id(), segunda.intento()), (id, 2));
    // El primer trabajador, con el intento viejo, ya no puede guardar; el segundo sí.
    primera.avanzar_a(Etapa::Planear).unwrap();
    assert!(
        !cola
            .guardar_avance(&primera, Arriendo::Renovar(despues), None)
            .await
            .unwrap()
    );
    segunda.avanzar_a(Etapa::Planear).unwrap();
    assert!(
        cola.guardar_avance(&segunda, Arriendo::Renovar(despues + Duration::minutes(1)), None)
            .await
            .unwrap()
    );
}

#[tokio::test]
async fn si_la_cancelan_el_trabajador_deja_de_poder_guardar_y_la_espera_la_oculta_de_la_cola() {
    // Aceptación: 041-R11
    let _serie = EN_SERIE.lock().await;
    let Some(pool) = pool_migrado().await else { return };
    let e = empresa(&pool).await;
    let m = marca(&pool, e).await;
    let cola = ColaProduccionesPg::nuevo(pool.clone());
    let ahora = OffsetDateTime::now_utc();
    while cola
        .tomar_siguiente(ahora, ahora + Duration::minutes(10))
        .await
        .unwrap()
        .is_some()
    {}
    let id = guardada(&pool, e, m).await;
    let mut p = cola
        .tomar_siguiente(ahora, ahora + Duration::minutes(10))
        .await
        .unwrap()
        .unwrap();
    // En espera de cupo: vuelve a pendiente y no se toma hasta su hora.
    p.esperar().unwrap();
    assert!(
        cola.guardar_avance(&p, Arriendo::Esperar(ahora + Duration::minutes(5)), None)
            .await
            .unwrap()
    );
    assert!(
        cola.tomar_siguiente(ahora, ahora + Duration::minutes(1))
            .await
            .unwrap()
            .is_none()
    );
    let despues = ahora + Duration::minutes(6);
    // Toma en orden hasta dar con la suya: puede haber restos vencidos de otras pruebas.
    let mut otra = loop {
        let x = cola
            .tomar_siguiente(despues, despues + Duration::minutes(10))
            .await
            .unwrap()
            .unwrap();
        if x.id() == id {
            break x;
        }
    };
    // La persona la cancela mientras el trabajador la tiene.
    let repo = EscrituraProduccionesPg::nuevo(pool.clone());
    let mut vista = studios_application::ports::outbound::BuscarProduccion::buscar(&repo, e, id)
        .await
        .unwrap()
        .unwrap();
    vista.cancelar().unwrap();
    repo.cambiar(&vista, vista.version(), None, &comun_pg::auditoria())
        .await
        .unwrap();
    otra.avanzar_a(Etapa::Planear).unwrap();
    assert!(
        !cola
            .guardar_avance(&otra, Arriendo::Renovar(despues), None)
            .await
            .unwrap(),
        "ya no es suya"
    );
    let estado: String = sqlx::query_scalar("SELECT estado FROM studios.producciones WHERE id = $1")
        .bind(id)
        .fetch_one(&mut *transaccion_de(&pool, e).await.unwrap())
        .await
        .unwrap();
    assert_eq!(estado, "cancelada");
}

#[tokio::test]
async fn los_reintentos_se_guardan_en_la_base_y_devolver_los_pone_en_cero() {
    // Aceptación: 041-R9
    let _serie = EN_SERIE.lock().await;
    let Some(pool) = pool_migrado().await else { return };
    let e = empresa(&pool).await;
    let m = marca(&pool, e).await;
    let cola = ColaProduccionesPg::nuevo(pool.clone());
    let repo = EscrituraProduccionesPg::nuevo(pool.clone());
    let ahora = OffsetDateTime::now_utc();
    while cola
        .tomar_siguiente(ahora, ahora + Duration::minutes(10))
        .await
        .unwrap()
        .is_some()
    {}
    let id = guardada(&pool, e, m).await;
    let mut p = loop {
        let x = cola
            .tomar_siguiente(ahora, ahora + Duration::minutes(10))
            .await
            .unwrap()
            .unwrap();
        if x.id() == id {
            break x;
        }
    };
    assert_eq!(p.id(), id);
    // Un servicio falló: gasta un reintento y vuelve a la cola con espera.
    p.reintentar().unwrap();
    p.esperar().unwrap();
    assert!(
        cola.guardar_avance(&p, Arriendo::Esperar(ahora + Duration::minutes(5)), None)
            .await
            .unwrap()
    );
    let leida = repo.buscar(e, id).await.unwrap().unwrap();
    assert_eq!(leida.reintentos(), 1, "el reintento quedó en la base");
    // Otro reintento y la producción llega a revisión: devolverla los pone en cero.
    let despues = ahora + Duration::minutes(6);
    // La cola es de toda la base: otras pruebas en paralelo pueden tener producciones pendientes, así que se toma hasta dar con la mía.
    let mut p = loop {
        let x = cola
            .tomar_siguiente(despues, despues + Duration::minutes(10))
            .await
            .unwrap()
            .unwrap();
        if x.id() == id {
            break x;
        }
    };
    assert_eq!(p.reintentos(), 1);
    p.enviar_a_revision("e/p/1.mp4".into()).unwrap();
    assert!(cola.guardar_avance(&p, Arriendo::Soltar, None).await.unwrap());
    let mut en_revision = repo.buscar(e, id).await.unwrap().unwrap();
    let version = en_revision.version();
    en_revision.devolver("otra vez").unwrap();
    let a = comun_pg::auditoria();
    repo.cambiar(&en_revision, version, None, &a).await.unwrap();
    assert_eq!(repo.buscar(e, id).await.unwrap().unwrap().reintentos(), 0);
}
