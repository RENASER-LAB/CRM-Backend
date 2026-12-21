//! Mirar un trabajo de la cola con PostgreSQL 18 de prueba: cada estado con lo que le toca (hora de vuelta si espera cupo,
//! motivo si falló), con su entrada (solo para quien encoló) y sin su resultado, y la seguridad por fila (un trabajo de otra empresa no se ve). Spec 012.
//!
//! Necesita `TEST_DATABASE_URL` y `TEST_DATABASE_URL_MIGRACIONES`; sin ellas se salta, salvo con `EXIGIR_BD=1`. Toma el mismo
//! candado que las pruebas de la cola: `tomar_siguiente` ve los trabajos de todas las empresas.
#![allow(clippy::unwrap_used)]

mod comun;

use comun::{RelojDePrueba, empresa, marca, persona, pool_migrado, publicacion_con_lamina};
use ia_api::{
    ColaIa, ConsultaTrabajosIa, EstadoDeTrabajo, MotivoFallo, NuevoTrabajo, Tarea, TrabajoId,
    VincularPublicacion,
};
use ia_application::{ConfigCola, MARGEN_DEL_ARRIENDO, ServicioColaIa, ServicioConsultasTrabajos};
use ia_domain::Topes;
use ia_outbound::{EscrituraTrabajosPg, LecturaIaPg};
use sqlx::PgPool;
use std::num::NonZeroU16;
use std::time::Duration;
use uuid::Uuid;

const TIEMPO: Duration = Duration::from_secs(600);

/// Una prueba a la vez en este proceso: comparten la cola global.
static CANDADO: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// Cancela lo que quede vivo en la cola de pruebas anteriores, como trabajador.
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

#[tokio::test]
async fn un_trabajo_se_ve_en_cada_estado_con_lo_que_le_toca_y_con_su_entrada_para_quien_encolo() {
    let Some(pool) = pool_migrado().await else { return };
    let _c = CANDADO.lock().await;
    vaciar_cola(&pool).await;
    let e = empresa(&pool).await;
    let reloj = RelojDePrueba::nuevo();
    let topes = Topes::nuevos(NonZeroU16::new(10).unwrap(), TIEMPO, 4).unwrap();
    let config = ConfigCola::nueva(TIEMPO + MARGEN_DEL_ARRIENDO, &topes, 2).unwrap();
    let cola = EscrituraTrabajosPg::nuevo(pool.clone());
    let servicio = ServicioColaIa::nuevo(cola.clone(), cola, reloj.clone(), config);
    let consultas = ServicioConsultasTrabajos::nuevo(LecturaIaPg::nuevo(pool.clone()));

    let id = servicio
        .encolar(NuevoTrabajo {
            empresa: e,
            tarea: Tarea::Texto,
            clave: "publicacion:ver-1".into(),
            entrada: r#"{"tema": "datos privados de Juana"}"#.into(),
        })
        .await
        .unwrap();

    let ver = || async { consultas.ver(e, id).await.unwrap().expect("el trabajo existe") };
    let v = ver().await;
    assert_eq!(
        (v.id, v.tarea, v.publicacion, v.estado, v.vuelve_en, v.motivo),
        (id, Tarea::Texto, None, EstadoDeTrabajo::EnCola, None, None)
    );
    // Spec 019: la vista trae la entrada tal como se encoló, para que quien encoló lea de ahí lo suyo (la marca del pedido).
    assert!(v.entrada.contains("datos privados de Juana"));

    let tomado = servicio.tomar_siguiente().await.unwrap().unwrap();
    assert_eq!(ver().await.estado, EstadoDeTrabajo::EnCurso);

    let hasta = reloj_mas(&reloj, 3600);
    servicio.esperar_cupo(&tomado, hasta).await.unwrap();
    let v = ver().await;
    assert_eq!(v.estado, EstadoDeTrabajo::EsperaCupo);
    assert_eq!(
        v.vuelve_en.map(|h| h.unix_timestamp()),
        Some(hasta.unix_timestamp())
    );

    reloj.avanzar(3601);
    let tomado = servicio.tomar_siguiente().await.unwrap().unwrap();
    servicio.fallar(&tomado, MotivoFallo::LimitePlan).await.unwrap();
    let v = ver().await;
    assert_eq!(
        (v.estado, v.motivo, v.vuelve_en),
        (EstadoDeTrabajo::Fallido, Some(MotivoFallo::LimitePlan), None)
    );

    let otro = servicio
        .encolar(NuevoTrabajo {
            empresa: e,
            tarea: Tarea::Texto,
            clave: "publicacion:ver-2".into(),
            entrada: "{}".into(),
        })
        .await
        .unwrap();
    let tomado = servicio.tomar_siguiente().await.unwrap().unwrap();
    // Terminado y conectado con su publicación (lo hace la entrega): la vista la trae; antes de conectarla, no.
    let publicacion = publicacion_con_lamina(&pool, e, marca(&pool, e).await, persona(&pool).await).await;
    assert_eq!(consultas.ver(e, otro).await.unwrap().unwrap().publicacion, None);
    servicio.vincular_publicacion(e, otro, publicacion).await.unwrap();
    servicio.terminar(&tomado, "{}".into()).await.unwrap();
    let v = consultas.ver(e, otro).await.unwrap().unwrap();
    assert_eq!(
        (v.estado, v.motivo, v.publicacion),
        (EstadoDeTrabajo::Terminado, None, Some(publicacion))
    );
}

/// La hora del reloj de la prueba más `segundos`.
fn reloj_mas(reloj: &RelojDePrueba, segundos: i64) -> time::OffsetDateTime {
    use ia_application::Reloj;
    reloj.ahora() + time::Duration::seconds(segundos)
}

#[tokio::test]
async fn el_trabajo_de_otra_empresa_o_inexistente_no_se_ve() {
    let Some(pool) = pool_migrado().await else { return };
    let _c = CANDADO.lock().await;
    vaciar_cola(&pool).await;
    let (a, b) = (empresa(&pool).await, empresa(&pool).await);
    let topes = Topes::nuevos(NonZeroU16::new(10).unwrap(), TIEMPO, 4).unwrap();
    let config = ConfigCola::nueva(TIEMPO + MARGEN_DEL_ARRIENDO, &topes, 2).unwrap();
    let cola = EscrituraTrabajosPg::nuevo(pool.clone());
    let servicio = ServicioColaIa::nuevo(cola.clone(), cola, RelojDePrueba::nuevo(), config);
    let consultas = ServicioConsultasTrabajos::nuevo(LecturaIaPg::nuevo(pool.clone()));
    let id = servicio
        .encolar(NuevoTrabajo {
            empresa: a,
            tarea: Tarea::Texto,
            clave: "publicacion:ajeno".into(),
            entrada: "{}".into(),
        })
        .await
        .unwrap();
    assert!(consultas.ver(a, id).await.unwrap().is_some());
    // Con el id correcto pero desde otra empresa: la seguridad por fila lo oculta (y también el filtro de la consulta).
    assert!(consultas.ver(b, id).await.unwrap().is_none());
    assert!(
        consultas
            .ver(a, TrabajoId::desde(Uuid::new_v4()))
            .await
            .unwrap()
            .is_none()
    );
}
