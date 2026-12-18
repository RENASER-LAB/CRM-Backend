//! Comandos de la inscripción: inscribir (gratis o de pago, con cupo, código y duplicado), confirmar, cancelar y grupo.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod comun;

use comun::*;
use eventos_application::{DatosDeInscripcion, ErrorDeEventos};
use eventos_domain::{ErrorEventos, EstadoInscripcion};
use kernel::{ContactoId, EmpresaId, MarcaId, MarcasVisibles, Permiso, UsuarioId};

const EMPRESA: EmpresaId = EmpresaId::desde(uuid::Uuid::from_u128(1));
const MARCA: MarcaId = MarcaId::desde(uuid::Uuid::from_u128(10));

fn atencion() -> kernel::Actor {
    actor(EMPRESA, 7, &[Permiso::InscripcionesManejar, Permiso::EventosVer])
}

fn base() -> Memoria {
    Memoria::nueva(EMPRESA, lima(2026, 12, 1, 9, 0))
}

fn pide(fecha: eventos_api::FechaEventoId, contacto: u128, acompanantes: i16) -> DatosDeInscripcion {
    DatosDeInscripcion {
        fecha,
        contacto: ContactoId::desde(uuid(contacto)),
        lead: None,
        acompanantes,
        limite_pago: Some(lima(2026, 12, 12, 23, 59)),
    }
}

#[tokio::test]
async fn la_inscripcion_de_pago_nace_registrada_con_su_pedido_y_el_codigo_del_nombre() {
    let m = base();
    let (_, fecha) = m.evento(MARCA, "Taller de liderazgo", 28_000, Some(30));
    let h = inscripciones_cmd(&m)
        .inscribir(&atencion(), EMPRESA, pide(fecha, 100, 1))
        .await
        .unwrap();
    assert_eq!(h.inscripcion.estado(), EstadoInscripcion::Registrada);
    assert_eq!(h.inscripcion.codigo().to_string(), "TAL-0001");
    assert!(h.pedido_item.is_some(), "si no es gratis hay pedido");
    assert_eq!(m.estado().auditoria, vec!["inscripcion.crear"]);
}

#[tokio::test]
async fn la_inscripcion_gratuita_nace_confirmada_y_sin_pedido() {
    let m = base();
    let (_, fecha) = m.evento(MARCA, "Webinar de finanzas", 0, None);
    let h = inscripciones_cmd(&m)
        .inscribir(&atencion(), EMPRESA, pide(fecha, 100, 0))
        .await
        .unwrap();
    assert_eq!(h.inscripcion.estado(), EstadoInscripcion::Confirmada);
    assert_eq!(h.inscripcion.codigo().to_string(), "WEB-0001");
    assert_eq!(h.pedido_item, None);
}

#[tokio::test]
async fn los_codigos_siguen_la_numeracion_aunque_dos_eventos_tengan_las_mismas_letras() {
    let m = base();
    let (_, f1) = m.evento(MARCA, "Taller de ventas", 100, None);
    let (_, f2) = m.evento(MARCA, "Taller de oratoria", 100, None);
    let c = inscripciones_cmd(&m);
    let codigos = [(f1, 100), (f2, 101), (f1, 102)];
    let mut vistos = Vec::new();
    for (f, n) in codigos {
        vistos.push(
            c.inscribir(&atencion(), EMPRESA, pide(f, n, 0))
                .await
                .unwrap()
                .inscripcion
                .codigo()
                .to_string(),
        );
    }
    assert_eq!(vistos, ["TAL-0001", "TAL-0002", "TAL-0003"]);
}

#[tokio::test]
async fn sin_cupo_no_se_inscribe_y_no_se_guarda_nada() {
    let m = base();
    let (_, fecha) = m.evento(MARCA, "Retiro", 100, Some(3));
    let c = inscripciones_cmd(&m);
    c.inscribir(&atencion(), EMPRESA, pide(fecha, 100, 1))
        .await
        .unwrap();
    let r = c.inscribir(&atencion(), EMPRESA, pide(fecha, 101, 1)).await;
    assert_eq!(
        r.unwrap_err(),
        ErrorDeEventos::SinCupo,
        "2 + 2 personas no caben en 3"
    );
    assert_eq!(m.estado().inscripciones.len(), 1);
    c.inscribir(&atencion(), EMPRESA, pide(fecha, 102, 0))
        .await
        .unwrap();
    assert_eq!(
        c.inscribir(&atencion(), EMPRESA, pide(fecha, 103, 0))
            .await
            .unwrap_err(),
        ErrorDeEventos::SinCupo
    );
}

