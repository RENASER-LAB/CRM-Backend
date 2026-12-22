//! Casos de uso de aprobar y publicar (spec 023) con dobles de sus puertos: permisos con su negación, lo ajeno como 404, la
//! carrera de dos decisiones, las faltas para salir, la nota obligatoria, la salida directa (P1-A), los destinos, las reglas y el
//! publicador con cada respuesta de la red. Sin base ni red.
#![allow(clippy::unwrap_used)]

mod doble_salida;

use doble_salida::*;
use kernel::{MarcaId, MarcasVisibles, Permiso};
use publicaciones_application::ports::inbound::salida::{
    ComandosSalida, ConsultasSalida, DatosAprobacion, DestinoDeEntrada, ErrorSalida,
};
use publicaciones_application::ports::outbound::{DestinoId, DestinoVisto, ResultadoPublicacion};
use publicaciones_application::use_cases::{
    ConfigPublicador, ModoPublicacion, Publicador, ResultadoPublicar, ServicioSalida,
};
use publicaciones_domain::{Estado, EstadoDestino, Falta, MotivoAprobacion, Plataforma, PoliticaDeReintento};
use time::Duration;
use uuid::Uuid;

type Servicio = ServicioSalida<AlmacenFalso, EmpresaFalsa, CanalesFalsos, VisiblesFalsas, RelojFijo>;

/// Arma el servicio con las dos cuentas de prueba de servicio_con.
fn servicio(almacen: &AlmacenFalso) -> Servicio {
    servicio_con(almacen, CanalesFalsos::default(), EmpresaFalsa(Some(true)))
}

/// Conecta el almacén y los canales dados con el reloj fijo.
fn servicio_con(almacen: &AlmacenFalso, canales: CanalesFalsos, empresa: EmpresaFalsa) -> Servicio {
    ServicioSalida::nuevo(
        almacen.clone(),
        empresa,
        canales,
        VisiblesFalsas(MarcasVisibles::Todas),
        RelojFijo::default(),
    )
}

// Aceptación: 023-R2
#[tokio::test]
async fn aprobar_deja_la_revision_los_destinos_con_su_hora_y_la_auditoria() {
    let almacen = AlmacenFalso::con(pieza("carrusel"));
    let hora = ahora() + Duration::hours(3);
    let r = servicio(&almacen)
        .aprobar(
            &coordinacion(),
            EMPRESA,
            PUB,
            DatosAprobacion {
                programada_para: Some(hora),
                quitar: vec![],
                vistos: None,
            },
        )
        .await
        .unwrap();
    assert_eq!(r.estado, Estado::Aprobada);
    assert_eq!(r.destinos[0].programada_para, Some(hora));
    let g = almacen.0.lock().unwrap();
    assert_eq!(g.revisiones.len(), 1);
    assert_eq!(g.revisiones[0].enviada_en, ahora() - Duration::hours(1));
    assert_eq!(g.revisiones[0].decidida_en, ahora());
    assert_eq!(g.auditoria[0].accion(), "aprobar");
}

// Seguridad: 023-R8 — sin el permiso de aprobar, 403 y nada cambia; de otra empresa, 404.
#[tokio::test]
async fn sin_permiso_no_se_aprueba_y_lo_ajeno_es_404() {
    let almacen = AlmacenFalso::con(pieza("carrusel"));
    let s = servicio(&almacen);
    let e = s
        .aprobar(&marketing(), EMPRESA, PUB, DatosAprobacion::default())
        .await
        .unwrap_err();
    assert_eq!(e, ErrorSalida::SinPermiso);
    let e = s
        .devolver(&marketing(), EMPRESA, PUB, "cambia".into())
        .await
        .unwrap_err();
    assert_eq!(e, ErrorSalida::SinPermiso);
    let e = s
        .aprobar(&coordinacion(), OTRA, PUB, DatosAprobacion::default())
        .await
        .unwrap_err();
    assert_eq!(e, ErrorSalida::Oculto);
    let e = s
        .aprobar(
            &coordinacion(),
            EMPRESA,
            PublicacionId::desde(Uuid::from_u128(99)),
            DatosAprobacion::default(),
        )
        .await
        .unwrap_err();
    assert_eq!(e, ErrorSalida::NoExiste);
    assert_eq!(almacen.0.lock().unwrap().decisiones, 0);
}

