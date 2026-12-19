//! Comandos de los recordatorios: registrar el envío una sola vez por inscripción y marcar enviado.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod comun;

use comun::*;
use eventos_api::{FechaEventoId, InscripcionId, ProductoId};
use eventos_application::{DatosDeInscripcion, ErrorDeEventos};
use eventos_domain::{ErrorEventos, EstadoRecordatorio};
use kernel::{ContactoId, EmpresaId, MarcaId, Permiso};

const EMPRESA: EmpresaId = EmpresaId::desde(uuid::Uuid::from_u128(1));
const MARCA: MarcaId = MarcaId::desde(uuid::Uuid::from_u128(10));

fn atencion() -> kernel::Actor {
    actor(
        EMPRESA,
        7,
        &[Permiso::InscripcionesManejar, Permiso::EventosManejar],
    )
}

/// Un evento de 1 cupo con una inscrita (contacto 100), a las 9:00 del 1/12.
async fn lleno() -> (Memoria, ProductoId, FechaEventoId, InscripcionId) {
    let m = Memoria::nueva(EMPRESA, lima(2026, 12, 1, 9, 0));
    let (producto, fecha) = m.evento(MARCA, "Taller", 100, Some(1));
    let d = DatosDeInscripcion {
        fecha,
        contacto: ContactoId::desde(uuid(100)),
        lead: None,
        acompanantes: 0,
        limite_pago: None,
    };
    let id = inscripciones_cmd(&m)
        .inscribir(&atencion(), EMPRESA, d)
        .await
        .unwrap()
        .id;
    (m, producto, fecha, id)
}

#[tokio::test]
async fn registrar_el_envio_de_un_recordatorio_una_sola_vez_por_inscripcion() {
    let (m, producto, _, inscrita) = lleno().await;
    let recordatorio = {
        let ahora = lima(2026, 12, 1, 9, 0);
        let fecha = m.estado().fechas[0].0;
        let mut lista = Vec::new();
        for (i, r) in eventos_domain::recordatorios_iniciales(lima(2026, 12, 20, 18, 0), ahora)
            .unwrap()
            .into_iter()
            .enumerate()
        {
            let id = eventos_api::RecordatorioId::desde(uuid(500 + i as u128));
            m.estado().recordatorios.push(FilaRecordatorio {
                id,
                fecha,
                producto,
                plantilla: Some(kernel::PlantillaId::desde(uuid(9))),
                recordatorio: r,
            });
            lista.push(id);
        }
        lista[1]
    };
    let c = recordatorios_cmd(&m);
    assert!(
        c.registrar_envio(&atencion(), EMPRESA, recordatorio, inscrita, Some(mensaje(7)))
            .await
            .unwrap()
    );
    assert!(
        !c.registrar_envio(&atencion(), EMPRESA, recordatorio, inscrita, None)
            .await
            .unwrap(),
        "no se duplica"
    );
    assert_eq!(m.estado().envios.len(), 1);
    assert_eq!(m.auditoria_con("recordatorio.envio"), 1);
    c.marcar_enviado(&atencion(), EMPRESA, recordatorio)
        .await
        .unwrap();
    assert_eq!(
        m.estado().recordatorios[1].recordatorio.estado(),
        EstadoRecordatorio::Enviado
    );
    assert!(matches!(
        c.marcar_enviado(&atencion(), EMPRESA, recordatorio).await,
        Err(ErrorDeEventos::Regla(ErrorEventos::Transicion { .. }))
    ));
}

#[tokio::test]
async fn un_recordatorio_o_una_inscripcion_de_otra_fecha_no_existe() {
    // Seguridad: el envío solo se registra entre un recordatorio y una inscripción de la misma fecha, con eventos:manejar
    let (m, producto, _, inscrita) = lleno().await;
    let otra_fecha = eventos_api::FechaEventoId::desde(uuid(777));
    let id = eventos_api::RecordatorioId::desde(uuid(600));
    m.estado().recordatorios.push(FilaRecordatorio {
        id,
        fecha: otra_fecha,
        producto,
        plantilla: Some(kernel::PlantillaId::desde(uuid(9))),
        recordatorio: eventos_domain::recordatorios_iniciales(
            lima(2026, 12, 20, 18, 0),
            lima(2026, 12, 1, 9, 0),
        )
        .unwrap()[0],
    });
    let c = recordatorios_cmd(&m);
    assert_eq!(
        c.registrar_envio(&atencion(), EMPRESA, id, inscrita, None)
            .await
            .unwrap_err(),
        ErrorDeEventos::NoExiste
    );
    let sin_permiso = actor(EMPRESA, 9, &[Permiso::EventosVer]);
    assert_eq!(
        c.registrar_envio(&sin_permiso, EMPRESA, id, inscrita, None)
            .await
            .unwrap_err(),
        ErrorDeEventos::SinPermiso
    );
    assert!(m.estado().envios.is_empty());
}