#[tokio::test]
async fn el_mismo_contacto_no_se_inscribe_dos_veces_y_los_acompanantes_no_son_negativos() {
    let m = base();
    let (_, fecha) = m.evento(MARCA, "Retiro", 100, None);
    let c = inscripciones_cmd(&m);
    c.inscribir(&atencion(), EMPRESA, pide(fecha, 100, 0))
        .await
        .unwrap();
    assert_eq!(
        c.inscribir(&atencion(), EMPRESA, pide(fecha, 100, 0))
            .await
            .unwrap_err(),
        ErrorDeEventos::YaInscrito
    );
    let e = c
        .inscribir(&atencion(), EMPRESA, pide(fecha, 101, -1))
        .await
        .unwrap_err();
    assert!(matches!(
        e,
        ErrorDeEventos::Regla(ErrorEventos::Dato {
            campo: "acompanantes",
            ..
        })
    ));
    assert_eq!(m.estado().inscripciones.len(), 1);
}

#[tokio::test]
async fn cancelar_libera_el_cupo_y_no_se_repite() {
    let m = base();
    let (_, fecha) = m.evento(MARCA, "Retiro", 100, Some(1));
    let c = inscripciones_cmd(&m);
    let primera = c
        .inscribir(&atencion(), EMPRESA, pide(fecha, 100, 0))
        .await
        .unwrap()
        .id;
    assert_eq!(
        c.inscribir(&atencion(), EMPRESA, pide(fecha, 101, 0))
            .await
            .unwrap_err(),
        ErrorDeEventos::SinCupo
    );
    c.cancelar(&atencion(), EMPRESA, primera).await.unwrap();
    assert!(
        c.inscribir(&atencion(), EMPRESA, pide(fecha, 101, 0))
            .await
            .is_ok(),
        "el cupo se liberó"
    );
    assert!(matches!(
        c.cancelar(&atencion(), EMPRESA, primera).await,
        Err(ErrorDeEventos::Regla(ErrorEventos::Transicion { .. }))
    ));
}

#[tokio::test]
async fn una_registrada_tambien_se_cancela() {
    let m = base();
    let (_, fecha) = m.evento(MARCA, "Retiro", 100, None);
    let c = inscripciones_cmd(&m);
    let id = c
        .inscribir(&atencion(), EMPRESA, pide(fecha, 100, 0))
        .await
        .unwrap()
        .id;
    c.cancelar(&atencion(), EMPRESA, id).await.unwrap();
    assert_eq!(
        m.estado().inscripciones[0].inscripcion.estado(),
        EstadoInscripcion::Cancelada
    );
}

#[tokio::test]
async fn un_cambio_que_llega_tarde_es_conflicto_y_no_pisa_al_otro() {
    let m = base();
    let (_, fecha) = m.evento(MARCA, "Retiro", 100, None);
    let c = inscripciones_cmd(&m);
    let id = c
        .inscribir(&atencion(), EMPRESA, pide(fecha, 100, 0))
        .await
        .unwrap()
        .id;
    // Otro cambio gana la carrera entre que se lee la inscripción y se guarda: la inscripción ya está cancelada en la base.
    let mut otra = m.estado().inscripciones[0].inscripcion.clone();
    otra.cancelar().unwrap();
    let antes = m.estado().inscripciones[0].inscripcion.clone();
    m.estado().inscripciones[0].inscripcion = otra;
    use eventos_application::GuardarInscripcion;
    let mut despues = antes.clone();
    despues.confirmar().unwrap();
    let r = m
        .guardar_cambio(EMPRESA, &kernel::Autor::equipo(&atencion()), id, &antes, &despues)
        .await;
    assert_eq!(r, Err(eventos_application::ErrorGuardar::Conflicto));
    assert_eq!(
        m.estado().inscripciones[0].inscripcion.estado(),
        EstadoInscripcion::Cancelada
    );
}

#[tokio::test]
async fn al_grupo_solo_entra_quien_pago_todo() {
    let m = base();
    let (_, fecha) = m.evento(MARCA, "Retiro", 28_000, None);
    let c = inscripciones_cmd(&m);
    let h = c
        .inscribir(&atencion(), EMPRESA, pide(fecha, 100, 0))
        .await
        .unwrap();
    let item = h.pedido_item.unwrap();
    m.cobro(item, 28_000, 14_000);
    assert_eq!(
        c.marcar_en_grupo(&atencion(), EMPRESA, h.id).await,
        Err(ErrorDeEventos::Regla(ErrorEventos::ConDeuda))
    );
    m.cobro(item, 28_000, 28_000);
    c.marcar_en_grupo(&atencion(), EMPRESA, h.id).await.unwrap();
    let hora = m.estado().inscripciones[0].inscripcion.en_grupo_en();
    assert_eq!(hora, Some(lima(2026, 12, 1, 9, 0)));
    m.poner_hora(lima(2026, 12, 2, 9, 0));
    c.marcar_en_grupo(&atencion(), EMPRESA, h.id).await.unwrap();
    assert_eq!(
        m.estado().inscripciones[0].inscripcion.en_grupo_en(),
        hora,
        "repetirlo conserva la primera hora"
    );
    assert_eq!(
        m.auditoria_con("inscripcion.cambiar"),
        1,
        "lo repetido no deja otra fila"
    );
}