// Seguridad: 023-R8 — la pieza de una marca que la persona no ve es 404 (spec 019).
#[tokio::test]
async fn la_pieza_de_una_marca_que_no_se_ve_no_existe() {
    let almacen = AlmacenFalso::con(pieza("carrusel"));
    let s = ServicioSalida::nuevo(
        almacen.clone(),
        EmpresaFalsa(Some(true)),
        CanalesFalsos::default(),
        VisiblesFalsas(MarcasVisibles::Solo(vec![MarcaId::desde(Uuid::from_u128(77))])),
        RelojFijo::default(),
    );
    let e = s
        .aprobar(&coordinacion(), EMPRESA, PUB, DatosAprobacion::default())
        .await
        .unwrap_err();
    assert_eq!(e, ErrorSalida::NoExiste);
}

// Aceptación: 023-R1
#[tokio::test]
async fn solo_se_decide_lo_por_aprobar_y_en_la_carrera_gana_una() {
    let mut aprobada = pieza("carrusel");
    aprobada.estado = Estado::Aprobada;
    let e = servicio(&AlmacenFalso::con(aprobada))
        .aprobar(&coordinacion(), EMPRESA, PUB, DatosAprobacion::default())
        .await
        .unwrap_err();
    assert_eq!(e, ErrorSalida::EstadoDePublicacion("aprobada"));
    let almacen = AlmacenFalso::con(pieza("carrusel"));
    almacen.0.lock().unwrap().otra_gana = true;
    let e = servicio(&almacen)
        .aprobar(&coordinacion(), EMPRESA, PUB, DatosAprobacion::default())
        .await
        .unwrap_err();
    assert_eq!(e, ErrorSalida::YaDecidida);
}

// Aceptación: 023-R5
#[tokio::test]
async fn sin_destinos_o_con_la_cuenta_desconectada_no_se_aprueba_y_se_dice_todo_lo_que_falta() {
    let mut sin_destinos = pieza("carrusel");
    sin_destinos.destinos.clear();
    sin_destinos.laminas_con_imagen = vec![true, false];
    let almacen = AlmacenFalso::con(sin_destinos);
    let e = servicio(&almacen)
        .aprobar(&coordinacion(), EMPRESA, PUB, DatosAprobacion::default())
        .await
        .unwrap_err();
    assert_eq!(
        e,
        ErrorSalida::NoPuedeSalir(vec![
            Falta::LaminaSinImagen { orden: 2 },
            Falta::CarruselFueraDeRango { llegaron: 2 },
            Falta::SinDestinos
        ])
    );
    assert_eq!(almacen.0.lock().unwrap().decisiones, 0, "no se escribe nada");
    let canales = CanalesFalsos::default();
    canales.cambiar(CANAL_IG, |c| c.conectado = false);
    let e = servicio_con(
        &AlmacenFalso::con(pieza("carrusel")),
        canales,
        EmpresaFalsa(Some(true)),
    )
    .aprobar(&coordinacion(), EMPRESA, PUB, DatosAprobacion::default())
    .await
    .unwrap_err();
    assert_eq!(
        e,
        ErrorSalida::NoPuedeSalir(vec![Falta::CanalDesconectado {
            canal: "@instagram".into()
        }])
    );
}

// Aceptación: 023-R18
#[tokio::test]
async fn una_hora_pasada_no_se_acepta() {
    let e = servicio(&AlmacenFalso::con(pieza("carrusel")))
        .aprobar(
            &coordinacion(),
            EMPRESA,
            PUB,
            DatosAprobacion {
                programada_para: Some(ahora() - Duration::seconds(1)),
                quitar: vec![],
                vistos: None,
            },
        )
        .await
        .unwrap_err();
    assert_eq!(e, ErrorSalida::NoPuedeSalir(vec![Falta::HoraPasada]));
}

