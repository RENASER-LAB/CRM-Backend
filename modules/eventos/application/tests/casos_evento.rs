//! Comandos del evento: crear (todo o nada), editar y agregar una fecha; permisos, marcas y empresas.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod comun;

use comun::*;
use eventos_application::{CambioEvento, DatosDeEvento, ErrorDeEventos, Moneda};
use eventos_domain::{Cupos, ErrorEventos, EstadoRecordatorio, Modalidad, MomentoRecordatorio, NuevaFecha};
use kernel::{EmpresaId, MarcaId, Permiso};

const EMPRESA: EmpresaId = EmpresaId::desde(uuid::Uuid::from_u128(1));
const MARCA: MarcaId = MarcaId::desde(uuid::Uuid::from_u128(10));

fn fecha(inicia: time::OffsetDateTime) -> NuevaFecha {
    NuevaFecha {
        inicia_en: inicia,
        termina_en: None,
        modalidad: Modalidad::Presencial,
        lugar: Some("Auditorio".into()),
        enlace: None,
        cupos: Cupos::limitados(30).unwrap(),
    }
}

fn datos(nombre: &str, inicia: time::OffsetDateTime) -> DatosDeEvento {
    DatosDeEvento {
        marca: MARCA,
        nombre: nombre.into(),
        precio_centavos: 28_000,
        moneda: Moneda::Pen,
        dirige: Some(" Ana Paz ".into()),
        porcentaje_separacion: 50,
        enlace_grupo: None,
        fecha: fecha(inicia),
    }
}

fn gerencia() -> kernel::Actor {
    actor(EMPRESA, 5, &[Permiso::EventosManejar, Permiso::EventosVer])
}

fn base() -> Memoria {
    Memoria::nueva(EMPRESA, lima(2026, 12, 1, 9, 0))
}

#[tokio::test]
async fn crear_un_evento_guarda_producto_fecha_y_tres_recordatorios_con_su_plantilla() {
    let m = base();
    let creado = eventos_cmd(&m)
        .crear_evento(
            &gerencia(),
            EMPRESA,
            datos(" Taller   de liderazgo ", lima(2026, 12, 20, 18, 0)),
        )
        .await
        .unwrap();
    let e = m.estado();
    let p = e.productos.iter().find(|p| p.id == creado.producto).unwrap();
    assert_eq!(
        (p.nombre.as_str(), p.precio_centavos, p.marca),
        ("Taller de liderazgo", 28_000, MARCA)
    );
    assert_eq!(
        e.eventos
            .iter()
            .find(|x| x.producto == creado.producto)
            .unwrap()
            .dirige
            .as_deref(),
        Some("Ana Paz")
    );
    assert_eq!(e.fechas.len(), 1);
    let r: Vec<_> = e
        .recordatorios
        .iter()
        .map(|r| {
            (
                r.recordatorio.momento(),
                r.recordatorio.programado_para(),
                r.recordatorio.estado(),
            )
        })
        .collect();
    assert_eq!(r.len(), 3);
    assert_eq!(
        r[1],
        (
            MomentoRecordatorio::ConQr24Horas,
            lima(2026, 12, 19, 18, 0),
            EstadoRecordatorio::Programado
        )
    );
    assert_eq!(r[2].1, lima(2026, 12, 20, 16, 0));
    assert!(
        e.recordatorios
            .iter()
            .all(|r| r.plantilla == e.plantillas[r.recordatorio.momento().como_texto()])
    );
    assert_eq!(
        e.auditoria,
        vec!["evento.crear"],
        "una sola fila de auditoría, en la misma transacción"
    );
}

#[tokio::test]
async fn si_el_guardado_falla_no_queda_nada_a_medias() {
    let m = base();
    m.estado().fallar_al_guardar_evento = true;
    let r = eventos_cmd(&m)
        .crear_evento(&gerencia(), EMPRESA, datos("Taller", lima(2026, 12, 20, 18, 0)))
        .await;
    assert!(matches!(r, Err(ErrorDeEventos::Almacen(_))));
    let e = m.estado();
    assert!(
        (
            e.productos.len(),
            e.fechas.len(),
            e.recordatorios.len(),
            e.auditoria.len()
        ) == (0, 0, 0, 0)
    );
}

#[tokio::test]
async fn sin_plantilla_para_un_recordatorio_no_se_crea_nada() {
    let m = base();
    m.estado().plantillas.remove("2h-antes");
    let r = eventos_cmd(&m)
        .crear_evento(&gerencia(), EMPRESA, datos("Taller", lima(2026, 12, 20, 18, 0)))
        .await;
    assert_eq!(
        r,
        Err(ErrorDeEventos::SinPlantilla(MomentoRecordatorio::Antes2Horas))
    );
    assert!(m.estado().productos.is_empty());
}

