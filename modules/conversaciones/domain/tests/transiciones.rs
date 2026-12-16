//! Las reglas del ciclo de un chat (spec 017): quién puede tomar, responder, pasar, devolver y resolver, y la ventana de
//! 24 h. Cada regla tiene también su camino que falla.

#![allow(clippy::unwrap_used)]

use conversaciones_domain::{
    Accion, Conversacion, DatosConversacion, DestinoPase, ErrorChat, EstadoConversacion, MotivoCierre,
    MotivoDePase, NotaDePase, Plantilla, ResumenDePase, Saliente, Tema, TextoMensaje, VENTANA,
    ventana_abierta,
};
use kernel::{CanalId, ContactoId, ConversacionId, PlantillaId, UsuarioId, Version};
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

const ANA: UsuarioId = UsuarioId::desde(Uuid::from_u128(1));
const LUIS: UsuarioId = UsuarioId::desde(Uuid::from_u128(2));
const CANAL: CanalId = CanalId::desde(Uuid::from_u128(10));

fn ahora() -> OffsetDateTime {
    OffsetDateTime::from_unix_timestamp(1_765_000_000).unwrap()
}

fn chat(
    estado: EstadoConversacion,
    asesor: Option<UsuarioId>,
    ultimo: Option<OffsetDateTime>,
) -> Conversacion {
    let motivo = (estado == EstadoConversacion::Cerrada).then_some(MotivoCierre::Inscrito);
    Conversacion::reconstruir(DatosConversacion {
        id: ConversacionId::desde(Uuid::from_u128(100)),
        contacto: ContactoId::desde(Uuid::from_u128(200)),
        canal: CANAL,
        tema: Tema::Cliente,
        estado,
        asesor,
        motivo_cierre: motivo,
        ultimo_mensaje_contacto_en: ultimo,
        version: Version(1),
    })
    .unwrap()
}

fn de_ana() -> Conversacion {
    chat(
        EstadoConversacion::Equipo,
        Some(ANA),
        Some(ahora() - Duration::hours(1)),
    )
}

fn texto(t: &str) -> Saliente {
    Saliente::Texto(TextoMensaje::nuevo(t).unwrap())
}

fn plantilla(canal: CanalId, aprobada: bool) -> Saliente {
    Saliente::Plantilla(Plantilla {
        id: PlantillaId::desde(Uuid::from_u128(5)),
        canal,
        cuerpo: "Hola, ¿sigues interesada?".into(),
        aprobada,
    })
}

#[test]
fn tomar_un_chat_libre_lo_deja_con_el_equipo_y_a_nombre_de_quien_lo_toma() {
    for libre in [EstadoConversacion::Esperando, EstadoConversacion::Bot] {
        let mut c = chat(libre, None, None);
        let cambio = c.tomar(ANA, None).unwrap();
        assert_eq!(cambio.accion, Accion::Tomar);
        assert_eq!(
            (c.estado(), c.asesor()),
            (EstadoConversacion::Equipo, Some(ANA)),
            "{libre:?}"
        );
    }
}

#[test]
fn un_numero_con_responsable_solo_lo_toma_su_responsable() {
    let mut c = chat(EstadoConversacion::Esperando, None, None);
    assert_eq!(c.tomar(LUIS, Some(ANA)), Err(ErrorChat::NoEsElResponsable));
    assert_eq!(
        (c.estado(), c.asesor()),
        (EstadoConversacion::Esperando, None),
        "no cambia nada"
    );
    assert!(c.tomar(ANA, Some(ANA)).is_ok());
}

#[test]
fn no_se_toma_un_chat_resuelto_ni_uno_que_ya_tiene_alguien() {
    let mut cerrado = chat(EstadoConversacion::Cerrada, Some(ANA), None);
    assert_eq!(cerrado.tomar(LUIS, None), Err(ErrorChat::Cerrada));
    let mut ocupado = de_ana();
    assert_eq!(ocupado.tomar(LUIS, None), Err(ErrorChat::YaTomado));
    assert_eq!(
        ocupado.tomar(ANA, None),
        Err(ErrorChat::YaTomado),
        "ni siquiera quien ya lo tiene"
    );
    assert_eq!(ocupado.asesor(), Some(ANA));
}

#[test]
fn responder_solo_lo_hace_quien_tiene_el_chat() {
    let c = de_ana();
    let m = c.responder(ANA, texto("Hola"), ahora()).unwrap();
    assert_eq!((m.autor, m.contenido.as_str(), m.plantilla), (ANA, "Hola", None));
    assert_eq!(
        c.responder(LUIS, texto("Hola"), ahora()),
        Err(ErrorChat::NoEsSuyo)
    );
    let libre = chat(EstadoConversacion::Esperando, None, Some(ahora()));
    assert_eq!(
        libre.responder(ANA, texto("Hola"), ahora()),
        Err(ErrorChat::NoEsSuyo)
    );
}