// Aceptación: 023-R3
#[tokio::test]
async fn devolver_exige_nota_y_cancela_lo_que_no_salio() {
    let almacen = AlmacenFalso::con(pieza("carrusel"));
    let s = servicio(&almacen);
    let e = s
        .devolver(&coordinacion(), EMPRESA, PUB, "   ".into())
        .await
        .unwrap_err();
    assert!(matches!(e, ErrorSalida::Invalido { campo: "nota", .. }), "{e:?}");
    let r = s
        .devolver(&coordinacion(), EMPRESA, PUB, " Cambia la foto ".into())
        .await
        .unwrap();
    assert_eq!(r.estado, Estado::ConCambios);
    assert_eq!(r.destinos[0].estado, EstadoDestino::Cancelada);
    assert_eq!(almacen.0.lock().unwrap().notas, vec!["Cambia la foto"]);
}

// Aceptación: 023-R15
#[tokio::test]
async fn repetir_el_mismo_pedido_no_repite_el_efecto() {
    let almacen = AlmacenFalso::con(pieza("carrusel"));
    almacen.0.lock().unwrap().hechos.push(("aprobar", PUB.valor()));
    let r = servicio(&almacen)
        .aprobar(&coordinacion(), EMPRESA, PUB, DatosAprobacion::default())
        .await
        .unwrap();
    assert_eq!(
        r.estado,
        Estado::PorAprobar,
        "devuelve cómo quedó, sin aprobar otra vez"
    );
    assert_eq!(almacen.0.lock().unwrap().decisiones, 0);
}

// Aceptación: 023-R6
#[tokio::test]
async fn sale_directo_solo_si_nada_pide_a_coordinacion() {
    let e = servicio(&AlmacenFalso::con(pieza("flyer")))
        .salida_directa(&marketing(), EMPRESA, PUB, None)
        .await
        .unwrap_err();
    assert_eq!(e, ErrorSalida::RequiereAprobacion(MotivoAprobacion::Formato));
    let canales = CanalesFalsos::default();
    canales.cambiar(CANAL_IG, |c| c.requiere_autorizacion = true);
    let e = servicio_con(
        &AlmacenFalso::con(pieza("carrusel")),
        canales,
        EmpresaFalsa(Some(true)),
    )
    .salida_directa(&marketing(), EMPRESA, PUB, None)
    .await
    .unwrap_err();
    assert_eq!(e, ErrorSalida::RequiereAprobacion(MotivoAprobacion::Canal));
    let almacen = AlmacenFalso::con(pieza("carrusel"));
    let r = servicio(&almacen)
        .salida_directa(&marketing(), EMPRESA, PUB, None)
        .await
        .unwrap();
    assert_eq!(r.estado, Estado::Aprobada);
    let g = almacen.0.lock().unwrap();
    assert!(g.revisiones.is_empty(), "sin revisión de Coordinación");
    assert_eq!(g.auditoria[0].accion(), "aprobar_sin_revision");
}

// Aceptación: 023-R10
#[tokio::test]
async fn fijar_destinos_valida_canal_y_ubicacion_y_solo_antes_de_aprobar() {
    let almacen = AlmacenFalso::con(pieza("carrusel"));
    let s = servicio(&almacen);
    let pedido = |canal, ubicacion: &str| DestinoDeEntrada {
        canal,
        ubicacion: ubicacion.into(),
    };
    let e = s
        .fijar_destinos(
            &marketing(),
            EMPRESA,
            PUB,
            vec![pedido(CANAL_TT, "historia")],
            None,
            None,
        )
        .await
        .unwrap_err();
    assert_eq!(
        e,
        ErrorSalida::NoPuedeSalir(vec![Falta::UbicacionNoValida {
            red: "tiktok",
            ubicacion: "historia"
        }])
    );
    let e = s
        .fijar_destinos(
            &marketing(),
            EMPRESA,
            PUB,
            vec![pedido(CANAL_IG, "story")],
            None,
            None,
        )
        .await
        .unwrap_err();
    assert!(matches!(
        e,
        ErrorSalida::Invalido {
            campo: "ubicacion",
            ..
        }
    ));
    let r = s
        .fijar_destinos(
            &marketing(),
            EMPRESA,
            PUB,
            vec![
                pedido(CANAL_IG, "feed"),
                pedido(CANAL_IG, "feed"),
                pedido(CANAL_TT, "feed"),
            ],
            None,
            None,
        )
        .await
        .unwrap();
    assert_eq!(r.destinos.len(), 2, "sin repetir");
    assert_eq!(r.destinos[0].programada_para, Some(ahora()), "sin hora, ahora");
    let mut aprobada = pieza("carrusel");
    aprobada.estado = Estado::Aprobada;
    let e = servicio(&AlmacenFalso::con(aprobada))
        .fijar_destinos(
            &marketing(),
            EMPRESA,
            PUB,
            vec![pedido(CANAL_IG, "feed")],
            None,
            None,
        )
        .await
        .unwrap_err();
    assert_eq!(e, ErrorSalida::EstadoDePublicacion("aprobada"));
}

