//! Casos de uso de notificaciones con dobles de los puertos: encolar un aviso y procesar la cola (010-R2, R3, R5, R6, R7,
//! R14). No usan base ni red.
#![allow(clippy::unwrap_used)]

mod comun;

use comun::{ColaEnMemoria, CorreoDeMentira};
use kernel::{EmpresaId, ErrorAlmacen, UsuarioId};
use notificaciones_api::{Aviso, Encolado, EncolarAviso, ErrorEncolar};
use notificaciones_application::{
    ConfigCola, ErrorConfigCola, MARGEN_DEL_ARRIENDO, ProcesarCola, ServicioCola,
    ServicioComandosNotificaciones,
};
use notificaciones_domain::{EstadoEnvio, FalloEnvio, MOTIVO_SIN_INTENTOS, Motivo, PoliticaReintentos};
use std::time::Duration;
use uuid::Uuid;

const EMPRESA: u128 = 100;

fn aviso(usuario: u128) -> Aviso {
    Aviso::PersonaAgregadaAEmpresa {
        empresa: EmpresaId::desde(Uuid::from_u128(EMPRESA)),
        empresa_nombre: "Escuela Renaser".into(),
        usuario: UsuarioId::desde(Uuid::from_u128(usuario)),
        correo: "Rosa@Renaser.pe".into(),
        nombre: "Rosa Quispe".into(),
        rol: "Marketing".into(),
    }
}

fn config(lote: u16) -> ConfigCola {
    ConfigCola::nueva(
        lote,
        Duration::from_secs(120),
        Duration::from_secs(1),
        PoliticaReintentos::nueva(3, Duration::from_secs(10), Duration::from_secs(60)),
    )
    .unwrap()
}

fn siempre() -> impl Fn() -> bool + Sync {
    || true
}

fn transitorio() -> Result<(), FalloEnvio> {
    Err(FalloEnvio::Transitorio(Motivo::nuevo("smtp 451")))
}

#[tokio::test]
async fn encolar_un_aviso_guarda_un_correo_pendiente_bien_redactado() {
    let cola = ColaEnMemoria::default();
    let s = ServicioComandosNotificaciones::nuevo(cola.clone());
    assert_eq!(s.encolar(aviso(1)).await.unwrap(), Encolado::Nuevo);
    let f = cola.una();
    assert_eq!(f.estado, EstadoEnvio::Pendiente);
    assert_eq!(f.contenido.correo().como_texto(), "rosa@renaser.pe");
    assert_eq!(f.contenido.nombre().como_texto(), "Rosa Quispe");
    assert!(f.contenido.asunto().como_texto().contains("Escuela Renaser"));
    let cuerpo = f.contenido.cuerpo().como_texto();
    assert!(cuerpo.contains("Hola Rosa Quispe") && cuerpo.contains("Marketing"));
    assert_eq!(f.empresa, EmpresaId::desde(Uuid::from_u128(EMPRESA)));
}

// Aceptación: 010-R2
#[tokio::test]
async fn el_mismo_hecho_dos_veces_deja_un_solo_envio_y_otra_persona_otro() {
    let cola = ColaEnMemoria::default();
    let s = ServicioComandosNotificaciones::nuevo(cola.clone());
    assert_eq!(s.encolar(aviso(1)).await.unwrap(), Encolado::Nuevo);
    assert_eq!(s.encolar(aviso(1)).await.unwrap(), Encolado::YaEstaba);
    assert_eq!(cola.filas().len(), 1);
    assert_eq!(s.encolar(aviso(2)).await.unwrap(), Encolado::Nuevo);
    assert_eq!(cola.filas().len(), 2);
}

#[tokio::test]
async fn un_correo_invalido_no_se_encola_y_se_dice_por_que() {
    let cola = ColaEnMemoria::default();
    let s = ServicioComandosNotificaciones::nuevo(cola.clone());
    let Aviso::PersonaAgregadaAEmpresa {
        empresa,
        empresa_nombre,
        usuario,
        nombre,
        rol,
        ..
    } = aviso(1)
    else {
        unreachable!("aviso() arma siempre PersonaAgregadaAEmpresa")
    };
    let malo = Aviso::PersonaAgregadaAEmpresa {
        empresa,
        empresa_nombre,
        usuario,
        correo: "rosa@renaser.pe\r\nBcc: otro@x.pe".into(),
        nombre,
        rol,
    };
    let e = s.encolar(malo).await.unwrap_err();
    assert!(
        matches!(&e, ErrorEncolar::Invalido(m) if m.starts_with("correo")),
        "{e:?}"
    );
    assert!(cola.filas().is_empty());
}