#[test]
fn la_ventana_de_24_horas_se_cierra_justo_despues_de_las_24_horas() {
    let ultimo = ahora();
    assert!(ventana_abierta(Some(ultimo), ultimo + VENTANA));
    assert!(!ventana_abierta(
        Some(ultimo),
        ultimo + VENTANA + Duration::seconds(1)
    ));
    assert!(
        !ventana_abierta(None, ultimo),
        "si el contacto nunca escribió, está cerrada"
    );
    assert!(
        ventana_abierta(Some(ultimo), ultimo - Duration::seconds(5)),
        "un reloj atrasado no la cierra"
    );
}

#[test]
fn con_la_ventana_cerrada_solo_se_manda_una_plantilla() {
    let viejo = chat(
        EstadoConversacion::Equipo,
        Some(ANA),
        Some(ahora() - Duration::hours(25)),
    );
    assert_eq!(
        viejo.responder(ANA, texto("Hola"), ahora()),
        Err(ErrorChat::VentanaCerrada)
    );
    let nunca = chat(EstadoConversacion::Equipo, Some(ANA), None);
    assert_eq!(
        nunca.responder(ANA, texto("Hola"), ahora()),
        Err(ErrorChat::VentanaCerrada)
    );
    let m = viejo.responder(ANA, plantilla(CANAL, true), ahora()).unwrap();
    assert_eq!(m.plantilla, Some(PlantillaId::desde(Uuid::from_u128(5))));
    assert_eq!(m.contenido, "Hola, ¿sigues interesada?");
}

#[test]
fn una_plantilla_sin_aprobar_o_de_otro_numero_no_se_manda() {
    let c = de_ana();
    assert_eq!(
        c.responder(ANA, plantilla(CANAL, false), ahora()),
        Err(ErrorChat::PlantillaNoDisponible)
    );
    let otro = CanalId::desde(Uuid::from_u128(11));
    assert_eq!(
        c.responder(ANA, plantilla(otro, true), ahora()),
        Err(ErrorChat::PlantillaNoDisponible)
    );
}

#[test]
fn pasar_el_chat_cambia_de_asesor_y_deja_la_nota_en_el_pase() {
    let mut c = de_ana();
    let cambio = c
        .pasar(ANA, LUIS, NotaDePase::nuevo("Pregunta por grupos").unwrap())
        .unwrap();
    assert_eq!((c.estado(), c.asesor()), (EstadoConversacion::Equipo, Some(LUIS)));
    let pase = cambio.pase.unwrap();
    assert_eq!(
        (pase.de, pase.a, pase.destino),
        (Some(ANA), Some(LUIS), DestinoPase::Persona)
    );
    assert_eq!(pase.motivo, "Pregunta por grupos");
}

#[test]
fn pasar_lo_que_no_es_tuyo_o_a_ti_mismo_no_se_puede() {
    let mut c = de_ana();
    let nota = || NotaDePase::nuevo("x").unwrap();
    assert_eq!(c.pasar(LUIS, ANA, nota()), Err(ErrorChat::NoEsSuyo));
    assert_eq!(c.pasar(ANA, ANA, nota()), Err(ErrorChat::ASiMismo));
    assert_eq!(c.asesor(), Some(ANA), "no cambió nada");
    let mut libre = chat(EstadoConversacion::Esperando, None, None);
    assert_eq!(libre.pasar(ANA, LUIS, nota()), Err(ErrorChat::NoEsSuyo));
}

#[test]
fn devolver_al_bot_lo_deja_libre_y_solo_lo_hace_quien_lo_tiene() {
    let mut c = de_ana();
    assert_eq!(c.devolver_al_bot(LUIS), Err(ErrorChat::NoEsSuyo));
    assert_eq!(c.estado(), EstadoConversacion::Equipo);
    let cambio = c.devolver_al_bot(ANA).unwrap();
    assert_eq!((c.estado(), c.asesor()), (EstadoConversacion::Bot, None));
    assert_eq!(cambio.pase.unwrap().destino, DestinoPase::Bot);
}

#[test]
fn resolver_cierra_con_su_motivo_y_solo_lo_hace_quien_lo_tiene() {
    let mut c = de_ana();
    assert_eq!(c.resolver(LUIS, MotivoCierre::Inscrito), Err(ErrorChat::NoEsSuyo));
    assert_eq!(c.estado(), EstadoConversacion::Equipo);
    let cambio = c.resolver(ANA, MotivoCierre::NoInteresa).unwrap();
    assert_eq!(cambio.accion, Accion::Resolver);
    assert_eq!(
        (c.estado(), c.motivo_cierre(), c.asesor()),
        (
            EstadoConversacion::Cerrada,
            Some(MotivoCierre::NoInteresa),
            Some(ANA)
        )
    );
    // Ya cerrado, nadie lo resuelve ni lo responde otra vez.
    assert_eq!(c.resolver(ANA, MotivoCierre::Inscrito), Err(ErrorChat::NoEsSuyo));
    assert_eq!(c.responder(ANA, texto("hola"), ahora()), Err(ErrorChat::NoEsSuyo));
}

