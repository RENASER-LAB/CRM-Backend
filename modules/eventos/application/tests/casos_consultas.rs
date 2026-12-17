//! Consultas de eventos: lista de próximos y realizados con embudo y recordatorios, resumen, inscritos con su cobro (sin N+1),
//! lista de espera con posiciones y la búsqueda de la puerta. Todo filtrado por las marcas que ve la persona.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod comun;

use comun::*;
use eventos_api::{FechaEventoId, ProductoId};
use eventos_application::{DatosDeInscripcion, Periodo};
use kernel::{ContactoId, EmpresaId, Limite, MarcaId, Permiso};

const EMPRESA: EmpresaId = EmpresaId::desde(uuid::Uuid::from_u128(1));
const MARCA: MarcaId = MarcaId::desde(uuid::Uuid::from_u128(10));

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
async fn la_lista_separa_proximos_y_realizados_con_su_embudo() {
    let (m, producto, fecha) = taller().await;
    m.evento_realizado(MARCA, "Retiro");
    puerta_cmd(&m)
        .check_in(&todo(), EMPRESA, producto, "tal 1")
        .await
        .unwrap();
    let c = consultas(&m);
    let proximos = c
        .eventos(&todo(), EMPRESA, Periodo::Proximos, limite())
        .await
        .unwrap();
    assert_eq!(proximos.len(), 1);
    let e = &proximos[0];
    assert_eq!(
        (e.nombre.as_str(), e.precio_centavos, e.fechas[0].id),
        ("Taller de liderazgo", 28_000, fecha)
    );
    assert_eq!(
        (e.embudo.registrados, e.embudo.confirmados, e.embudo.asistieron),
        (3, 0, 1)
    );
    assert_eq!(e.recordatorios.len(), 0, "este doble no creó recordatorios");
    let realizados = c
        .eventos(&todo(), EMPRESA, Periodo::Realizados, limite())
        .await
        .unwrap();
    assert_eq!(
        realizados.iter().map(|e| e.nombre.as_str()).collect::<Vec<_>>(),
        ["Retiro"]
    );
}

#[tokio::test]
async fn el_evento_creado_muestra_sus_tres_recordatorios_y_a_cuantos_se_mandaron() {
    let m = Memoria::nueva(EMPRESA, lima(2026, 12, 1, 9, 0));
    let datos = eventos_application::DatosDeEvento {
        marca: MARCA,
        nombre: "Taller".into(),
        precio_centavos: 100,
        moneda: eventos_application::Moneda::Pen,
        dirige: None,
        porcentaje_separacion: 50,
        enlace_grupo: None,
        fecha: eventos_domain::NuevaFecha {
            inicia_en: lima(2026, 12, 20, 18, 0),
            termina_en: None,
            modalidad: eventos_domain::Modalidad::Presencial,
            lugar: None,
            enlace: None,
            cupos: eventos_domain::Cupos::ILIMITADOS,
        },
    };
    let creado = eventos_cmd(&m)
        .crear_evento(&todo(), EMPRESA, datos)
        .await
        .unwrap();
    let h = inscribe(&m, creado.fecha, 1, 0).await;
    let rid = m.estado().recordatorios[1].id;
    recordatorios_cmd(&m)
        .registrar_envio(&todo(), EMPRESA, rid, h.id, None)
        .await
        .unwrap();
    let e = consultas(&m)
        .evento(&todo(), EMPRESA, creado.producto)
        .await
        .unwrap();
    let r: Vec<_> = e
        .recordatorios
        .iter()
        .map(|r| (r.momento.as_str(), r.estado.as_str(), r.alcance))
        .collect();
    assert_eq!(
        r,
        [
            ("confirmacion", "programado", 0),
            ("24h-antes-con-qr", "programado", 1),
            ("2h-antes", "programado", 0)
        ]
    );
}

#[tokio::test]
async fn el_resumen_cuenta_registrados_proximos_y_el_porcentaje_de_asistencia_de_los_realizados() {
    let (m, ..) = taller().await;
    let (pasado, fecha_pasada) = m.evento_realizado(MARCA, "Retiro");
    for n in 1..=3 {
        inscribe(&m, fecha_pasada, n, 0).await;
    }
    puerta_cmd(&m)
        .check_in(&todo(), EMPRESA, pasado, "RET-0001")
        .await
        .unwrap();
    let r = consultas(&m).resumen(&todo(), EMPRESA).await.unwrap();
    assert_eq!(r.registrados_proximos, 3);
    assert_eq!(r.porcentaje_asistencia, 33, "1 de 3 redondeado");
}

#[tokio::test]
async fn los_inscritos_traen_persona_y_cobro_con_un_solo_viaje_a_cada_modulo() {
    let (m, producto, _) = taller().await;
    {
        let mut e = m.estado();
        e.viajes_cobros = 0;
        e.viajes_contactos = 0;
    }
    let lista = consultas(&m)
        .inscritos(&todo(), EMPRESA, producto, limite())
        .await
        .unwrap();
    assert_eq!(lista.len(), 3);
    let (cobros, contactos) = {
        let e = m.estado();
        (e.viajes_cobros, e.viajes_contactos)
    };
    assert_eq!((cobros, contactos), (1, 1), "sin N+1");
    let ana = &lista[0];
    assert_eq!(ana.contacto.as_ref().unwrap().nombre, "Ana Lucía Paredes");
    let cobro = ana.cobro.as_ref().unwrap();
    assert_eq!(
        (cobro.saldo_centavos, cobro.estado.as_str(), cobro.etapa.as_str()),
        (0, "pagado", "cobrado")
    );
    assert_eq!(lista[1].cobro.as_ref().unwrap().saldo_centavos, 14_000);
}

