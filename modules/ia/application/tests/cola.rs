//! La cola de IA con la cola en memoria (que aplica las mismas transiciones del dominio): encolar sin duplicar, tomar con
//! arriendo, registrar solo con el intento vigente y esperar cupo (spec 012, T4).
#![allow(clippy::unwrap_used)]

mod comun;

use comun::{ColaEnMemoria, RelojFijo, empresa};
use ia_api::{ColaIa, ErrorVincular, MotivoFallo, NuevoTrabajo, Tarea, TrabajoId, VincularPublicacion};
use ia_application::{ConfigCola, ErrorConfigCola, MARGEN_DEL_ARRIENDO, ServicioColaIa};
use ia_domain::{EstadoTrabajo, Topes};
use kernel::ErrorAlmacen;
use std::num::NonZeroU16;
use std::time::Duration;
use uuid::Uuid;

type Servicio = ServicioColaIa<ColaEnMemoria, ColaEnMemoria, RelojFijo>;

const TIEMPO: Duration = Duration::from_secs(600);

fn topes() -> Topes {
    Topes::nuevos(NonZeroU16::new(10).unwrap(), TIEMPO, 4).unwrap()
}

fn config() -> ConfigCola {
    ConfigCola::nueva(TIEMPO + MARGEN_DEL_ARRIENDO, &topes(), 2).unwrap()
}

fn servicio() -> (Servicio, ColaEnMemoria, RelojFijo) {
    let (cola, reloj) = (ColaEnMemoria::default(), RelojFijo::default());
    (
        ServicioColaIa::nuevo(cola.clone(), cola.clone(), reloj.clone(), config()),
        cola,
        reloj,
    )
}

fn trabajo(clave: &str) -> NuevoTrabajo {
    NuevoTrabajo {
        empresa: empresa(),
        tarea: Tarea::Texto,
        clave: clave.into(),
        entrada: "{\"formato\":\"carrusel\"}".into(),
    }
}

#[tokio::test]
async fn encolar_deja_el_trabajo_en_cola_y_sin_publicacion() {
    let (s, cola, _) = servicio();
    let id = s.encolar(trabajo("pub-1")).await.unwrap();
    let t = cola.una();
    assert_eq!(t.estado(), EstadoTrabajo::EnCola);
    assert_eq!(t.intentos(), 0);
    assert_eq!(
        cola.publicacion_de(id.valor()),
        None,
        "54-A1: nace sin publicación"
    );
}

/// 54-A2 (servicio): vincular conecta una sola vez, repetirlo con la misma es éxito (un reintento no duplica) y con otra es
/// `YaVinculado`; un trabajo que no existe, o de otra empresa, es `TrabajoNoExiste`.
#[tokio::test]
async fn vincular_conecta_una_vez_es_idempotente_y_no_toca_trabajos_ajenos() {
    let (s, cola, _) = servicio();
    let id = s.encolar(trabajo("pub-1")).await.unwrap();
    let (a, b) = (Uuid::from_u128(500), Uuid::from_u128(501));
    s.vincular_publicacion(empresa(), id, a).await.unwrap();
    assert_eq!(cola.publicacion_de(id.valor()), Some(a));
    // El reintento con la misma publicación no falla ni cambia nada.
    s.vincular_publicacion(empresa(), id, a).await.unwrap();
    assert_eq!(cola.publicacion_de(id.valor()), Some(a));
    // Otra publicación distinta no pisa la primera.
    assert_eq!(
        s.vincular_publicacion(empresa(), id, b).await,
        Err(ErrorVincular::YaVinculado)
    );
    assert_eq!(cola.publicacion_de(id.valor()), Some(a));
    // Sin trabajo, o de otra empresa, no hay nada que conectar.
    assert_eq!(
        s.vincular_publicacion(empresa(), TrabajoId::desde(Uuid::from_u128(9999)), a)
            .await,
        Err(ErrorVincular::TrabajoNoExiste)
    );
    let otra = kernel::EmpresaId::desde(Uuid::from_u128(0xEEE));
    assert_eq!(
        s.vincular_publicacion(otra, id, b).await,
        Err(ErrorVincular::TrabajoNoExiste)
    );
}

