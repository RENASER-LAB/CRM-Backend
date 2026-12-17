//! Acceso a las consultas de eventos: lo de una marca que la persona no ve, sin permiso o de otra empresa no se muestra.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod comun;

use comun::*;
use eventos_api::{FechaEventoId, ProductoId};
use eventos_application::{DatosDeInscripcion, ErrorDeEventos, Periodo};
use kernel::{ContactoId, EmpresaId, Limite, MarcaId, MarcasVisibles, Permiso, UsuarioId};

const EMPRESA: EmpresaId = EmpresaId::desde(uuid::Uuid::from_u128(1));
const MARCA: MarcaId = MarcaId::desde(uuid::Uuid::from_u128(10));
const OTRA: MarcaId = MarcaId::desde(uuid::Uuid::from_u128(11));

fn todo() -> kernel::Actor {
    actor(
        EMPRESA,
        7,
        &[
            Permiso::EventosVer,
            Permiso::EventosManejar,
            Permiso::InscripcionesManejar,
            Permiso::CheckinRegistrar,
        ],
    )
}

fn limite() -> Limite {
    Limite::desde(None)
}

fn contacto(n: u128) -> ContactoId {
    ContactoId::desde(uuid(n))
}

async fn inscribe(
    m: &Memoria,
    fecha: FechaEventoId,
    n: u128,
    acompanantes: i16,
) -> eventos_application::InscripcionHecha {
    let d = DatosDeInscripcion {
        fecha,
        contacto: contacto(n),
        lead: None,
        acompanantes,
        limite_pago: None,
    };
    inscripciones_cmd(m).inscribir(&todo(), EMPRESA, d).await.unwrap()
}

/// Un taller de pago con 3 inscritas (Ana, Luis y Carmen) y sus contactos, a las 9:00 del 1/12.
async fn taller() -> (Memoria, ProductoId, FechaEventoId) {
    let m = Memoria::nueva(EMPRESA, lima(2026, 12, 1, 9, 0));
    let (producto, fecha) = m.evento(MARCA, "Taller de liderazgo", 28_000, Some(10));
    m.contacto(1, "Ana Lucía Paredes", "72338871", "+51 987 654 214");
    m.contacto(2, "Luis Rojas", "40556947", "+51 912 345 947");
    m.contacto(3, "Carmen Mendoza", "45020580", "+51 999 111 580");
    for (n, a) in [(1, 1), (2, 0), (3, 0)] {
        let h = inscribe(&m, fecha, n, a).await;
        m.cobro(
            h.pedido_item.unwrap(),
            28_000,
            if n == 1 { 28_000 } else { 14_000 },
        );
    }
    (m, producto, fecha)
}

#[tokio::test]
async fn las_consultas_no_muestran_eventos_de_marcas_que_la_persona_no_ve() {
    // Seguridad: la lista, el resumen, el detalle, los inscritos y la puerta ocultan lo de una marca ajena
    let (m, producto, _) = taller().await;
    let (ajeno, _) = m.evento(OTRA, "Master", 100, None);
    m.estado()
        .marcas
        .insert(UsuarioId::desde(uuid(7)), MarcasVisibles::Solo(vec![MARCA]));
    let c = consultas(&m);
    let lista = c
        .eventos(&todo(), EMPRESA, Periodo::Proximos, limite())
        .await
        .unwrap();
    assert_eq!(
        lista.iter().map(|e| e.producto).collect::<Vec<_>>(),
        vec![producto],
        "solo la marca visible"
    );
    assert_eq!(
        c.evento(&todo(), EMPRESA, ajeno).await.unwrap_err(),
        ErrorDeEventos::NoExiste
    );
    assert_eq!(
        c.inscritos(&todo(), EMPRESA, ajeno, limite()).await.unwrap_err(),
        ErrorDeEventos::NoExiste
    );
    assert_eq!(
        c.lista_de_espera(&todo(), EMPRESA, ajeno, limite())
            .await
            .unwrap_err(),
        ErrorDeEventos::NoExiste
    );
    assert_eq!(
        c.puerta(&todo(), EMPRESA, ajeno, "", limite()).await.unwrap_err(),
        ErrorDeEventos::NoExiste
    );
    m.estado()
        .marcas
        .insert(UsuarioId::desde(uuid(7)), MarcasVisibles::Solo(vec![]));
    assert!(
        c.eventos(&todo(), EMPRESA, Periodo::Proximos, limite())
            .await
            .unwrap()
            .is_empty()
    );
}

#[tokio::test]
async fn sin_permiso_o_de_otra_empresa_las_consultas_se_niegan() {
    // Seguridad: ver exige eventos:ver y la empresa propia; la puerta exige checkin:registrar
    let (m, producto, _) = taller().await;
    let c = consultas(&m);
    let nadie = actor(EMPRESA, 9, &[]);
    assert_eq!(
        c.eventos(&nadie, EMPRESA, Periodo::Proximos, limite())
            .await
            .unwrap_err(),
        ErrorDeEventos::SinPermiso
    );
    assert_eq!(
        c.resumen(&nadie, EMPRESA).await.unwrap_err(),
        ErrorDeEventos::SinPermiso
    );
    let solo_ver = actor(EMPRESA, 9, &[Permiso::EventosVer]);
    assert_eq!(
        c.puerta(&solo_ver, EMPRESA, producto, "", limite())
            .await
            .unwrap_err(),
        ErrorDeEventos::SinPermiso
    );
    let otra = EmpresaId::desde(uuid(2));
    m.estado().empresas.insert(otra);
    assert_eq!(
        c.inscritos(&todo(), otra, producto, limite()).await.unwrap_err(),
        ErrorDeEventos::EmpresaNoExiste
    );
}