#[tokio::test]
async fn un_evento_creado_con_menos_de_24_horas_conserva_el_recordatorio_atrasado_para_mandarlo_ya() {
    // Decisión del dueño (aclarado 13): el recordatorio con la hora pasada se manda de inmediato.
    let m = base();
    eventos_cmd(&m)
        .crear_evento(&gerencia(), EMPRESA, datos("Taller", lima(2026, 12, 1, 18, 0)))
        .await
        .unwrap();
    let e = m.estado();
    let ahora = lima(2026, 12, 1, 9, 0);
    assert_eq!(e.recordatorios.len(), 3);
    assert!(
        e.recordatorios
            .iter()
            .filter(|r| r.recordatorio.toca_enviar(ahora))
            .count()
            >= 2,
        "confirmación y 24 h salen ya"
    );
}

#[tokio::test]
async fn los_datos_invalidos_no_crean_nada() {
    let m = base();
    let c = eventos_cmd(&m);
    let g = gerencia();
    let ini = lima(2026, 12, 20, 18, 0);
    let mut d = datos("   ", ini);
    assert!(matches!(
        c.crear_evento(&g, EMPRESA, d.clone()).await,
        Err(ErrorDeEventos::Regla(ErrorEventos::Dato { campo: "nombre", .. }))
    ));
    d.nombre = "Taller".into();
    d.precio_centavos = -1;
    assert!(matches!(
        c.crear_evento(&g, EMPRESA, d.clone()).await,
        Err(ErrorDeEventos::Regla(ErrorEventos::Dato { campo: "precio", .. }))
    ));
    d.precio_centavos = 0;
    d.porcentaje_separacion = 101;
    assert!(matches!(
        c.crear_evento(&g, EMPRESA, d.clone()).await,
        Err(ErrorDeEventos::Regla(ErrorEventos::Dato {
            campo: "porcentaje_separacion",
            ..
        }))
    ));
    d.porcentaje_separacion = 100;
    d.fecha.termina_en = Some(ini);
    assert!(matches!(
        c.crear_evento(&g, EMPRESA, d).await,
        Err(ErrorDeEventos::Regla(ErrorEventos::Dato {
            campo: "termina_en",
            ..
        }))
    ));
    assert!(m.estado().productos.is_empty());
}

#[tokio::test]
async fn editar_cambia_solo_lo_pedido_y_limpia_los_textos() {
    let m = base();
    let c = eventos_cmd(&m);
    let creado = c
        .crear_evento(&gerencia(), EMPRESA, datos("Taller", lima(2026, 12, 20, 18, 0)))
        .await
        .unwrap();
    let cambio = CambioEvento {
        nombre: Some("  Retiro  ".into()),
        dirige: Some(Some("  ".into())),
        porcentaje_separacion: Some(30),
        ..CambioEvento::default()
    };
    c.editar_evento(&gerencia(), EMPRESA, creado.producto, cambio)
        .await
        .unwrap();
    let e = m.estado();
    let p = e.productos.iter().find(|p| p.id == creado.producto).unwrap();
    assert_eq!((p.nombre.as_str(), p.precio_centavos), ("Retiro", 28_000));
    let x = e.eventos.iter().find(|x| x.producto == creado.producto).unwrap();
    assert_eq!((x.dirige.clone(), x.porcentaje), (None, 30));
    assert_eq!(e.auditoria, vec!["evento.crear", "evento.editar"]);
}

#[tokio::test]
async fn agregar_una_fecha_trae_sus_tres_recordatorios() {
    let m = base();
    let c = eventos_cmd(&m);
    let creado = c
        .crear_evento(&gerencia(), EMPRESA, datos("Taller", lima(2026, 12, 20, 18, 0)))
        .await
        .unwrap();
    let nueva = c
        .agregar_fecha(
            &gerencia(),
            EMPRESA,
            creado.producto,
            fecha(lima(2027, 1, 10, 10, 0)),
        )
        .await
        .unwrap();
    {
        let e = m.estado();
        assert_eq!(e.fechas.len(), 2);
        assert_eq!(e.recordatorios.iter().filter(|r| r.fecha == nueva).count(), 3);
    }
    let tarde = c
        .agregar_fecha(
            &gerencia(),
            EMPRESA,
            creado.producto,
            NuevaFecha {
                termina_en: Some(lima(2027, 1, 10, 9, 0)),
                ..fecha(lima(2027, 1, 10, 10, 0))
            },
        )
        .await;
    assert!(matches!(tarde, Err(ErrorDeEventos::Regla(_))));
    c.editar_fecha(&gerencia(), EMPRESA, nueva, fecha(lima(2027, 1, 11, 10, 0)))
        .await
        .unwrap();
    assert_eq!(
        m.estado()
            .fechas
            .iter()
            .find(|f| f.0 == nueva)
            .unwrap()
            .2
            .inicia_en(),
        lima(2027, 1, 11, 10, 0)
    );
}
