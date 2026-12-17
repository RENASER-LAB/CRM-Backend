//! El trabajo que vence ofertas sin que nadie lo pida (020-E12), con dobles: ofrece al siguiente cuando la oferta venció, no
//! hace nada mientras la oferta sigue vigente, salta la empresa suspendida y la fecha que no existe sin frenar a las demás, y
//! corta si la base no responde.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod comun;

use comun::*;
use eventos_api::FechaEventoId;
use eventos_application::{
    BuscarOfertasVencidas, DatosDeInscripcion, ErrorDeEventos, FechaConOfertaVencida, TrabajoDeOfertas,
};
use kernel::{ContactoId, EmpresaId, ErrorAlmacen, MarcaId, Permiso};
use std::sync::Arc;
use time::OffsetDateTime;

const EMPRESA: EmpresaId = EmpresaId::desde(uuid::Uuid::from_u128(1));
const MARCA: MarcaId = MarcaId::desde(uuid::Uuid::from_u128(10));

/// El buscador de mentira: devuelve siempre las mismas fechas, o falla como una base caída.
struct Buscador(Result<Vec<FechaConOfertaVencida>, ErrorAlmacen>);

impl BuscarOfertasVencidas for Buscador {
    async fn fechas_con_ofertas_vencidas(
        &self,
        _ahora: OffsetDateTime,
        _tope: u16,
    ) -> Result<Vec<FechaConOfertaVencida>, ErrorAlmacen> {
        self.0.clone()
    }
}

type Trabajo = TrabajoDeOfertas<Buscador, Memoria, Memoria, Memoria, Memoria, Memoria, Memoria>;

fn atencion() -> kernel::Actor {
    actor(
        EMPRESA,
        7,
        &[
            Permiso::InscripcionesManejar,
            Permiso::EventosManejar,
            Permiso::EventosVer,
        ],
    )
}

fn contacto(n: u128) -> ContactoId {
    ContactoId::desde(uuid(n))
}

/// El trabajo sobre la «base» de mentira, con un buscador que da esas fechas.
fn trabajo(m: &Memoria, fechas: Vec<FechaConOfertaVencida>) -> Trabajo {
    TrabajoDeOfertas {
        buscar: Buscador(Ok(fechas)),
        espera: Arc::new(espera_cmd(m)),
    }
}

/// Un evento de 1 cupo: se inscribe 100 y se cancela, esperan 1 y 2, y a las 8:00 del 2/12 se ofrece el cupo a 1.
async fn con_oferta_a_1() -> (Memoria, FechaEventoId) {
    let m = Memoria::nueva(EMPRESA, lima(2026, 12, 1, 9, 0));
    let (_, fecha) = m.evento(MARCA, "Taller", 100, Some(1));
    let d = DatosDeInscripcion {
        fecha,
        contacto: contacto(100),
        lead: None,
        acompanantes: 0,
        limite_pago: None,
    };
    let inscrita = inscripciones_cmd(&m)
        .inscribir(&atencion(), EMPRESA, d)
        .await
        .unwrap()
        .id;
    let c = espera_cmd(&m);
    c.anotar(&atencion(), EMPRESA, fecha, contacto(1)).await.unwrap();
    m.poner_hora(lima(2026, 12, 1, 10, 0));
    c.anotar(&atencion(), EMPRESA, fecha, contacto(2)).await.unwrap();
    inscripciones_cmd(&m)
        .cancelar(&atencion(), EMPRESA, inscrita)
        .await
        .unwrap();
    m.poner_hora(lima(2026, 12, 2, 8, 0));
    let primera = c.ofrecer_siguiente(&atencion(), EMPRESA, fecha).await.unwrap();
    assert_eq!(primera.map(|o| o.contacto), Some(contacto(1)));
    (m, fecha)
}

/// Quiénes tienen ahora una oferta vigente en la fecha.
fn con_oferta_vigente(m: &Memoria, fecha: FechaEventoId) -> Vec<ContactoId> {
    let e = m.estado();
    let ahora = e.ahora.unwrap();
    e.espera
        .iter()
        .filter(|f| f.fecha == fecha && f.espera.oferta().is_some_and(|o| o.hasta() > ahora))
        .map(|f| f.espera.contacto())
        .collect()
}