#[tokio::test]
async fn el_mismo_pedido_dos_veces_deja_un_solo_trabajo_y_otra_clave_otro() {
    let (s, cola, _) = servicio();
    let a = s.encolar(trabajo("pub-1")).await.unwrap();
    let b = s.encolar(trabajo("pub-1")).await.unwrap();
    assert_eq!(a, b);
    assert_eq!(cola.filas().len(), 1);
    let c = s.encolar(trabajo("pub-2")).await.unwrap();
    assert_ne!(a, c);
    assert_eq!(cola.filas().len(), 2);
}

#[tokio::test]
async fn un_pedido_invalido_no_se_encola() {
    let (s, cola, _) = servicio();
    for mala in ["", "   ", &"c".repeat(201)] {
        let e = s.encolar(trabajo(mala)).await.unwrap_err();
        assert!(matches!(e, ErrorAlmacen::Interno(_)), "{mala:?}");
    }
    let mut vacio = trabajo("pub-1");
    vacio.entrada = "  ".into();
    assert!(s.encolar(vacio).await.is_err());
    assert!(cola.filas().is_empty());
}

#[tokio::test]
async fn tomar_da_el_mas_antiguo_lo_arrienda_y_no_lo_ofrece_a_otro() {
    let (s, cola, reloj) = servicio();
    s.encolar(trabajo("pub-1")).await.unwrap();
    s.encolar(trabajo("pub-2")).await.unwrap();
    let primero = s.tomar_siguiente().await.unwrap().unwrap();
    assert_eq!(primero.intento, 1);
    assert_eq!(primero.empresa, empresa());
    let segundo = s.tomar_siguiente().await.unwrap().unwrap();
    assert_ne!(primero.id, segundo.id);
    // Con los dos arrendados no queda nada para un tercero.
    assert_eq!(s.tomar_siguiente().await.unwrap(), None);
    // Cuando el arriendo vence (quien lo tenía se cayó) se retoma con otro intento.
    reloj.avanzar(TIEMPO.as_secs() as i64 + MARGEN_DEL_ARRIENDO.as_secs() as i64);
    let retomado = s.tomar_siguiente().await.unwrap().unwrap();
    assert_eq!((retomado.id, retomado.intento), (primero.id, 2));
    assert_eq!(cola.filas()[0].abandonos(), 1);
}

#[tokio::test]
async fn terminar_y_fallar_registran_el_resultado_y_el_motivo() {
    let (s, cola, _) = servicio();
    s.encolar(trabajo("pub-1")).await.unwrap();
    s.encolar(trabajo("pub-2")).await.unwrap();
    let a = s.tomar_siguiente().await.unwrap().unwrap();
    let b = s.tomar_siguiente().await.unwrap().unwrap();
    s.terminar(&a, "{\"ok\":true}".into()).await.unwrap();
    s.fallar(&b, MotivoFallo::SesionVencida).await.unwrap();
    let filas = cola.filas();
    assert_eq!(filas[0].estado(), EstadoTrabajo::Terminado);
    assert_eq!(filas[0].resultado(), Some("{\"ok\":true}"));
    assert_eq!(filas[1].estado(), EstadoTrabajo::Fallido);
    assert_eq!(filas[1].motivo(), Some(ia_domain::MotivoFallo::SesionVencida));
}