#[tokio::test]
async fn la_lista_de_espera_muestra_la_posicion_y_quien_tiene_oferta_vigente() {
    let m = Memoria::nueva(EMPRESA, lima(2026, 12, 1, 9, 0));
    let (producto, fecha) = m.evento(MARCA, "Retiro", 0, Some(1));
    m.contacto(1, "Ana", "1", "1");
    m.contacto(2, "Luis", "2", "2");
    m.contacto(3, "Carmen", "3", "3");
    let primera = inscribe(&m, fecha, 9, 0).await;
    let e = espera_cmd(&m);
    for (n, hora) in [(1, 10), (2, 11), (3, 12)] {
        m.poner_hora(lima(2026, 12, 1, hora, 0));
        e.anotar(&todo(), EMPRESA, fecha, contacto(n)).await.unwrap();
    }
    inscripciones_cmd(&m)
        .cancelar(&todo(), EMPRESA, primera.id)
        .await
        .unwrap();
    m.poner_hora(lima(2026, 12, 2, 8, 0));
    e.ofrecer_siguiente(&todo(), EMPRESA, fecha)
        .await
        .unwrap()
        .unwrap();
    m.poner_hora(lima(2026, 12, 2, 9, 0));
    let lista = consultas(&m)
        .lista_de_espera(&todo(), EMPRESA, producto, limite())
        .await
        .unwrap();
    let r: Vec<_> = lista
        .iter()
        .map(|v| {
            (
                v.contacto.as_ref().unwrap().nombre.as_str(),
                v.posicion,
                v.oferta_hasta.is_some(),
            )
        })
        .collect();
    assert_eq!(
        r,
        [
            ("Luis", Some(1), false),
            ("Carmen", Some(2), false),
            ("Ana", None, true)
        ]
    );
    assert_eq!(lista[2].oferta_hasta, Some(lima(2026, 12, 2, 20, 0)));
}

#[tokio::test]
async fn la_puerta_busca_por_codigo_nombre_dni_y_telefono_y_cuenta_todo_el_evento() {
    let (m, producto, _) = taller().await;
    puerta_cmd(&m)
        .check_in(&todo(), EMPRESA, producto, "TAL-0001")
        .await
        .unwrap();
    let c = consultas(&m);
    let buscar = |t: &'static str| {
        let c = &c;
        async move { c.puerta(&todo(), EMPRESA, producto, t, limite()).await.unwrap() }
    };
    let por_codigo = buscar("tal 2").await;
    assert_eq!(por_codigo.inscritos.len(), 1);
    assert_eq!(
        por_codigo.inscritos[0].contacto.as_ref().unwrap().nombre,
        "Luis Rojas"
    );
    assert_eq!(
        (por_codigo.llegaron, por_codigo.esperados),
        (2, 4),
        "Ana y su acompañante llegaron de 4 esperados"
    );
    assert_eq!(buscar("carmen").await.inscritos[0].codigo, "TAL-0003");
    assert_eq!(
        buscar("5821").await.inscritos.len(),
        0,
        "ese DNI no es de nadie del evento"
    );
    assert_eq!(buscar("2338871").await.inscritos[0].codigo, "TAL-0001", "por DNI");
    assert_eq!(
        buscar("947").await.inscritos[0].codigo,
        "TAL-0002",
        "por los últimos dígitos del teléfono"
    );
    assert!(buscar("zzz").await.inscritos.is_empty());
    assert_eq!(buscar("").await.inscritos.len(), 3, "sin texto, todos");
}

#[tokio::test]
async fn el_embudo_y_el_resumen_cuentan_a_los_asistentes_que_compraron_despues() {
    // «Compraron» sale de ventas en un solo viaje para todos los asistentes; sin asistentes no se le pregunta.
    let (m, producto, _) = taller().await;
    let c = consultas(&m);
    let antes = c.evento(&todo(), EMPRESA, producto).await.unwrap();
    assert_eq!((antes.embudo.asistieron, antes.embudo.compraron), (0, 0));
    puerta_cmd(&m)
        .check_in(&todo(), EMPRESA, producto, "TAL-0001")
        .await
        .unwrap();
    puerta_cmd(&m)
        .check_in(&todo(), EMPRESA, producto, "TAL-0002")
        .await
        .unwrap();
    m.estado().compras_posteriores.insert((producto, contacto(1)));
    m.estado().compras_posteriores.insert((producto, contacto(3))); // no asistió: no cuenta
    let e = c.evento(&todo(), EMPRESA, producto).await.unwrap();
    assert_eq!(
        (e.embudo.registrados, e.embudo.asistieron, e.embudo.compraron),
        (3, 2, 1)
    );
    let lista = c
        .eventos(&todo(), EMPRESA, Periodo::Proximos, limite())
        .await
        .unwrap();
    assert_eq!(lista[0].embudo.compraron, 1);
    assert_eq!(c.resumen(&todo(), EMPRESA).await.unwrap().compraron_despues, 1);
}
