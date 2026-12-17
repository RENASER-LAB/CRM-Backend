//! Cambios a un evento ya creado: editar, agregar y editar una fecha (con sus recordatorios) y el conflicto si ya cambió.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod comun;

use comun::*;
use eventos_application::{CambioEvento, DatosDeEvento, ErrorDeEventos, Moneda};
use eventos_domain::{Cupos, Modalidad, NuevaFecha};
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
async fn editar_una_fecha_reprograma_sus_recordatorios_no_enviados_y_compara_con_el_estado_de_antes() {
    // Aclarado 20 del dueño: 24 h y 2 h se mueven; la confirmación no; uno enviado no se toca.
    let m = base();
    let c = eventos_cmd(&m);
    let creado = c
        .crear_evento(&gerencia(), EMPRESA, datos("Taller", lima(2026, 12, 20, 18, 0)))
        .await
        .unwrap();
    let enviado = m.estado().recordatorios[2].id;
    recordatorios_cmd(&m)
        .marcar_enviado(&gerencia(), EMPRESA, enviado)
        .await
        .unwrap();
    c.editar_fecha(
        &gerencia(),
        EMPRESA,
        creado.fecha,
        fecha(lima(2026, 12, 25, 10, 0)),
    )
    .await
    .unwrap();
    let horas: Vec<_> = m
        .estado()
        .recordatorios
        .iter()
        .map(|r| r.recordatorio.programado_para())
        .collect();
    assert_eq!(horas[0], lima(2026, 12, 1, 9, 0), "la confirmación no se mueve");
    assert_eq!(horas[1], lima(2026, 12, 24, 10, 0));
    assert_eq!(horas[2], lima(2026, 12, 20, 16, 0), "el enviado no se toca");
    // Una hora nueva que ya pasó sale de inmediato.
    c.editar_fecha(
        &gerencia(),
        EMPRESA,
        creado.fecha,
        fecha(lima(2026, 12, 1, 12, 0)),
    )
    .await
    .unwrap();
    assert!(
        m.estado().recordatorios[1]
            .recordatorio
            .toca_enviar(lima(2026, 12, 1, 9, 0))
    );
}

#[tokio::test]
async fn un_cambio_sobre_un_evento_que_ya_cambio_es_conflicto() {
    // Nada de «gana el último»: el adaptador aplica el cambio solo si la fila sigue como se leyó.
    use eventos_application::{EventoAntes, GuardarEvento};
    let m = base();
    let creado = eventos_cmd(&m)
        .crear_evento(&gerencia(), EMPRESA, datos("Taller", lima(2026, 12, 20, 18, 0)))
        .await
        .unwrap();
    let antes = EventoAntes {
        nombre: "Taller".into(),
        precio_centavos: 28_000,
        dirige: Some("Ana Paz".into()),
        porcentaje_separacion: 50,
        enlace_grupo: None,
    };
    let autor = kernel::Autor::equipo(&gerencia());
    let cambio = CambioEvento {
        nombre: Some("Otro".into()),
        ..CambioEvento::default()
    };
    // Otra persona cambia el nombre primero.
    m.editar_evento(EMPRESA, &autor, creado.producto, &antes, &cambio)
        .await
        .unwrap();
    let r = m
        .editar_evento(EMPRESA, &autor, creado.producto, &antes, &cambio)
        .await;
    assert_eq!(r, Err(eventos_application::ErrorGuardar::Conflicto));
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