#[tokio::test]
async fn un_resultado_tardio_de_un_intento_viejo_no_pisa_al_vigente() {
    let (s, cola, reloj) = servicio();
    s.encolar(trabajo("pub-1")).await.unwrap();
    let viejo = s.tomar_siguiente().await.unwrap().unwrap();
    reloj.avanzar(10_000);
    let vigente = s.tomar_siguiente().await.unwrap().unwrap();
    assert_eq!((viejo.intento, vigente.intento), (1, 2));
    // El primero tarda y quiere terminar, fallar o esperar cupo: no cambia nada.
    s.terminar(&viejo, "{}".into()).await.unwrap();
    s.fallar(&viejo, MotivoFallo::Otro).await.unwrap();
    s.esperar_cupo(&viejo, reloj_mas(&reloj, 60)).await.unwrap();
    let t = cola.una();
    assert_eq!((t.estado(), t.intentos()), (EstadoTrabajo::EnCurso, 2));
    s.terminar(&vigente, "{}".into()).await.unwrap();
    assert_eq!(cola.una().estado(), EstadoTrabajo::Terminado);
}

fn reloj_mas(reloj: &RelojFijo, segundos: i64) -> time::OffsetDateTime {
    use ia_application::Reloj;
    reloj.ahora() + time::Duration::seconds(segundos)
}

#[tokio::test]
async fn esperar_cupo_no_se_toma_hasta_su_hora_y_despues_vuelve_a_la_cola() {
    let (s, cola, reloj) = servicio();
    s.encolar(trabajo("pub-1")).await.unwrap();
    let t = s.tomar_siguiente().await.unwrap().unwrap();
    s.esperar_cupo(&t, reloj_mas(&reloj, 3600)).await.unwrap();
    assert_eq!(cola.una().estado(), EstadoTrabajo::EsperaCupo);
    reloj.avanzar(3599);
    assert_eq!(s.tomar_siguiente().await.unwrap(), None);
    reloj.avanzar(1);
    let otra_vez = s.tomar_siguiente().await.unwrap().unwrap();
    assert_eq!((otra_vez.id, otra_vez.intento), (t.id, 2));
    // Esperar cupo no es un abandono: no gasta las retomas.
    assert_eq!(cola.una().abandonos(), 0);
}

#[tokio::test]
async fn un_trabajo_abandonado_mas_veces_que_el_tope_pasa_a_fallido_y_no_se_ofrece() {
    let (s, cola, reloj) = servicio();
    s.encolar(trabajo("pub-1")).await.unwrap();
    let vuelta = (TIEMPO + MARGEN_DEL_ARRIENDO).as_secs() as i64;
    // Tope 2: se toma, se cae, y se retoma dos veces; a la tercera caída ya no.
    for intento in 1..=3 {
        assert_eq!(s.tomar_siguiente().await.unwrap().unwrap().intento, intento);
        reloj.avanzar(vuelta);
    }
    assert_eq!(s.tomar_siguiente().await.unwrap(), None);
    let t = cola.una();
    assert_eq!(t.estado(), EstadoTrabajo::Fallido);
    assert_eq!(t.motivo(), Some(ia_domain::MotivoFallo::Otro));
}

#[test]
fn el_arriendo_tiene_que_cubrir_el_tiempo_maximo_del_trabajo_mas_el_margen() {
    let t = topes();
    let justo = TIEMPO + MARGEN_DEL_ARRIENDO;
    assert!(ConfigCola::nueva(justo, &t, 3).is_ok());
    let corto = justo - Duration::from_secs(1);
    assert_eq!(
        ConfigCola::nueva(corto, &t, 3),
        Err(ErrorConfigCola::ArriendoCorto {
            arriendo_s: corto.as_secs(),
            necesario_s: justo.as_secs()
        })
    );
    // Un tope negativo se lleva a cero: el trabajo abandonado no se retoma.
    assert_eq!(ConfigCola::nueva(justo, &t, -5).unwrap().tope_abandonos(), 0);
}

#[tokio::test]
async fn el_id_que_devuelve_encolar_es_el_del_trabajo_guardado() {
    let (s, cola, _) = servicio();
    let id = s.encolar(trabajo("pub-1")).await.unwrap();
    assert_eq!(id, TrabajoId::desde(cola.una().id().valor()));
}