#[tokio::test]
async fn sin_permiso_o_en_otra_empresa_o_de_otra_marca_no_se_inscribe() {
    // Seguridad: inscribir exige inscripciones:manejar, la empresa propia y una marca que se ve
    let m = base();
    let (_, fecha) = m.evento(MARCA, "Retiro", 100, None);
    let c = inscripciones_cmd(&m);
    let solo_ver = actor(EMPRESA, 8, &[Permiso::EventosVer]);
    assert_eq!(
        c.inscribir(&solo_ver, EMPRESA, pide(fecha, 100, 0))
            .await
            .unwrap_err(),
        ErrorDeEventos::SinPermiso
    );
    let otra = EmpresaId::desde(uuid(2));
    m.estado().empresas.insert(otra);
    assert_eq!(
        c.inscribir(&atencion(), otra, pide(fecha, 100, 0))
            .await
            .unwrap_err(),
        ErrorDeEventos::EmpresaNoExiste
    );
    m.estado().marcas.insert(
        UsuarioId::desde(uuid(7)),
        MarcasVisibles::Solo(vec![MarcaId::desde(uuid(99))]),
    );
    assert_eq!(
        c.inscribir(&atencion(), EMPRESA, pide(fecha, 100, 0))
            .await
            .unwrap_err(),
        ErrorDeEventos::NoExiste
    );
    assert!(m.estado().inscripciones.is_empty());
}

#[tokio::test]
async fn un_evento_en_borrador_o_cerrado_no_admite_inscripciones() {
    // Aclarado 19 del dueño: solo el producto a la venta admite inscripciones.
    let m = base();
    let (producto, fecha) = m.evento(MARCA, "Retiro", 100, None);
    let c = inscripciones_cmd(&m);
    for estado in ["borrador", "cerrado"] {
        m.estado()
            .productos
            .iter_mut()
            .find(|p| p.id == producto)
            .unwrap()
            .estado = estado.into();
        let r = c.inscribir(&atencion(), EMPRESA, pide(fecha, 100, 0)).await;
        assert_eq!(r.unwrap_err(), ErrorDeEventos::NoALaVenta, "{estado}");
    }
    assert!(m.estado().inscripciones.is_empty());
    m.estado()
        .productos
        .iter_mut()
        .find(|p| p.id == producto)
        .unwrap()
        .estado = "a_la_venta".into();
    assert!(
        c.inscribir(&atencion(), EMPRESA, pide(fecha, 100, 0))
            .await
            .is_ok()
    );
}

/// Seguridad: la fecha, producto, marca y empresa deben coincidir antes de reservar en nombre del sistema.
#[tokio::test]
async fn la_landing_solo_inscribe_en_la_fecha_de_su_producto_y_marca() {
    use eventos_api::{InscribirDesdeLanding, LeadId, RegistroDeEvento, ResultadoDeInscripcion};
    let m = base();
    let (producto, fecha) = m.evento(MARCA, "Taller", 0, Some(1));
    let (otro, _) = m.evento(MARCA, "Otro", 0, Some(1));
    let r = RegistroDeEvento {
        empresa: EMPRESA,
        marca: MARCA,
        producto,
        fecha,
        contacto: ContactoId::desde(uuid(200)),
        lead: LeadId::desde(uuid(201)),
    };
    let servicio = inscripciones_cmd(&m);
    for ajena in [
        RegistroDeEvento { producto: otro, ..r },
        RegistroDeEvento {
            marca: MarcaId::desde(uuid(300)),
            ..r
        },
        RegistroDeEvento {
            empresa: EmpresaId::desde(uuid(301)),
            ..r
        },
    ] {
        assert_eq!(
            servicio.inscribir_desde_landing(ajena).await.unwrap(),
            ResultadoDeInscripcion::Cerrada
        );
    }
    m.estado().suspendidas.insert(EMPRESA);
    assert_eq!(
        servicio.inscribir_desde_landing(r).await.unwrap(),
        ResultadoDeInscripcion::Cerrada
    );
    m.estado().suspendidas.remove(&EMPRESA);
    assert!(m.estado().inscripciones.is_empty());
    let hecha = servicio.inscribir_desde_landing(r).await.unwrap();
    assert!(
        matches!(hecha, ResultadoDeInscripcion::Inscrita { evento, sede, .. } if evento == "Taller" && sede == "Auditorio")
    );
    assert_eq!(m.estado().auditoria, vec!["inscripcion.crear"]);
    let otra = RegistroDeEvento {
        contacto: ContactoId::desde(uuid(202)),
        lead: LeadId::desde(uuid(203)),
        ..r
    };
    assert_eq!(
        servicio.inscribir_desde_landing(otra).await.unwrap(),
        ResultadoDeInscripcion::SinCupo
    );
    assert_eq!(m.estado().inscripciones.len(), 1);
}