#[tokio::test]
async fn la_oferta_vencida_pasa_al_siguiente_sin_que_nadie_lo_pida() {
    // Aceptación: 020-E12
    let (m, fecha) = con_oferta_a_1().await;
    let t = trabajo(
        &m,
        vec![FechaConOfertaVencida {
            empresa: EMPRESA,
            fecha,
        }],
    );
    // Todavía vigente: la pasada revisa la fecha, pero no hay cupo libre que ofrecer.
    m.poner_hora(lima(2026, 12, 2, 19, 59));
    let antes = t.pasada().await.unwrap();
    assert_eq!((antes.fechas, antes.ofertas), (1, 0));
    assert!(antes.sin_trabajo());
    // A las 12 horas justas venció: el cupo pasa a 2 sin que nadie lo pida, y queda auditado.
    m.poner_hora(lima(2026, 12, 2, 20, 0));
    let auditadas = m.auditoria_con("espera.ofrecer");
    let pasada = t.pasada().await.unwrap();
    assert_eq!((pasada.fechas, pasada.ofertas), (1, 1));
    assert!(!pasada.sin_trabajo() && pasada.fallidas.is_empty());
    assert_eq!(con_oferta_vigente(&m, fecha), vec![contacto(2)]);
    assert_eq!(m.auditoria_con("espera.ofrecer"), auditadas + 1);
    // Otra pasada a la misma hora no ofrece dos veces: el único cupo ya está reservado para 2.
    assert_eq!(t.pasada().await.unwrap().ofertas, 0);
}

#[tokio::test]
async fn la_empresa_suspendida_y_la_fecha_que_no_existe_se_saltan_sin_frenar_a_las_demas() {
    let (m, fecha) = con_oferta_a_1().await;
    m.poner_hora(lima(2026, 12, 2, 20, 0));
    let otra = EmpresaId::desde(uuid(77));
    m.estado().empresas.insert(otra);
    m.estado().suspendidas.insert(otra);
    let fantasma = FechaEventoId::desde(uuid(555));
    let t = trabajo(
        &m,
        vec![
            FechaConOfertaVencida { empresa: otra, fecha },
            FechaConOfertaVencida {
                empresa: EMPRESA,
                fecha: fantasma,
            },
            FechaConOfertaVencida {
                empresa: EMPRESA,
                fecha,
            },
        ],
    );
    let pasada = t.pasada().await.unwrap();
    assert_eq!((pasada.fechas, pasada.ofertas), (3, 1), "la tercera sí ofrece");
    let errores: Vec<_> = pasada.fallidas.iter().map(|(_, e)| e.clone()).collect();
    assert_eq!(
        errores,
        vec![ErrorDeEventos::EmpresaSuspendida, ErrorDeEventos::NoExiste]
    );
}

#[tokio::test]
async fn si_la_base_no_responde_la_pasada_corta_con_el_error() {
    let (m, _) = con_oferta_a_1().await;
    let t = TrabajoDeOfertas {
        buscar: Buscador(Err(ErrorAlmacen::NoDisponible)),
        espera: Arc::new(espera_cmd(&m)),
    };
    assert_eq!(t.pasada().await.unwrap_err(), ErrorAlmacen::NoDisponible);
}

#[tokio::test]
async fn desde_que_la_fecha_empieza_el_trabajo_no_ofrece_mas_cupos() {
    // Aceptación: 020-E13
    // La fecha de prueba empieza el 20/12 a las 18:00; la oferta a 1 venció el 2/12 a las 20:00 y hay un cupo libre.
    let (m, fecha) = con_oferta_a_1().await;
    let t = trabajo(
        &m,
        vec![FechaConOfertaVencida {
            empresa: EMPRESA,
            fecha,
        }],
    );
    m.poner_hora(lima(2026, 12, 20, 18, 0));
    let pasada = t.pasada().await.unwrap();
    assert_eq!((pasada.fechas, pasada.ofertas), (1, 0), "ya empezó: no se ofrece");
    assert!(pasada.fallidas.is_empty(), "no es una falla");
    assert!(con_oferta_vigente(&m, fecha).is_empty());
    m.poner_hora(lima(2026, 12, 20, 17, 59));
    assert_eq!(t.pasada().await.unwrap().ofertas, 1, "un minuto antes sí");
}
