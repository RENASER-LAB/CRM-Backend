//! Las devoluciones por aprobar (spec 020, aclarado 27): solo las ve quien puede decidirlas, solo las de las marcas que ve, y cada
//! una llega con la persona y el evento sin pedir los contactos de a uno.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod comun;

use comun::*;
use eventos_api::{PagoId, ProductoId, ReembolsoId};
use eventos_application::{DevolucionLeida, ErrorDeEventos, Moneda};
use kernel::{ContactoId, EmpresaId, Limite, MarcaId, MarcasVisibles, Permiso, UsuarioId};

const EMPRESA: EmpresaId = EmpresaId::desde(uuid::Uuid::from_u128(1));
const ESCUELA: MarcaId = MarcaId::desde(uuid::Uuid::from_u128(10));
const CONSULTORA: MarcaId = MarcaId::desde(uuid::Uuid::from_u128(20));

/// Una devolución de S/ 280 del contacto `n`, pedida a esa hora del 2 de diciembre.
fn devolucion(n: u128, producto: ProductoId, evento: &str, hora: u8) -> DevolucionLeida {
    DevolucionLeida {
        id: ReembolsoId::desde(uuid(500 + n)),
        pago: PagoId::desde(uuid(600 + n)),
        contacto: ContactoId::desde(uuid(n)),
        producto,
        evento: evento.into(),
        monto_centavos: 28_000,
        moneda: Moneda::Pen,
        motivo: "Pagó dos veces".into(),
        solicitado_por: UsuarioId::desde(uuid(7)),
        solicitado_en: lima(2026, 12, 2, hora, 0),
    }
}

/// Dos eventos, uno por marca: el taller tiene dos devoluciones (la de Luis se pidió antes que la de Ana) y el retiro, una.
fn con_devoluciones() -> Memoria {
    let m = Memoria::nueva(EMPRESA, lima(2026, 12, 3, 9, 0));
    for (n, nombre) in [(1, "Ana Paredes"), (2, "Luis Rojas"), (3, "Carmen Mendoza")] {
        m.contacto(n, nombre, "1", "+51987654321");
    }
    let (taller, _) = m.evento(ESCUELA, "Taller de liderazgo", 28_000, None);
    let (retiro, _) = m.evento(CONSULTORA, "Retiro", 28_000, None);
    m.estado().devoluciones = vec![
        devolucion(1, taller, "Taller de liderazgo", 12),
        devolucion(2, taller, "Taller de liderazgo", 9),
        devolucion(3, retiro, "Retiro", 10),
    ];
    m
}

#[tokio::test]
async fn las_devoluciones_llegan_con_su_persona_y_su_evento_primero_la_que_mas_espera() {
    // Aceptación: 020-V16
    let m = con_devoluciones();
    let gerencia = actor(EMPRESA, 9, &[Permiso::ReembolsosAprobar]);
    let lista = consultas(&m)
        .devoluciones_por_aprobar(&gerencia, EMPRESA, Limite::desde(None))
        .await
        .unwrap();
    let r: Vec<_> = lista
        .iter()
        .map(|d| {
            (
                d.contacto.as_ref().unwrap().nombre.as_str(),
                d.evento.nombre.as_str(),
            )
        })
        .collect();
    assert_eq!(
        r,
        [
            ("Luis Rojas", "Taller de liderazgo"),
            ("Carmen Mendoza", "Retiro"),
            ("Ana Paredes", "Taller de liderazgo")
        ]
    );
    let primera = &lista[0];
    assert_eq!(
        (primera.monto_centavos, primera.moneda, primera.motivo.as_str()),
        (28_000, "PEN", "Pagó dos veces")
    );
    assert_eq!(primera.solicitado_por, UsuarioId::desde(uuid(7)));
    assert_eq!(m.estado().viajes_contactos, 1, "sin N+1");
    let una = consultas(&m)
        .devoluciones_por_aprobar(&gerencia, EMPRESA, Limite::desde(Some(1)))
        .await
        .unwrap();
    assert_eq!(una.len(), 1, "respeta el límite");
}

#[tokio::test]
async fn solo_las_ve_quien_puede_decidirlas_y_solo_las_de_sus_marcas() {
    // Aceptación: 020-V16
    // Seguridad: permiso, empresa ajena y marca que no se ve
    let m = con_devoluciones();
    let c = consultas(&m);
    let limite = Limite::desde(None);
    let atencion = actor(EMPRESA, 7, &[Permiso::PagosValidar, Permiso::ReembolsosRegistrar]);
    assert_eq!(
        c.devoluciones_por_aprobar(&atencion, EMPRESA, limite)
            .await
            .unwrap_err(),
        ErrorDeEventos::SinPermiso,
        "pedir una devolución no deja ver las de los demás"
    );
    let ajeno = actor(EmpresaId::desde(uuid(2)), 9, &[Permiso::ReembolsosAprobar]);
    assert_eq!(
        c.devoluciones_por_aprobar(&ajeno, EMPRESA, limite)
            .await
            .unwrap_err(),
        ErrorDeEventos::EmpresaNoExiste
    );
    let restringido = actor(EMPRESA, 8, &[Permiso::ReembolsosAprobar]);
    let suyas = |marcas| {
        m.estado()
            .marcas
            .insert(UsuarioId::desde(uuid(8)), MarcasVisibles::Solo(marcas));
    };
    suyas(vec![CONSULTORA]);
    let lista = c
        .devoluciones_por_aprobar(&restringido, EMPRESA, limite)
        .await
        .unwrap();
    assert_eq!(lista.len(), 1);
    assert_eq!(lista[0].evento.nombre, "Retiro");
    suyas(vec![]);
    let viajes = m.estado().viajes_contactos;
    assert!(
        c.devoluciones_por_aprobar(&restringido, EMPRESA, limite)
            .await
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        m.estado().viajes_contactos,
        viajes,
        "sin devoluciones no se piden contactos"
    );
}