// Aceptación: 010-R14
#[tokio::test]
async fn los_caracteres_de_control_de_los_nombres_no_llegan_al_asunto() {
    let cola = ColaEnMemoria::default();
    let s = ServicioComandosNotificaciones::nuevo(cola.clone());
    let Aviso::PersonaAgregadaAEmpresa {
        empresa,
        usuario,
        correo,
        rol,
        ..
    } = aviso(1)
    else {
        unreachable!("aviso() arma siempre PersonaAgregadaAEmpresa")
    };
    let aviso = Aviso::PersonaAgregadaAEmpresa {
        empresa,
        empresa_nombre: "Renaser\r\nBcc: otro@x.pe".into(),
        usuario,
        correo,
        nombre: "Rosa\nQuispe".into(),
        rol,
    };
    s.encolar(aviso).await.unwrap();
    let f = cola.una();
    assert_eq!(
        f.contenido.asunto().como_texto(),
        "Te agregaron a Renaser Bcc: otro@x.pe en el CRM de Renaser"
    );
    assert_eq!(f.contenido.nombre().como_texto(), "Rosa Quispe");
}

#[tokio::test]
async fn si_la_cola_no_responde_al_encolar_se_dice_no_disponible() {
    let s = ServicioComandosNotificaciones::nuevo(ColaEnMemoria::caida());
    assert_eq!(
        s.encolar(aviso(1)).await,
        Err(ErrorEncolar::Almacen(ErrorAlmacen::NoDisponible))
    );
}

async fn encolar_n(cola: &ColaEnMemoria, n: u128) {
    let s = ServicioComandosNotificaciones::nuevo(cola.clone());
    for i in 1..=n {
        s.encolar(aviso(i)).await.unwrap();
    }
}

// Aceptación: 010-R4
#[tokio::test]
async fn un_correo_aceptado_queda_enviado_y_no_se_manda_otra_vez() {
    let cola = ColaEnMemoria::default();
    encolar_n(&cola, 1).await;
    let correo = CorreoDeMentira::que_acepta();
    let s = ServicioCola::nuevo(cola.clone(), correo.clone(), config(10));
    let r = s.procesar_lote(&siempre()).await.unwrap();
    assert_eq!((r.tomados, r.enviados, r.reintentos, r.fallidos), (1, 1, 0, 0));
    assert_eq!(cola.una().estado, EstadoEnvio::Enviado);
    // Una vuelta más, mucho tiempo después: no hay nada que mandar (010-R6).
    cola.avanzar(Duration::from_secs(86_400));
    assert_eq!(s.procesar_lote(&siempre()).await.unwrap().tomados, 0);
    assert_eq!(correo.pedidos().len(), 1);
}

// Aceptación: 010-R5
#[tokio::test]
async fn un_fallo_pasajero_reintenta_con_espera_creciente_hasta_el_tope_y_queda_fallido() {
    let cola = ColaEnMemoria::default();
    encolar_n(&cola, 1).await;
    let correo = CorreoDeMentira::que_responde([transitorio(), transitorio(), transitorio(), transitorio()]);
    let s = ServicioCola::nuevo(cola.clone(), correo.clone(), config(10));

    // Intento 1: falla; se reintenta a los 10 s.
    assert_eq!(s.procesar_lote(&siempre()).await.unwrap().reintentos, 1);
    assert_eq!(
        (cola.una().intentos, cola.una().estado),
        (1, EstadoEnvio::Pendiente)
    );
    cola.avanzar(Duration::from_secs(9));
    assert_eq!(
        s.procesar_lote(&siempre()).await.unwrap().tomados,
        0,
        "todavía no toca"
    );
    cola.avanzar(Duration::from_secs(1));
    // Intento 2: falla; ahora espera 20 s.
    assert_eq!(s.procesar_lote(&siempre()).await.unwrap().reintentos, 1);
    cola.avanzar(Duration::from_secs(19));
    assert_eq!(s.procesar_lote(&siempre()).await.unwrap().tomados, 0);
    cola.avanzar(Duration::from_secs(1));
    // Intento 3 = el tope: falla y queda fallido, con su motivo.
    assert_eq!(s.procesar_lote(&siempre()).await.unwrap().fallidos, 1);
    let f = cola.una();
    assert_eq!((f.intentos, f.estado), (3, EstadoEnvio::Fallido));
    assert_eq!(
        f.ultimo_error.as_deref(),
        Some("se agotaron los intentos: smtp 451")
    );
    // Y ya no se vuelve a tomar.
    cola.avanzar(Duration::from_secs(86_400));
    assert_eq!(s.procesar_lote(&siempre()).await.unwrap().tomados, 0);
    assert_eq!(correo.pedidos().len(), 3);
}