// Aceptación: 023-R1
#[tokio::test]
async fn no_se_aprueba_ni_se_reemplaza_lo_que_la_persona_no_vio() {
    let mut p = pieza("carrusel");
    p.destinos = vec![
        destino(1, EstadoDestino::Programada),
        destino(2, EstadoDestino::Programada),
        destino(3, EstadoDestino::Cancelada),
    ];
    // Cada uno con su hora: si se cruzaran el id de uno y la hora de otro, se nota.
    p.destinos[1].programada_para = Some(ahora() + Duration::hours(4));
    let visto = |n: usize| DestinoVisto {
        id: p.destinos[n].id,
        programada_para: p.destinos[n].programada_para.unwrap(),
    };
    let cruzados = vec![
        DestinoVisto {
            id: visto(1).id,
            ..visto(0)
        },
        DestinoVisto {
            id: visto(0).id,
            ..visto(1)
        },
    ];
    let otra_hora = DestinoVisto {
        programada_para: visto(1).programada_para + Duration::microseconds(1),
        ..visto(1)
    };
    let al_dia = vec![visto(1), visto(0)];
    for (que, vistos) in [
        ("no vio ninguno", vec![]),
        ("le falta uno", vec![visto(0)]),
        ("repite uno en vez del que falta", vec![visto(0), visto(0)]),
        ("las horas están cruzadas", cruzados),
        ("uno cambió de hora", vec![visto(0), otra_hora]),
        (
            "vio uno que ya está cancelado",
            vec![visto(0), visto(1), visto(2)],
        ),
    ] {
        let almacen = AlmacenFalso::con(p.clone());
        let s = servicio(&almacen);
        let datos = DatosAprobacion {
            vistos: Some(vistos.clone()),
            ..DatosAprobacion::default()
        };
        let e = s.aprobar(&coordinacion(), EMPRESA, PUB, datos).await.unwrap_err();
        assert_eq!(e, ErrorSalida::DestinosCambiados, "aprobar: {que}");
        let e = s
            .fijar_destinos(&marketing(), EMPRESA, PUB, vec![], None, Some(vistos))
            .await
            .unwrap_err();
        assert_eq!(e, ErrorSalida::DestinosCambiados, "fijar: {que}");
        let g = almacen.0.lock().unwrap();
        assert_eq!(g.piezas[&PUB], p, "{que}: no cambia nada");
        assert!(g.auditoria.is_empty() && g.revisiones.is_empty(), "{que}");
    }
    // Al día, en otro orden y quitando uno de los que vio: se aprueba.
    let datos = DatosAprobacion {
        quitar: vec![p.destinos[1].id],
        vistos: Some(al_dia),
        ..DatosAprobacion::default()
    };
    let r = servicio(&AlmacenFalso::con(p))
        .aprobar(&coordinacion(), EMPRESA, PUB, datos)
        .await
        .unwrap();
    assert_eq!(r.estado, Estado::Aprobada);
}

