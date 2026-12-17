//! Las tres vistas de pagos de los eventos: excepciones, pagos confirmados y cobranza. Lo calcula ventas (el cobro, la excepción y
//! los pagos llegan en un solo viaje); eventos les suma la persona y el evento. Basta `pagos:validar` o `eventos:manejar`.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod comun;

use comun::*;
use eventos_api::{FechaEventoId, PagoId, PedidoItemId};
use eventos_application::{DatosDeInscripcion, ErrorDeEventos, ExcepcionLeida, PagoLeido};
use kernel::{ContactoId, EmpresaId, Limite, MarcaId, MarcasVisibles, Permiso, UsuarioId};

const EMPRESA: EmpresaId = EmpresaId::desde(uuid::Uuid::from_u128(1));
const MARCA: MarcaId = MarcaId::desde(uuid::Uuid::from_u128(10));

fn atencion() -> kernel::Actor {
    actor(
        EMPRESA,
        7,
        &[Permiso::PagosValidar, Permiso::InscripcionesManejar],
    )
}

fn limite() -> Limite {
    Limite::desde(None)
}

fn pago(n: u128, estado: &str, monto: i64, hora: u8) -> PagoLeido {
    PagoLeido {
        id: PagoId::desde(uuid(n)),
        via: "yape".into(),
        monto_centavos: monto,
        estado: estado.into(),
        recibido_en: lima(2026, 12, 2, hora, 0),
    }
}

/// Un taller de 280,00 con tres inscritas: Ana pagó todo, Luis pagó un monto distinto y Carmen pagó dos veces.
async fn taller() -> (Memoria, FechaEventoId, [PedidoItemId; 3]) {
    let m = Memoria::nueva(EMPRESA, lima(2026, 12, 1, 9, 0));
    let (_, fecha) = m.evento(MARCA, "Taller de liderazgo", 28_000, Some(20));
    for (n, nombre) in [(1, "Ana Paredes"), (2, "Luis Rojas"), (3, "Carmen Mendoza")] {
        m.contacto(n, nombre, "1", "1");
    }
    let mut items = Vec::new();
    for n in 1..=3u128 {
        let d = DatosDeInscripcion {
            fecha,
            contacto: ContactoId::desde(uuid(n)),
            lead: None,
            acompanantes: 0,
            limite_pago: None,
        };
        items.push(
            inscripciones_cmd(&m)
                .inscribir(&atencion(), EMPRESA, d)
                .await
                .unwrap()
                .pedido_item
                .unwrap(),
        );
    }
    m.cobro(items[0], 28_000, 28_000);
    m.con_cobro(items[0], |c| c.pagos = vec![pago(11, "aprobado", 28_000, 10)]);
    m.cobro(items[1], 28_000, 25_000);
    m.con_cobro(items[1], |c| {
        c.excepcion = Some(ExcepcionLeida::MontoDistinto {
            pagado_centavos: 25_000,
            total_centavos: 28_000,
        });
        c.pagos = vec![pago(21, "aprobado", 25_000, 11)];
        c.enlace_enviado = true;
        c.etapa = "enlace_enviado".into();
    });
    m.cobro(items[2], 28_000, 56_000);
    m.con_cobro(items[2], |c| {
        c.excepcion = Some(ExcepcionLeida::Duplicado {
            pago: PagoId::desde(uuid(32)),
            monto_centavos: 28_000,
        });
        c.pagos = vec![
            pago(31, "aprobado", 28_000, 12),
            pago(32, "aprobado", 28_000, 13),
            pago(33, "rechazado", 10, 14),
        ];
    });
    (m, fecha, [items[0], items[1], items[2]])
}

#[tokio::test]
async fn las_excepciones_traen_la_persona_el_evento_y_lo_que_paso_con_un_solo_viaje() {
    let (m, ..) = taller().await;
    m.estado().viajes_cobros = 0;
    m.estado().viajes_contactos = 0;
    let lista = consultas(&m)
        .excepciones_de_pago(&atencion(), EMPRESA, limite())
        .await
        .unwrap();
    let r: Vec<_> = lista
        .iter()
        .map(|x| (x.tipo, x.detalle.as_str(), x.evento.nombre.as_str()))
        .collect();
    assert_eq!(r.len(), 2);
    assert!(r.contains(&("monto", "Pagó 250.00 PEN de 280.00 PEN", "Taller de liderazgo")));
    assert!(r.contains(&("duplicado", "Pagó dos veces 280.00 PEN", "Taller de liderazgo")));
    let duplicada = lista.iter().find(|x| x.tipo == "duplicado").unwrap();
    assert_eq!(duplicada.pago, Some(PagoId::desde(uuid(32))));
    assert_eq!(
        duplicada.inscripcion.contacto.as_ref().unwrap().nombre,
        "Carmen Mendoza"
    );
    let (cobros, contactos) = {
        let e = m.estado();
        (e.viajes_cobros, e.viajes_contactos)
    };
    assert_eq!((cobros, contactos), (1, 1), "sin N+1");
}

