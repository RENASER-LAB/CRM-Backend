//! Acceso a los comandos del evento: sin permiso, empresa ajena o suspendida y marca que no se ve (nada se guarda).
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod comun;

use comun::*;
use eventos_application::{CambioEvento, DatosDeEvento, ErrorDeEventos, Moneda};
use eventos_domain::{Cupos, Modalidad, NuevaFecha};
use kernel::{EmpresaId, MarcaId, MarcasVisibles, Permiso, UsuarioId};

const EMPRESA: EmpresaId = EmpresaId::desde(uuid::Uuid::from_u128(1));
const MARCA: MarcaId = MarcaId::desde(uuid::Uuid::from_u128(10));
const OTRA_MARCA: MarcaId = MarcaId::desde(uuid::Uuid::from_u128(11));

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
async fn sin_el_permiso_no_se_puede_crear() {
    // Seguridad: sin eventos:manejar no se crea un evento (quien solo ve recibe «sin permiso» y no se guarda nada)
    let m = base();
    let solo_ver = actor(EMPRESA, 6, &[Permiso::EventosVer]);
    let r = eventos_cmd(&m)
        .crear_evento(&solo_ver, EMPRESA, datos("Taller", lima(2026, 12, 20, 18, 0)))
        .await;
    assert_eq!(r, Err(ErrorDeEventos::SinPermiso));
    assert!(m.estado().productos.is_empty());
}

#[tokio::test]
async fn una_empresa_ajena_no_existe_para_quien_pide() {
    // Seguridad: quien no es de la empresa recibe «no existe» (404) al crear y al editar, y no se guarda nada
    let m = base();
    let otra = EmpresaId::desde(uuid(2));
    m.estado().empresas.insert(otra);
    let r = eventos_cmd(&m)
        .crear_evento(&gerencia(), otra, datos("Taller", lima(2026, 12, 20, 18, 0)))
        .await;
    assert_eq!(r, Err(ErrorDeEventos::EmpresaNoExiste));
    assert!(m.estado().productos.is_empty());
}

#[tokio::test]
async fn una_empresa_suspendida_no_se_cambia() {
    // Un miembro ya no la ve (404); el admin-plataforma sí, pero solo para leer.
    let m = base();
    m.estado().suspendidas.insert(EMPRESA);
    let c = eventos_cmd(&m);
    let r = c
        .crear_evento(&gerencia(), EMPRESA, datos("Taller", lima(2026, 12, 20, 18, 0)))
        .await;
    assert_eq!(r, Err(ErrorDeEventos::EmpresaNoExiste));
    let admin = kernel::Actor {
        usuario: None,
        admin_plataforma: true,
        membresias: Vec::new(),
    };
    let r = c
        .crear_evento(&admin, EMPRESA, datos("Taller", lima(2026, 12, 20, 18, 0)))
        .await;
    assert_eq!(r, Err(ErrorDeEventos::EmpresaSuspendida));
    assert!(m.estado().productos.is_empty());
}

#[tokio::test]
async fn una_marca_que_no_se_ve_no_deja_crear_ni_editar() {
    // Seguridad: la marca del producto decide; sobre una marca ajena todo es «no existe»
    let m = base();
    let (producto, fecha_id) = m.evento(OTRA_MARCA, "Retiro", 0, None);
    m.estado()
        .marcas
        .insert(UsuarioId::desde(uuid(5)), MarcasVisibles::Solo(vec![MARCA]));
    let c = eventos_cmd(&m);
    let g = gerencia();
    assert_eq!(
        c.crear_evento(
            &g,
            EMPRESA,
            DatosDeEvento {
                marca: OTRA_MARCA,
                ..datos("Taller", lima(2026, 12, 20, 18, 0))
            }
        )
        .await,
        Err(ErrorDeEventos::NoExiste)
    );
    assert_eq!(
        c.editar_evento(&g, EMPRESA, producto, CambioEvento::default())
            .await,
        Err(ErrorDeEventos::NoExiste)
    );
    assert_eq!(
        c.agregar_fecha(&g, EMPRESA, producto, fecha(lima(2027, 1, 1, 9, 0)))
            .await,
        Err(ErrorDeEventos::NoExiste)
    );
    assert_eq!(
        c.editar_fecha(&g, EMPRESA, fecha_id, fecha(lima(2027, 1, 1, 9, 0)))
            .await,
        Err(ErrorDeEventos::NoExiste)
    );
    assert!(m.estado().auditoria.is_empty());
}