#[tokio::test]
async fn un_fallo_pasajero_que_luego_se_arregla_termina_enviado() {
    let cola = ColaEnMemoria::default();
    encolar_n(&cola, 1).await;
    let s = ServicioCola::nuevo(
        cola.clone(),
        CorreoDeMentira::que_responde([transitorio()]),
        config(10),
    );
    s.procesar_lote(&siempre()).await.unwrap();
    cola.avanzar(Duration::from_secs(10));
    assert_eq!(s.procesar_lote(&siempre()).await.unwrap().enviados, 1);
    let f = cola.una();
    assert_eq!(
        (f.estado, f.intentos, f.ultimo_error),
        (EstadoEnvio::Enviado, 2, None)
    );
}

// Aceptación: 010-R5
#[tokio::test]
async fn un_fallo_permanente_queda_fallido_al_primer_intento() {
    let cola = ColaEnMemoria::default();
    encolar_n(&cola, 1).await;
    let rechazo = Err(FalloEnvio::Permanente(Motivo::nuevo("smtp 550")));
    let s = ServicioCola::nuevo(cola.clone(), CorreoDeMentira::que_responde([rechazo]), config(10));
    assert_eq!(s.procesar_lote(&siempre()).await.unwrap().fallidos, 1);
    let f = cola.una();
    assert_eq!((f.estado, f.intentos), (EstadoEnvio::Fallido, 1));
    assert_eq!(f.ultimo_error.as_deref(), Some("smtp 550"));
}

// Aceptación: 010-R5
#[tokio::test]
async fn un_envio_que_agoto_sus_intentos_por_caidas_no_se_manda_y_pasa_a_fallido() {
    let cola = ColaEnMemoria::default();
    encolar_n(&cola, 1).await;
    // El servicio se cae a mitad de cada envío: se toma, nunca se registra y vence el arriendo.
    for _ in 0..3 {
        cola.avanzar(Duration::from_secs(121));
        let tomados = notificaciones_application::ports::outbound::ColaDeEnvios::tomar_lote(
            &cola,
            1,
            Duration::from_secs(120),
            config(1).politica(),
        )
        .await
        .unwrap();
        assert_eq!(tomados.len(), 1);
    }
    cola.avanzar(Duration::from_secs(121));
    let correo = CorreoDeMentira::que_acepta();
    let s = ServicioCola::nuevo(cola.clone(), correo.clone(), config(10));
    assert_eq!(s.procesar_lote(&siempre()).await.unwrap().tomados, 0);
    let f = cola.una();
    assert_eq!(
        (f.estado, f.ultimo_error.as_deref()),
        (EstadoEnvio::Fallido, Some(MOTIVO_SIN_INTENTOS))
    );
    assert!(correo.pedidos().is_empty(), "no se manda un envío sin intentos");
}

// Aceptación: 010-R3
#[tokio::test]
async fn el_lote_respeta_su_tamano_y_avisa_si_hay_mas() {
    let cola = ColaEnMemoria::default();
    encolar_n(&cola, 5).await;
    let correo = CorreoDeMentira::que_acepta();
    let s = ServicioCola::nuevo(cola.clone(), correo.clone(), config(2));
    let r1 = s.procesar_lote(&siempre()).await.unwrap();
    assert_eq!((r1.tomados, r1.hay_mas), (2, true));
    let r2 = s.procesar_lote(&siempre()).await.unwrap();
    assert_eq!((r2.tomados, r2.hay_mas), (2, true));
    let r3 = s.procesar_lote(&siempre()).await.unwrap();
    assert_eq!((r3.tomados, r3.hay_mas), (1, false));
    assert_eq!(correo.pedidos().len(), 5);
}

// Aceptación: 010-R6
#[tokio::test]
async fn un_resultado_tardio_no_pisa_a_quien_retomo_el_envio() {
    let cola = ColaEnMemoria::default();
    encolar_n(&cola, 1).await;
    let politica = *config(1).politica();
    let arriendo = Duration::from_secs(120);
    use notificaciones_application::ports::outbound::ColaDeEnvios;
    let primero = cola.tomar_lote(1, arriendo, &politica).await.unwrap().remove(0);
    // El arriendo vence antes de que el primer trabajador termine y otro retoma el envío.
    cola.avanzar(Duration::from_secs(121));
    let segundo = cola.tomar_lote(1, arriendo, &politica).await.unwrap().remove(0);
    assert_eq!((primero.intentos(), segundo.intentos()), (1, 2));
    let ok = primero.decidir(Ok(()), &politica);
    assert!(
        !cola.registrar(&primero, &ok).await.unwrap(),
        "el resultado tardío se descarta"
    );
    assert_eq!(cola.una().estado, EstadoEnvio::Pendiente);
    assert!(
        cola.registrar(&segundo, &segundo.decidir(Ok(()), &politica))
            .await
            .unwrap()
    );
    assert_eq!(cola.una().estado, EstadoEnvio::Enviado);
}