// Aceptación: 023-R14
#[tokio::test]
async fn se_cancela_lo_que_no_salio_y_se_reintenta_lo_fallido() {
    let mut p = pieza("carrusel");
    p.estado = Estado::Aprobada;
    p.destinos = vec![
        destino(1, EstadoDestino::Publicada),
        destino(2, EstadoDestino::Fallida),
    ];
    let almacen = AlmacenFalso::con(p);
    let s = servicio(&almacen);
    let publicada = DestinoId::desde(Uuid::from_u128(101));
    let fallida = DestinoId::desde(Uuid::from_u128(102));
    let e = s
        .cancelar_destino(&marketing(), EMPRESA, PUB, publicada)
        .await
        .unwrap_err();
    assert_eq!(e, ErrorSalida::EstadoDeDestino("publicada"));
    let r = s
        .reintentar_destino(&marketing(), EMPRESA, PUB, fallida, None)
        .await
        .unwrap();
    assert_eq!(r.destinos[1].estado, EstadoDestino::Programada);
    let r = s
        .cancelar_destino(&marketing(), EMPRESA, PUB, fallida)
        .await
        .unwrap();
    assert_eq!(r.destinos[1].estado, EstadoDestino::Cancelada);
    let e = s
        .cancelar_destino(&marketing(), EMPRESA, PUB, DestinoId::desde(Uuid::from_u128(5)))
        .await
        .unwrap_err();
    assert_eq!(e, ErrorSalida::NoExiste);
    assert_eq!(almacen.acciones(), vec!["reintentar_destino", "cancelar_destino"]);
}

// Aceptación: 023-R15. Repetir después de la hora original conserva el primer reintento y su auditoría.
#[tokio::test]
async fn repetir_un_reintento_ya_programado_no_revalida_la_hora_pasada() {
    let mut p = pieza("carrusel");
    p.estado = Estado::Aprobada;
    let id = p.destinos[0].id;
    let almacen = AlmacenFalso::con(p);
    almacen
        .0
        .lock()
        .unwrap()
        .hechos
        .push(("reintentar_destino", id.valor()));
    let r = servicio(&almacen)
        .reintentar_destino(&marketing(), EMPRESA, PUB, id, Some(ahora() - Duration::hours(1)))
        .await
        .unwrap();
    assert_eq!(r.destinos, almacen.pieza_().destinos);
    let ajeno = DestinoId::desde(Uuid::from_u128(999));
    almacen
        .0
        .lock()
        .unwrap()
        .hechos
        .push(("reintentar_destino", ajeno.valor()));
    let e = servicio(&almacen)
        .reintentar_destino(&marketing(), EMPRESA, PUB, ajeno, None)
        .await
        .unwrap_err();
    assert_eq!(e, ErrorSalida::NoExiste);
    assert!(almacen.acciones().is_empty());
}

// Aceptación: 023-R6
#[tokio::test]
async fn las_reglas_las_cambia_quien_tiene_el_permiso_y_un_formato_desconocido_es_invalido() {
    let almacen = AlmacenFalso::default();
    let s = servicio(&almacen);
    assert_eq!(
        s.fijar_formato(&marketing(), EMPRESA, "flyer", false)
            .await
            .unwrap_err(),
        ErrorSalida::SinPermiso
    );
    assert!(matches!(
        s.fijar_formato(&coordinacion(), EMPRESA, "story", true)
            .await
            .unwrap_err(),
        ErrorSalida::Invalido { campo: "formato", .. }
    ));
    let r = s
        .fijar_formato(&coordinacion(), EMPRESA, "flyer", false)
        .await
        .unwrap();
    assert!(!r.requiere_formato("flyer"));
    let r = s
        .fijar_revisar_todo(&coordinacion(), EMPRESA, true)
        .await
        .unwrap();
    assert!(r.revisar_todo());
    // Repetir el mismo valor no cambia nada ni deja otra fila de auditoría.
    s.fijar_revisar_todo(&coordinacion(), EMPRESA, true)
        .await
        .unwrap();
    assert_eq!(almacen.acciones(), vec!["fijar_formato", "fijar_revisar_todo"]);
}

// Seguridad: 023-R8 — con la empresa suspendida, ni el admin de plataforma cambia nada.
#[tokio::test]
async fn con_la_empresa_suspendida_no_se_cambia_nada() {
    let almacen = AlmacenFalso::con(pieza("carrusel"));
    let mut admin = coordinacion();
    admin.admin_plataforma = true;
    let e = servicio_con(&almacen, CanalesFalsos::default(), EmpresaFalsa(Some(false)))
        .aprobar(&admin, EMPRESA, PUB, DatosAprobacion::default())
        .await
        .unwrap_err();
    assert_eq!(e, ErrorSalida::EmpresaSuspendida);
}

