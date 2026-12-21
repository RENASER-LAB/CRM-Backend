//! Recuperación de registros de landing con PostgreSQL de prueba (024-R39).
#![allow(clippy::unwrap_used)]

use kernel::EmpresaId;
use plataforma::bd;
use sqlx::PgPool;
use time::{Duration, OffsetDateTime};
use uuid::Uuid;
use webhooks_api::{ColaDeSalida, EventoSalida, TipoSalida};
use webhooks_application::ColaDelTrabajador;
use webhooks_outbound::ColaDeSalidaPg;

/// Migra con el dueño y devuelve el pool de la app, sujeto a la seguridad por empresa.
async fn pool_migrado() -> Option<PgPool> {
    let (Ok(url), Ok(migraciones)) = (
        std::env::var("TEST_DATABASE_URL"),
        std::env::var("TEST_DATABASE_URL_MIGRACIONES"),
    ) else {
        assert!(std::env::var("EXIGIR_BD").is_err(), "faltan las URL de prueba");
        return None;
    };
    let dueno = bd::conectar_para_migrar(&migraciones).await.unwrap();
    bd::migrar(
        &dueno,
        empresas_outbound::migraciones(),
        empresas_outbound::ESQUEMA,
    )
    .await
    .unwrap();
    bd::migrar(
        &dueno,
        webhooks_outbound::migraciones(),
        webhooks_outbound::ESQUEMA,
    )
    .await
    .unwrap();
    dueno.close().await;
    Some(bd::conectar(&url, 3).await.unwrap())
}

/// Crea una empresa propia para que el receptor y el trabajador compartan solo esta recuperación.
async fn registro(pool: &PgPool) -> EventoSalida {
    let id = Uuid::now_v7();
    let empresa =
        sqlx::query_scalar("INSERT INTO empresas.empresas (nombre, slug) VALUES ('Prueba', $1) RETURNING id")
            .bind(format!("cola-{}", &id.simple().to_string()[16..]))
            .fetch_one(pool)
            .await
            .unwrap();
    EventoSalida {
        empresa: EmpresaId::desde(empresa),
        tipo: TipoSalida::RegistroCompleto,
        entidad: id,
        contenido: r#"{"telefono":"X"}"#.into(),
        espera_segundos: 0,
    }
}

/// Compara el intento y el vencimiento con los que dejó el segundo trabajador.
async fn verificar_arriendo(pool: &PgPool, e: &EventoSalida, vence: OffsetDateTime) {
    let mut tx = bd::transaccion_de(pool, e.empresa).await.unwrap();
    let vigente: bool = sqlx::query_scalar(
        "SELECT intentos = 2 AND enviado_en IS NULL AND error IS NULL AND contenido = $2::text::jsonb
         AND proximo_intento_en IS NOT DISTINCT FROM $3
         FROM webhooks.eventos_salida WHERE entidad_id = $1 AND tipo = 'registro_completo'",
    )
    .bind(e.entidad)
    .bind(&e.contenido)
    .bind(vence)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    assert!(vigente, "un intento vencido modificó el arriendo posterior");
}

/// Adelanta el reloj sin dormir y ensaya las tres respuestas tardías contra el mismo segundo intento.
#[tokio::test]
async fn un_trabajador_vencido_no_puede_reprogramar_ni_cerrar_el_intento_vigente() {
    // Aceptación: 024-A61
    let Some(pool) = pool_migrado().await else { return };
    let e = registro(&pool).await;
    let cola = ColaDeSalidaPg::nuevo(pool.clone());
    assert!(cola.encolar(&e).await.unwrap());
    let tipos = &[e.tipo];
    let plazo = Duration::minutes(5);
    let ahora = OffsetDateTime::now_utc() + Duration::seconds(1);
    let a = cola.tomar(tipos, 1, ahora, plazo).await.unwrap().pop().unwrap();
    assert_eq!(a.entidad, e.entidad);
    assert!(cola.tomar(tipos, 1, ahora, plazo).await.unwrap().is_empty());
    let b = cola
        .tomar(tipos, 1, ahora + plazo, plazo)
        .await
        .unwrap()
        .pop()
        .unwrap();
    assert_eq!((a.id, a.intentos, b.intentos), (b.id, 1, 2));
    let vence = ahora + plazo + plazo;

    cola.reintentar(&a, ahora).await.unwrap();
    verificar_arriendo(&pool, &e, vence).await;
    cola.imposible(&a, "fallo", "{}").await.unwrap();
    verificar_arriendo(&pool, &e, vence).await;
    cola.hecho(&a, "{}", ahora).await.unwrap();
    verificar_arriendo(&pool, &e, vence).await;

    cola.cerrar(&e, "{}", Some("registro_nuevo")).await.unwrap();
    verificar_arriendo(&pool, &e, vence).await;

    cola.hecho(&b, "{}", ahora + plazo).await.unwrap();
    assert_eq!(
        cola.recuperacion(e.empresa, e.entidad).await.unwrap().as_deref(),
        Some("{}")
    );
    assert!(!cola.encolar(&e).await.unwrap(), "un éxito sigue cerrado");
}

/// Tras el 409, un nuevo envío puede ocupar la clave y un cierre tardío del rechazado ya no lo afecta.
#[tokio::test]
async fn solo_registro_nuevo_libera_la_clave_para_otro_envio() {
    // Aceptación: 024-A59
    let Some(pool) = pool_migrado().await else { return };
    let mut e = registro(&pool).await;
    e.espera_segundos = 3600;
    let cola = ColaDeSalidaPg::nuevo(pool);
    let rechazado = EventoSalida {
        contenido: r#"{"telefono":"Y"}"#.into(),
        ..e.clone()
    };
    assert!(cola.encolar(&rechazado).await.unwrap());
    assert!(!cola.encolar(&e).await.unwrap(), "el pendiente se conserva");
    cola.cerrar(&rechazado, "{}", Some("registro_nuevo"))
        .await
        .unwrap();
    assert!(cola.encolar(&e).await.unwrap());
    cola.cerrar(&rechazado, "{}", Some("registro_nuevo"))
        .await
        .unwrap();
    let vigente = cola.recuperacion(e.empresa, e.entidad).await.unwrap().unwrap();
    assert!(vigente.contains('X') && !vigente.contains('Y'));
    cola.cerrar(&e, "{}", Some("tope_de_intentos")).await.unwrap();
    assert!(!cola.encolar(&e).await.unwrap(), "el tope es definitivo");
    assert_eq!(
        cola.recuperacion(e.empresa, e.entidad).await.unwrap().as_deref(),
        Some("{}")
    );
}

#[path = "cola_pg/avisos.rs"]
mod avisos;