#[tokio::test]
async fn al_apagarse_lo_que_queda_del_lote_vuelve_a_la_cola_sin_gastar_intentos() {
    let cola = ColaEnMemoria::default();
    encolar_n(&cola, 3).await;
    let correo = CorreoDeMentira::que_acepta();
    let s = ServicioCola::nuevo(cola.clone(), correo.clone(), config(10));
    // `seguir` dice que sí una vez y después que no: se manda el primero y se devuelven los otros dos.
    let llamadas = std::sync::atomic::AtomicUsize::new(0);
    let seguir = || llamadas.fetch_add(1, std::sync::atomic::Ordering::SeqCst) == 0;
    let r = s.procesar_lote(&seguir).await.unwrap();
    assert_eq!((r.tomados, r.enviados, r.devueltos), (3, 1, 2));
    assert_eq!(correo.pedidos().len(), 1);
    let filas = cola.filas();
    assert_eq!(
        filas
            .iter()
            .filter(|f| f.estado == EstadoEnvio::Pendiente && f.intentos == 0)
            .count(),
        2
    );
    // Los devueltos están disponibles ya, sin esperar el arriendo.
    assert_eq!(s.procesar_lote(&siempre()).await.unwrap().enviados, 2);
}

#[tokio::test]
async fn si_la_cola_no_responde_al_procesar_no_se_manda_nada() {
    let correo = CorreoDeMentira::que_acepta();
    let s = ServicioCola::nuevo(ColaEnMemoria::caida(), correo.clone(), config(10));
    assert_eq!(s.procesar_lote(&siempre()).await, Err(ErrorAlmacen::NoDisponible));
    assert!(correo.pedidos().is_empty());
}

fn politica() -> PoliticaReintentos {
    PoliticaReintentos::nueva(3, Duration::from_secs(10), Duration::from_secs(60))
}

// Aceptación: 010-R16
#[test]
fn el_arriendo_tiene_que_cubrir_el_lote_entero_mas_el_margen() {
    let por_envio = Duration::from_secs(30);
    // 5 envíos × 30 s + margen: justo alcanza; un segundo menos, no.
    let justo = por_envio * 5 + MARGEN_DEL_ARRIENDO;
    assert!(ConfigCola::nueva(5, justo, por_envio, politica()).is_ok());
    let corto = justo - Duration::from_secs(1);
    assert_eq!(
        ConfigCola::nueva(5, corto, por_envio, politica()).unwrap_err(),
        ErrorConfigCola::ArriendoCorto {
            arriendo_s: corto.as_secs(),
            necesario_s: justo.as_secs()
        }
    );
}

// Aceptación: 010-R16
#[test]
fn un_lote_mas_grande_o_un_envio_mas_lento_piden_mas_arriendo() {
    let arriendo = Duration::from_secs(120);
    // El arriendo de 120 s sirve para 3 envíos de 30 s (3 × 30 + 30), pero no para 10 (el caso que dio doble envío).
    assert!(ConfigCola::nueva(3, arriendo, Duration::from_secs(30), politica()).is_ok());
    assert!(matches!(
        ConfigCola::nueva(10, arriendo, Duration::from_secs(30), politica()),
        Err(ErrorConfigCola::ArriendoCorto { .. })
    ));
    assert!(matches!(
        ConfigCola::nueva(3, arriendo, Duration::from_secs(60), politica()),
        Err(ErrorConfigCola::ArriendoCorto { .. })
    ));
}

// Aceptación: 010-R16
#[test]
fn un_lote_vacio_o_un_tiempo_desmedido_no_pasan() {
    assert_eq!(
        ConfigCola::nueva(0, Duration::from_secs(600), Duration::from_secs(1), politica()).unwrap_err(),
        ErrorConfigCola::LoteVacio
    );
    // Sin desbordar: un tiempo enorme da «arriendo corto», no un pánico.
    assert!(matches!(
        ConfigCola::nueva(u16::MAX, Duration::from_secs(600), Duration::MAX, politica()),
        Err(ErrorConfigCola::ArriendoCorto { .. })
    ));
}