#[tokio::test]
async fn los_pagos_confirmados_son_los_aprobados_del_mas_nuevo_al_mas_viejo() {
    let (m, ..) = taller().await;
    let lista = consultas(&m)
        .pagos_confirmados(&atencion(), EMPRESA, limite())
        .await
        .unwrap();
    let ids: Vec<_> = lista.iter().map(|p| p.pago).collect();
    assert_eq!(
        ids,
        [32, 31, 21, 11].map(|n| PagoId::desde(uuid(n))),
        "el rechazado no cuenta"
    );
    assert_eq!(lista[0].via, "yape");
    assert_eq!(
        lista[3].inscripcion.contacto.as_ref().unwrap().nombre,
        "Ana Paredes"
    );
    let dos = consultas(&m)
        .pagos_confirmados(&atencion(), EMPRESA, Limite::desde(Some(2)))
        .await
        .unwrap();
    assert_eq!(dos.len(), 2);
}

#[tokio::test]
async fn la_cobranza_se_filtra_por_etapa_y_deja_fuera_a_las_gratuitas_y_canceladas() {
    let (m, fecha, items) = taller().await;
    let (_, gratis) = m.evento(MARCA, "Webinar", 0, None);
    let d = DatosDeInscripcion {
        fecha: gratis,
        contacto: ContactoId::desde(uuid(1)),
        lead: None,
        acompanantes: 0,
        limite_pago: None,
    };
    inscripciones_cmd(&m)
        .inscribir(&atencion(), EMPRESA, d)
        .await
        .unwrap();
    let c = consultas(&m);
    let todas = c.cobranza(&atencion(), EMPRESA, None, limite()).await.unwrap();
    assert_eq!(todas.len(), 3, "la gratuita no tiene cobro");
    let cobradas = c
        .cobranza(&atencion(), EMPRESA, Some("cobrado"), limite())
        .await
        .unwrap();
    // Ana pagó todo y Carmen pagó de más (duplicado): las dos están cobradas; Luis debe la diferencia.
    let mut nombres: Vec<_> = cobradas
        .iter()
        .map(|f| f.inscripcion.contacto.as_ref().unwrap().nombre.clone())
        .collect();
    nombres.sort();
    assert_eq!(nombres, ["Ana Paredes", "Carmen Mendoza"]);
    let con_enlace = c
        .cobranza(&atencion(), EMPRESA, Some("enlace_enviado"), limite())
        .await
        .unwrap();
    assert_eq!(con_enlace.len(), 1);
    assert!(con_enlace[0].inscripcion.cobro.as_ref().unwrap().enlace_enviado);
    let id_luis = m
        .estado()
        .inscripciones
        .iter()
        .find(|f| f.pedido_item == Some(items[1]))
        .unwrap()
        .id;
    inscripciones_cmd(&m)
        .cancelar(&atencion(), EMPRESA, id_luis)
        .await
        .unwrap();
    assert_eq!(
        c.cobranza(&atencion(), EMPRESA, None, limite())
            .await
            .unwrap()
            .len(),
        2,
        "una cancelada ya no se cobra"
    );
    let _ = fecha;
}

#[tokio::test]
async fn quien_valida_pagos_o_maneja_eventos_las_ve_y_quien_solo_ve_eventos_no() {
    // Seguridad: pagos:validar o eventos:manejar; solo eventos:ver no basta
    let (m, ..) = taller().await;
    let c = consultas(&m);
    let gerencia = actor(EMPRESA, 8, &[Permiso::EventosManejar]);
    assert_eq!(
        c.excepciones_de_pago(&gerencia, EMPRESA, limite())
            .await
            .unwrap()
            .len(),
        2
    );
    let solo_ver = actor(EMPRESA, 9, &[Permiso::EventosVer, Permiso::InscripcionesManejar]);
    assert_eq!(
        c.excepciones_de_pago(&solo_ver, EMPRESA, limite())
            .await
            .unwrap_err(),
        ErrorDeEventos::SinPermiso
    );
    assert_eq!(
        c.pagos_confirmados(&solo_ver, EMPRESA, limite())
            .await
            .unwrap_err(),
        ErrorDeEventos::SinPermiso
    );
    assert_eq!(
        c.cobranza(&solo_ver, EMPRESA, None, limite()).await.unwrap_err(),
        ErrorDeEventos::SinPermiso
    );
    let otra = EmpresaId::desde(uuid(2));
    m.estado().empresas.insert(otra);
    assert_eq!(
        c.cobranza(&atencion(), otra, None, limite()).await.unwrap_err(),
        ErrorDeEventos::EmpresaNoExiste
    );
}

#[tokio::test]
async fn las_vistas_de_pagos_ocultan_los_eventos_de_marcas_que_la_persona_no_ve() {
    // Seguridad: la marca del producto decide qué cobranza se ve
    let (m, ..) = taller().await;
    m.estado().marcas.insert(
        UsuarioId::desde(uuid(7)),
        MarcasVisibles::Solo(vec![MarcaId::desde(uuid(99))]),
    );
    let c = consultas(&m);
    assert!(
        c.excepciones_de_pago(&atencion(), EMPRESA, limite())
            .await
            .unwrap()
            .is_empty()
    );
    assert!(
        c.pagos_confirmados(&atencion(), EMPRESA, limite())
            .await
            .unwrap()
            .is_empty()
    );
    assert!(
        c.cobranza(&atencion(), EMPRESA, None, limite())
            .await
            .unwrap()
            .is_empty()
    );
}