// ---- Publicador ----

type Pub = Publicador<ColaFalsa, RedFalsa, CanalesFalsos, EmpresaFalsa, RelojFijo>;

/// Configura los tiempos y el límite de intentos que usará el publicador.
fn config(modo: ModoPublicacion) -> ConfigPublicador {
    ConfigPublicador {
        modo,
        arriendo: std::time::Duration::from_secs(60),
        politica: PoliticaDeReintento::de_n8n(),
        por_vuelta: 5,
        dias_de_medicion: 7,
    }
}

/// Reúne la cola, la red y los canales falsos para probar una vuelta.
fn publicador(cola: &ColaFalsa, red: &RedFalsa, canales: CanalesFalsos, reloj: &RelojFijo) -> Pub {
    Publicador::nuevo(
        cola.clone(),
        red.clone(),
        canales,
        EmpresaFalsa(Some(true)),
        reloj.clone(),
        config(ModoPublicacion::Simulado),
    )
}

// Aceptación: 023-R11
#[tokio::test]
async fn publica_lo_aprobado_y_luego_lo_mide() {
    let cola = ColaFalsa::nueva(
        Plataforma::Instagram,
        Estado::Aprobada,
        "Tu precio dice quién eres.",
    );
    let red = RedFalsa::con(vec![publicada()], false);
    let p = publicador(&cola, &red, CanalesFalsos::default(), &RelojFijo::default());
    p.vuelta().await.unwrap();
    let d = cola.destino();
    assert_eq!(
        (d.estado, d.id_externo.as_deref()),
        (EstadoDestino::Publicada, Some("sim-1"))
    );
    assert_eq!(d.intentos_registrados, 1, "queda la fila del intento");
    assert_eq!(cola.metricas().len(), 1, "se midió el día");
    assert_eq!(
        p.publicar_siguiente().await.unwrap(),
        ResultadoPublicar::SinTrabajo
    );
}

// Aceptación: 023-R11
#[tokio::test]
async fn en_pausa_no_sale_nada_y_la_cola_se_conserva() {
    let cola = ColaFalsa::nueva(Plataforma::Instagram, Estado::Aprobada, "texto");
    let red = RedFalsa::con(vec![publicada()], false);
    let p = Publicador::nuevo(
        cola.clone(),
        red.clone(),
        CanalesFalsos::default(),
        EmpresaFalsa(Some(true)),
        RelojFijo::default(),
        config(ModoPublicacion::Pausado),
    );
    p.vuelta().await.unwrap();
    assert_eq!(
        p.publicar_siguiente().await.unwrap(),
        ResultadoPublicar::SinTrabajo
    );
    assert_eq!(
        (cola.destino().estado, red.entregas()),
        (EstadoDestino::Programada, 0)
    );
}

// Aceptación: 023-R11
#[tokio::test]
async fn lo_no_aprobado_lo_de_una_cuenta_desconectada_o_de_una_empresa_suspendida_no_llega_a_la_red() {
    let red = RedFalsa::con(vec![publicada()], false);
    let cola = ColaFalsa::nueva(Plataforma::Instagram, Estado::ConCambios, "texto");
    publicador(&cola, &red, CanalesFalsos::default(), &RelojFijo::default())
        .publicar_siguiente()
        .await
        .unwrap();
    assert_eq!(cola.destino().estado, EstadoDestino::Fallida);
    let cola = ColaFalsa::nueva(Plataforma::Instagram, Estado::Aprobada, "texto");
    let canales = CanalesFalsos::default();
    canales.cambiar(CANAL_IG, |c| c.conectado = false);
    publicador(&cola, &red, canales, &RelojFijo::default())
        .publicar_siguiente()
        .await
        .unwrap();
    assert_eq!(
        cola.destino().error.as_deref(),
        Some("La cuenta @instagram está desconectada.")
    );
    let cola = ColaFalsa::nueva(Plataforma::Instagram, Estado::Aprobada, "texto");
    Publicador::nuevo(
        cola.clone(),
        red.clone(),
        CanalesFalsos::default(),
        EmpresaFalsa(Some(false)),
        RelojFijo::default(),
        config(ModoPublicacion::Simulado),
    )
    .publicar_siguiente()
    .await
    .unwrap();
    assert_eq!(
        cola.destino().error.as_deref(),
        Some("La empresa está suspendida.")
    );
    assert_eq!(red.entregas(), 0);
}