#[test]
fn el_bot_pide_el_pase_solo_desde_bot() {
    let motivo = || MotivoDePase::nuevo("Quiere pagar en cuotas").unwrap();
    let mut c = chat(EstadoConversacion::Bot, None, None);
    let cambio = c
        .pedir_pase(motivo(), Some(ResumenDePase::nuevo("Pidió cuotas").unwrap()))
        .unwrap();
    assert_eq!((c.estado(), c.asesor()), (EstadoConversacion::Esperando, None));
    let pase = cambio.pase.unwrap();
    assert_eq!(
        (pase.destino, pase.de, pase.resumen.as_deref()),
        (DestinoPase::Cola, None, Some("Pidió cuotas"))
    );
    for otro in [
        EstadoConversacion::Esperando,
        EstadoConversacion::Equipo,
        EstadoConversacion::Cerrada,
    ] {
        let asesor = (otro == EstadoConversacion::Equipo).then_some(ANA);
        let mut c = chat(otro, asesor, None);
        assert_eq!(
            c.pedir_pase(motivo(), None),
            Err(ErrorChat::EstadoInvalido),
            "{otro:?}"
        );
    }
}

#[test]
fn un_chat_guardado_incoherente_no_se_reconstruye() {
    let datos = |estado, asesor, motivo| DatosConversacion {
        id: ConversacionId::desde(Uuid::from_u128(1)),
        contacto: ContactoId::desde(Uuid::from_u128(2)),
        canal: CANAL,
        tema: Tema::Cliente,
        estado,
        asesor,
        motivo_cierre: motivo,
        ultimo_mensaje_contacto_en: None,
        version: Version(1),
    };
    assert!(Conversacion::reconstruir(datos(EstadoConversacion::Equipo, None, None)).is_err());
    assert!(Conversacion::reconstruir(datos(EstadoConversacion::Bot, Some(ANA), None)).is_err());
    assert!(Conversacion::reconstruir(datos(EstadoConversacion::Cerrada, None, None)).is_err());
    assert!(
        Conversacion::reconstruir(datos(EstadoConversacion::Bot, None, Some(MotivoCierre::Bot))).is_err()
    );
    assert!(
        Conversacion::reconstruir(datos(EstadoConversacion::Cerrada, None, Some(MotivoCierre::Bot))).is_ok()
    );
}

#[test]
fn reenviar_solo_un_mensaje_fallido_de_un_chat_propio_y_con_la_ventana_para_el_texto() {
    // Aceptación: 017-A41
    use conversaciones_domain::{EstadoEntrega, TipoMensaje};
    let fallido = Some(EstadoEntrega::Fallido);
    let c = de_ana();
    assert_eq!(
        c.reenviar(ANA, TipoMensaje::Texto, fallido, None, ahora()),
        Ok(())
    );
    assert_eq!(
        c.reenviar(LUIS, TipoMensaje::Texto, fallido, None, ahora()),
        Err(ErrorChat::NoEsSuyo)
    );
    for otro in [
        None,
        Some(EstadoEntrega::Enviado),
        Some(EstadoEntrega::Entregado),
        Some(EstadoEntrega::Leido),
    ] {
        assert_eq!(
            c.reenviar(ANA, TipoMensaje::Texto, otro, None, ahora()),
            Err(ErrorChat::NoEstaFallido),
            "{otro:?}"
        );
    }
    // Con la ventana cerrada el texto no se reenvía, pero una plantilla sí.
    let viejo = chat(
        EstadoConversacion::Equipo,
        Some(ANA),
        Some(ahora() - Duration::hours(30)),
    );
    assert_eq!(
        viejo.reenviar(ANA, TipoMensaje::Texto, fallido, None, ahora()),
        Err(ErrorChat::VentanaCerrada)
    );
    // Una plantilla se reenvía solo si sigue aprobada y es del número del chat; una editada (pendiente), de otro número o que ya no
    // existe, no.
    let buena = Plantilla {
        id: PlantillaId::desde(Uuid::from_u128(9)),
        canal: viejo.canal(),
        cuerpo: "Hola".into(),
        aprobada: true,
    };
    let otro_numero = Plantilla {
        canal: CanalId::desde(Uuid::from_u128(0x99)),
        ..buena.clone()
    };
    let pendiente = Plantilla {
        aprobada: false,
        ..buena.clone()
    };
    assert_eq!(
        viejo.reenviar(ANA, TipoMensaje::Plantilla, fallido, Some(&buena), ahora()),
        Ok(())
    );
    for (que, p) in [
        ("editada", Some(&pendiente)),
        ("de otro número", Some(&otro_numero)),
        ("borrada", None),
    ] {
        assert_eq!(
            viejo.reenviar(ANA, TipoMensaje::Plantilla, fallido, p, ahora()),
            Err(ErrorChat::PlantillaNoDisponible),
            "{que}"
        );
    }
}