// Aceptación: 023-R17
#[tokio::test]
async fn un_texto_que_pasa_el_limite_de_la_red_falla_antes_de_llamarla() {
    let cola = ColaFalsa::nueva(Plataforma::Instagram, Estado::Aprobada, &"a".repeat(2201));
    let red = RedFalsa::con(vec![publicada()], false);
    publicador(&cola, &red, CanalesFalsos::default(), &RelojFijo::default())
        .publicar_siguiente()
        .await
        .unwrap();
    assert_eq!(cola.destino().estado, EstadoDestino::Fallida);
    assert_eq!(red.entregas(), 0);
}

// Aceptación: 023-R16
#[tokio::test]
async fn un_rechazo_deja_fallida_con_su_error_acotado() {
    let cola = ColaFalsa::nueva(Plataforma::Instagram, Estado::Aprobada, "texto");
    let red = RedFalsa::con(
        vec![ResultadoPublicacion::Rechazada {
            motivo: "formato\u{0}no admitido".into(),
        }],
        false,
    );
    publicador(&cola, &red, CanalesFalsos::default(), &RelojFijo::default())
        .publicar_siguiente()
        .await
        .unwrap();
    let d = cola.destino();
    assert_eq!(
        (d.estado, d.error.as_deref()),
        (EstadoDestino::Fallida, Some("formato no admitido"))
    );
}

// Aceptación: 023-R16
#[tokio::test]
async fn lo_incierto_se_verifica_y_si_salio_queda_publicada() {
    let cola = ColaFalsa::nueva(Plataforma::Instagram, Estado::Aprobada, "texto");
    let red = RedFalsa::con(
        vec![ResultadoPublicacion::Incierta {
            motivo: "tardó".into(),
        }],
        true,
    );
    let reloj = RelojFijo::default();
    let p = publicador(&cola, &red, CanalesFalsos::default(), &reloj);
    p.publicar_siguiente().await.unwrap();
    assert_eq!(cola.destino().estado, EstadoDestino::SinConfirmar);
    p.verificar_pendientes().await.unwrap();
    let d = cola.destino();
    assert_eq!(
        (d.estado, d.id_externo.as_deref()),
        (EstadoDestino::Publicada, Some("sim-encontrada"))
    );
    assert_eq!(red.entregas(), 1, "no se reenvió a ciegas");
}

// Aceptación: 023-R16
#[tokio::test]
async fn lo_incierto_que_no_aparece_se_reintenta_hasta_el_tope_y_luego_falla() {
    let cola = ColaFalsa::nueva(Plataforma::Instagram, Estado::Aprobada, "texto");
    let red = RedFalsa::con(
        vec![ResultadoPublicacion::Incierta {
            motivo: "tardó".into(),
        }],
        false,
    );
    let p = publicador(&cola, &red, CanalesFalsos::default(), &RelojFijo::default());
    for intento in 1..=3 {
        p.publicar_siguiente().await.unwrap();
        p.verificar_pendientes().await.unwrap();
        let esperado = if intento < 3 {
            EstadoDestino::Reintento
        } else {
            EstadoDestino::Fallida
        };
        assert_eq!(cola.destino().estado, esperado, "intento {intento}");
    }
    assert_eq!(
        cola.destino().error.as_deref(),
        Some("No apareció en la red tras 3 intentos.")
    );
}

// Aceptación: 023-R16
#[tokio::test]
async fn el_limite_de_la_red_reintenta_a_su_hora_sin_gastar_intento() {
    let cola = ColaFalsa::nueva(Plataforma::Tiktok, Estado::Aprobada, "texto");
    let vuelve = ahora() + Duration::hours(24);
    let red = RedFalsa::con(
        vec![ResultadoPublicacion::LimiteDeRed { vuelve_en: vuelve }],
        false,
    );
    publicador(&cola, &red, CanalesFalsos::default(), &RelojFijo::default())
        .publicar_siguiente()
        .await
        .unwrap();
    let d = cola.destino();
    assert_eq!((d.estado, d.reclamado.intentos), (EstadoDestino::Reintento, 0));
    assert_eq!(cola.registros()[0].siguiente_intento_en, Some(vuelve));
}

// Aceptación: 023-R12
#[tokio::test]
async fn un_arriendo_vencido_queda_sin_confirmar() {
    let cola = ColaFalsa::nueva(Plataforma::Instagram, Estado::Aprobada, "texto");
    cola.poner(EstadoDestino::Publicando, 1);
    let red = RedFalsa::con(vec![publicada()], false);
    publicador(&cola, &red, CanalesFalsos::default(), &RelojFijo::default())
        .soltar_vencidos()
        .await
        .unwrap();
    assert_eq!(cola.destino().estado, EstadoDestino::SinConfirmar);
    assert_eq!(red.entregas(), 0);
}

// Aceptación: 023-R20
#[tokio::test]
async fn las_consultas_piden_ver_publicaciones() {
    use publicaciones_application::use_cases::ServicioConsultasSalida;
    let consultas = ServicioConsultasSalida::nuevo(
        LecturaVacia,
        EmpresaFalsa(Some(true)),
        CanalesFalsos::default(),
        VisiblesFalsas(MarcasVisibles::Todas),
    );
    let sin_ver = actor(&[Permiso::PublicacionesProgramar]);
    assert_eq!(
        consultas.reglas(&sin_ver, EMPRESA).await.unwrap_err(),
        ErrorSalida::SinPermiso
    );
    let r = consultas.reglas(&marketing(), EMPRESA).await.unwrap();
    assert!(r.requiere_formato("flyer") && !r.requiere_formato("imagen"));
    let e = consultas
        .calendario(
            &marketing(),
            EMPRESA,
            ahora(),
            ahora() + Duration::days(8),
            kernel::Limite::desde(None),
        )
        .await
        .unwrap_err();
    assert!(matches!(e, ErrorSalida::Invalido { campo: "hasta", .. }));
}

/// Una lectura sin nada guardado.
struct LecturaVacia;

impl publicaciones_application::ports::outbound::LeerSalidas for LecturaVacia {
    /// Simula una pieza fuera de la vista de quien consulta.
    async fn salida(
        &self,
        _: kernel::EmpresaId,
        _: publicaciones_application::ports::outbound::PublicacionId,
        _: &MarcasVisibles,
        _: &str,
    ) -> Result<Option<publicaciones_application::ports::outbound::SalidaVista>, kernel::ErrorAlmacen> {
        Ok(None)
    }
    /// Devuelve un calendario vacío cuando el rango pasa la validación.
    async fn calendario(
        &self,
        _: kernel::EmpresaId,
        _: time::OffsetDateTime,
        _: time::OffsetDateTime,
        _: &MarcasVisibles,
        _: &str,
        _: kernel::Limite,
    ) -> Result<Vec<publicaciones_application::ports::outbound::FilaCalendario>, kernel::ErrorAlmacen> {
        Ok(vec![])
    }
    /// Simula una bandeja de fallos sin destinos.
    async fn no_salieron(
        &self,
        _: kernel::EmpresaId,
        _: &MarcasVisibles,
        _: &str,
        _: kernel::Limite,
    ) -> Result<Vec<publicaciones_application::ports::outbound::FilaCalendario>, kernel::ErrorAlmacen> {
        Ok(vec![])
    }
    /// Deja que la consulta de reglas use los valores iniciales.
    async fn reglas(
        &self,
        _: kernel::EmpresaId,
    ) -> Result<publicaciones_application::ports::outbound::ReglasGuardadas, kernel::ErrorAlmacen> {
        Ok((None, vec![]))
    }
    /// Simula un destino invisible al consultar sus métricas.
    async fn metricas(
        &self,
        _: kernel::EmpresaId,
        _: DestinoId,
        _: &MarcasVisibles,
    ) -> Result<Option<Vec<publicaciones_application::ports::outbound::MetricaVista>>, kernel::ErrorAlmacen>
    {
        Ok(None)
    }
}

use publicaciones_application::ports::outbound::PublicacionId;
