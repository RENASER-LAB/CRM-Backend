//! Los casos de uso de chats con dobles en memoria (spec 017): el permiso, la empresa, las transiciones del chat, la ventana de
//! 24 h, la cola de salida y la recepción de mensajes. Cada regla tiene también su camino que falla. Las pruebas de PostgreSQL y de HTTP están
//! en `apps/api/tests`.
#![allow(clippy::unwrap_used)]

mod comun;

use comun::{
    ANA, EMPRESA, LINEA, LINEA_B, LUIS, MARCA_A, MARCA_B, Mundo, OTRA_EMPRESA, actor, ahora, atiende, solo_ve,
};
use conversaciones_api::{ConfirmacionDeEntrega, Entrega, ErrorSalida, SalidaDeMensajes};
use conversaciones_application::ports::outbound::EstadoEmpresa;
use conversaciones_application::{
    Anotar, ComandosChats, ConsultasChats, EntranteDeContacto, ErrorChats, FiltroBandeja, PasarChat,
    RecibirMensajes, ResolverChat, ResponderChat, ServicioComandosChats, ServicioConsultasChats,
    ServicioMensajeria, VerChat,
};
use conversaciones_domain::{Busqueda, ErrorChat, EstadoConversacion, EstadoEntrega, MotivoCierre};
use kernel::{Actor, CanalId, ConversacionId, MarcasVisibles, Membresia, Permiso, PlantillaId};
use time::Duration;
use uuid::Uuid;

type Comandos = ServicioComandosChats<Mundo, Mundo, Mundo, Mundo, Mundo>;
type Mensajeria = ServicioMensajeria<Mundo, Mundo, Mundo, Mundo>;
type Consultas = ServicioConsultasChats<Mundo, Mundo, Mundo, Mundo>;

fn comandos(m: &Mundo) -> Comandos {
    ServicioComandosChats::nuevo(m.clone(), m.clone(), m.clone(), m.clone(), m.clone())
}

fn mensajeria(m: &Mundo) -> Mensajeria {
    ServicioMensajeria::nuevo(m.clone(), m.clone(), m.clone(), m.clone())
}

fn consultas(m: &Mundo) -> Consultas {
    ServicioConsultasChats::nuevo(m.clone(), m.clone(), m.clone(), m.clone())
}

const PLANTILLA: PlantillaId = PlantillaId::desde(Uuid::from_u128(0x50));

fn texto(t: &str) -> ResponderChat {
    ResponderChat {
        contenido: Some(t.into()),
        plantilla_id: None,
    }
}

fn entrante(id: &str, telefono: &str) -> EntranteDeContacto {
    EntranteDeContacto {
        telefono_contacto: telefono.into(),
        tema: None,
        tipo: "texto".into(),
        contenido: Some("Hola".into()),
        id_externo: id.into(),
        enviado_en: None,
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// Tomar

#[tokio::test]
async fn tomar_un_chat_libre_lo_deja_a_nombre_de_quien_lo_toma_y_anota_la_auditoria() {
    // Aceptación: 017-A2
    let m = Mundo::nuevo();
    let chat = m.chat(EstadoConversacion::Esperando, None, None);
    let v = comandos(&m).tomar(&atiende(ANA), EMPRESA, chat).await.unwrap();
    assert_eq!(
        (v.estado, v.asesor, v.version.0),
        (EstadoConversacion::Equipo, Some(ANA), 2)
    );
    assert_eq!(m.leer(chat).asesor(), Some(ANA));
    assert_eq!(m.auditoria(), vec![("equipo", "tomar")]);
}

#[tokio::test]
async fn un_numero_con_responsable_solo_lo_toma_su_responsable() {
    // Aceptación: 017-A1
    let m = Mundo::nuevo();
    m.con(|d| d.responsables.insert(LINEA, ANA));
    let chat = m.chat(EstadoConversacion::Esperando, None, None);
    let e = comandos(&m)
        .tomar(&atiende(LUIS), EMPRESA, chat)
        .await
        .unwrap_err();
    assert_eq!(e, ErrorChats::Chat(ErrorChat::NoEsElResponsable));
    assert_eq!(m.leer(chat).estado(), EstadoConversacion::Esperando);
    assert!(m.auditoria().is_empty(), "lo negado no deja fila");
    comandos(&m).tomar(&atiende(ANA), EMPRESA, chat).await.unwrap();
}

#[tokio::test]
async fn si_otra_persona_lo_tomo_entre_la_lectura_y_el_guardado_es_conflicto() {
    // Aceptación: 017-A2
    let m = Mundo::nuevo();
    let chat = m.chat(EstadoConversacion::Esperando, None, None);
    m.con(|d| d.otro_cambia_antes = true);
    let e = comandos(&m)
        .tomar(&atiende(ANA), EMPRESA, chat)
        .await
        .unwrap_err();
    assert_eq!(e, ErrorChats::ConflictoVersion);
    // Y ya tomado, el segundo recibe «ya lo tiene otra persona».
    let m = Mundo::nuevo();
    let chat = m.chat(EstadoConversacion::Equipo, Some(ANA), None);
    let e = comandos(&m)
        .tomar(&atiende(LUIS), EMPRESA, chat)
        .await
        .unwrap_err();
    assert_eq!(e, ErrorChats::Chat(ErrorChat::YaTomado));
}

#[tokio::test]
async fn quien_solo_ve_no_cambia_nada_y_lo_ajeno_no_existe() {
    // Aceptación: 017-A9, 017-A10
    let m = Mundo::nuevo();
    let chat = m.chat(EstadoConversacion::Equipo, Some(ANA), Some(ahora()));
    let c = comandos(&m);
    let gerencia = solo_ve(LUIS);
    assert_eq!(
        c.tomar(&gerencia, EMPRESA, chat).await.unwrap_err(),
        ErrorChats::SinPermiso
    );
    assert_eq!(
        c.responder(&gerencia, EMPRESA, chat, texto("hola"))
            .await
            .unwrap_err(),
        ErrorChats::SinPermiso
    );
    let pasar = PasarChat {
        a: LUIS,
        nota: "x".into(),
    };
    assert_eq!(
        c.pasar(&gerencia, EMPRESA, chat, pasar).await.unwrap_err(),
        ErrorChats::SinPermiso
    );
    let resolver = ResolverChat {
        motivo: "inscrito".into(),
    };
    assert_eq!(
        c.resolver(&gerencia, EMPRESA, chat, resolver).await.unwrap_err(),
        ErrorChats::SinPermiso
    );
    assert_eq!(
        c.anotar(&gerencia, EMPRESA, chat, Anotar { texto: "x".into() })
            .await
            .unwrap_err(),
        ErrorChats::SinPermiso
    );
    assert!(m.auditoria().is_empty());
    // Alguien de otra empresa ve la empresa como inexistente (404), no como prohibida.
    let ajena = Actor {
        usuario: Some(ANA),
        admin_plataforma: false,
        membresias: vec![Membresia {
            empresa: OTRA_EMPRESA,
            rol: "R".into(),
            permisos: Permiso::TODOS.to_vec(),
            marcas: None,
            activa: true,
        }],
    };
    assert_eq!(
        c.tomar(&ajena, EMPRESA, chat).await.unwrap_err(),
        ErrorChats::EmpresaNoExiste
    );
    // Una empresa que no existe.
    let sin_empresa = ConversacionId::desde(Uuid::from_u128(77));
    assert_eq!(
        c.tomar(
            &atiende(ANA),
            kernel::EmpresaId::desde(Uuid::from_u128(999)),
            sin_empresa
        )
        .await
        .unwrap_err(),
        ErrorChats::EmpresaNoExiste
    );
    // Un chat que no es de la empresa.
    assert_eq!(
        c.tomar(&atiende(ANA), EMPRESA, sin_empresa).await.unwrap_err(),
        ErrorChats::NoExiste
    );
}

#[tokio::test]
async fn una_empresa_suspendida_no_admite_cambios_y_un_admin_sin_membresia_no_puede_tomar() {
    // Aceptación: 017-A11
    let m = Mundo::nuevo();
    let chat = m.chat(EstadoConversacion::Esperando, None, None);
    m.con(|d| d.empresas.insert(EMPRESA, EstadoEmpresa::Suspendida));
    // Con la empresa suspendida, `Actor::puede` la oculta a los miembros: es 404.
    assert_eq!(
        comandos(&m)
            .tomar(&atiende(ANA), EMPRESA, chat)
            .await
            .unwrap_err(),
        ErrorChats::EmpresaNoExiste
    );
    let admin = Actor {
        usuario: None,
        admin_plataforma: true,
        membresias: vec![],
    };
    assert_eq!(
        comandos(&m).tomar(&admin, EMPRESA, chat).await.unwrap_err(),
        ErrorChats::EmpresaSuspendida
    );
    m.con(|d| d.empresas.insert(EMPRESA, EstadoEmpresa::Activa));
    // El admin-plataforma pasa el permiso pero no es una persona del equipo: no hay asesor al que apuntar.
    assert_eq!(
        comandos(&m).tomar(&admin, EMPRESA, chat).await.unwrap_err(),
        ErrorChats::SinPermiso
    );
    let con_usuario_sin_membresia = Actor {
        usuario: Some(ANA),
        admin_plataforma: true,
        membresias: vec![],
    };
    assert_eq!(
        comandos(&m)
            .tomar(&con_usuario_sin_membresia, EMPRESA, chat)
            .await
            .unwrap_err(),
        ErrorChats::SinPermiso
    );
    assert_eq!(m.leer(chat).estado(), EstadoConversacion::Esperando);
}

// ---------------------------------------------------------------------------------------------------------------------
// Responder

#[tokio::test]
async fn responder_guarda_el_mensaje_y_su_salida_pendiente() {
    // Aceptación: 017-A3
    let m = Mundo::nuevo();
    let chat = m.chat(
        EstadoConversacion::Equipo,
        Some(ANA),
        Some(ahora() - Duration::hours(2)),
    );
    let v = comandos(&m)
        .responder(&atiende(ANA), EMPRESA, chat, texto("  Hola, ¿en qué te ayudo?  "))
        .await
        .unwrap();
    assert_eq!(
        (v.contenido.as_deref(), v.desde.as_deref(), v.autor_id),
        (Some("Hola, ¿en qué te ayudo?"), Some("crm"), Some(ANA))
    );
    m.con(|d| {
        assert_eq!(d.mensajes.len(), 1);
        assert_eq!((d.salidas.len(), d.salidas[0].estado), (1, "pendiente"));
    });
    assert_eq!(m.auditoria(), vec![("equipo", "responder")]);
    // Otra persona no responde un chat ajeno.
    let e = comandos(&m)
        .responder(&atiende(LUIS), EMPRESA, chat, texto("hola"))
        .await
        .unwrap_err();
    assert_eq!(e, ErrorChats::Chat(ErrorChat::NoEsSuyo));
    m.con(|d| assert_eq!(d.mensajes.len(), 1, "no se guardó nada más"));
}

#[tokio::test]
async fn con_la_ventana_cerrada_el_texto_no_pasa_y_la_plantilla_si() {
    // Aceptación: 017-A4
    let m = Mundo::nuevo();
    let chat = m.chat(
        EstadoConversacion::Equipo,
        Some(ANA),
        Some(ahora() - Duration::hours(25)),
    );
    let c = comandos(&m);
    let e = c
        .responder(&atiende(ANA), EMPRESA, chat, texto("Hola"))
        .await
        .unwrap_err();
    assert_eq!(e, ErrorChats::Chat(ErrorChat::VentanaCerrada));
    m.con(|d| {
        assert!(
            d.mensajes.is_empty() && d.salidas.is_empty(),
            "no quedó mensaje ni salida"
        )
    });
    let plantilla = ResponderChat {
        contenido: None,
        plantilla_id: Some(PLANTILLA),
    };
    let v = c
        .responder(&atiende(ANA), EMPRESA, chat, plantilla)
        .await
        .unwrap();
    assert_eq!(
        (v.plantilla_id, v.contenido.as_deref()),
        (Some(PLANTILLA), Some("Hola, ¿sigues interesada?"))
    );
    // Pasan las 24 h con el chat abierto: el texto que valía deja de valer.
    let m = Mundo::nuevo();
    let chat = m.chat(
        EstadoConversacion::Equipo,
        Some(ANA),
        Some(ahora() - Duration::hours(23)),
    );
    comandos(&m)
        .responder(&atiende(ANA), EMPRESA, chat, texto("Aún sí"))
        .await
        .unwrap();
    m.mover_reloj(Duration::hours(2));
    let e = comandos(&m)
        .responder(&atiende(ANA), EMPRESA, chat, texto("Ya no"))
        .await
        .unwrap_err();
    assert_eq!(e, ErrorChats::Chat(ErrorChat::VentanaCerrada));
}

#[tokio::test]
async fn una_plantilla_sin_aprobar_inexistente_o_de_otro_numero_no_se_manda() {
    // Aceptación: 017-A5
    let m = Mundo::nuevo();
    let chat = m.chat(EstadoConversacion::Equipo, Some(ANA), Some(ahora()));
    let c = comandos(&m);
    let pedir = |id: u128| ResponderChat {
        contenido: None,
        plantilla_id: Some(PlantillaId::desde(Uuid::from_u128(id))),
    };
    // No existe.
    assert_eq!(
        c.responder(&atiende(ANA), EMPRESA, chat, pedir(0x99))
            .await
            .unwrap_err(),
        ErrorChats::Chat(ErrorChat::PlantillaNoDisponible)
    );
    // Sin aprobar y de otro número.
    m.con(|d| {
        d.plantillas.push((
            EMPRESA,
            conversaciones_domain::Plantilla {
                id: PlantillaId::desde(Uuid::from_u128(0x51)),
                canal: LINEA,
                cuerpo: "x".into(),
                aprobada: false,
            },
        ));
        d.plantillas.push((
            EMPRESA,
            conversaciones_domain::Plantilla {
                id: PlantillaId::desde(Uuid::from_u128(0x52)),
                canal: kernel::CanalId::desde(Uuid::from_u128(0x11)),
                cuerpo: "x".into(),
                aprobada: true,
            },
        ));
    });
    for id in [0x51, 0x52] {
        assert_eq!(
            c.responder(&atiende(ANA), EMPRESA, chat, pedir(id))
                .await
                .unwrap_err(),
            ErrorChats::Chat(ErrorChat::PlantillaNoDisponible),
            "{id:#x}"
        );
    }
    m.con(|d| assert!(d.mensajes.is_empty()));
}

#[tokio::test]
async fn responder_pide_contenido_o_plantilla_pero_no_ambos_ni_ninguno_ni_texto_roto() {
    // Aceptación: 017-A4
    let m = Mundo::nuevo();
    let chat = m.chat(EstadoConversacion::Equipo, Some(ANA), Some(ahora()));
    let c = comandos(&m);
    let ambos = ResponderChat {
        contenido: Some("hola".into()),
        plantilla_id: Some(PLANTILLA),
    };
    let ninguno = ResponderChat {
        contenido: None,
        plantilla_id: None,
    };
    for malo in [
        ambos,
        ninguno,
        texto(""),
        texto("   "),
        texto("con\0nulo"),
        texto(&"a".repeat(4097)),
    ] {
        let e = c.responder(&atiende(ANA), EMPRESA, chat, malo).await.unwrap_err();
        assert!(matches!(e, ErrorChats::DatoInvalido(_)), "{e:?}");
    }
    m.con(|d| assert!(d.mensajes.is_empty()));
}

// ---------------------------------------------------------------------------------------------------------------------
// Pasar, resolver, anotar

#[tokio::test]
async fn pasar_el_chat_deja_el_pase_con_su_nota() {
    // Aceptación: 017-A6
    let m = Mundo::nuevo();
    let chat = m.chat(EstadoConversacion::Equipo, Some(ANA), None);
    let v = comandos(&m)
        .pasar(
            &atiende(ANA),
            EMPRESA,
            chat,
            PasarChat {
                a: LUIS,
                nota: "Pregunta por grupos".into(),
            },
        )
        .await
        .unwrap();
    assert_eq!((v.estado, v.asesor), (EstadoConversacion::Equipo, Some(LUIS)));
    m.con(|d| assert_eq!(d.pases, vec![(chat, "persona")]));
    assert_eq!(m.auditoria(), vec![("equipo", "pasar")]);
}

#[tokio::test]
async fn pasar_sin_nota_a_si_mismo_a_quien_no_atiende_o_sin_tenerlo_no_se_puede() {
    // Aceptación: 017-A6
    let m = Mundo::nuevo();
    let chat = m.chat(EstadoConversacion::Equipo, Some(ANA), None);
    let c = comandos(&m);
    let pasar = |a, nota: &str| PasarChat { a, nota: nota.into() };
    let e = c
        .pasar(&atiende(ANA), EMPRESA, chat, pasar(LUIS, "  "))
        .await
        .unwrap_err();
    assert!(
        matches!(e, ErrorChats::DatoInvalido(ref d) if d.campo == "nota"),
        "{e:?}"
    );
    assert_eq!(
        c.pasar(&atiende(ANA), EMPRESA, chat, pasar(ANA, "x"))
            .await
            .unwrap_err(),
        ErrorChats::Chat(ErrorChat::ASiMismo)
    );
    let desconocido = kernel::UsuarioId::desde(Uuid::from_u128(77));
    let e = c
        .pasar(&atiende(ANA), EMPRESA, chat, pasar(desconocido, "x"))
        .await
        .unwrap_err();
    assert!(
        matches!(e, ErrorChats::DatoInvalido(ref d) if d.campo == "a"),
        "{e:?}"
    );
    assert_eq!(
        c.pasar(&atiende(LUIS), EMPRESA, chat, pasar(ANA, "x"))
            .await
            .unwrap_err(),
        ErrorChats::Chat(ErrorChat::NoEsSuyo)
    );
    assert_eq!(m.leer(chat).asesor(), Some(ANA));
    assert!(m.auditoria().is_empty());
}

#[tokio::test]
async fn resolver_solo_lo_hace_quien_tiene_el_chat_y_con_un_motivo_de_la_lista() {
    // Aceptación: 017-A8
    let m = Mundo::nuevo();
    let c = comandos(&m);
    let otro = m.chat(EstadoConversacion::Equipo, Some(ANA), None);
    let resolver = |motivo: &str| ResolverChat {
        motivo: motivo.into(),
    };
    let e = c
        .resolver(&atiende(ANA), EMPRESA, otro, resolver("aburrido"))
        .await
        .unwrap_err();
    assert!(
        matches!(e, ErrorChats::DatoInvalido(ref d) if d.campo == "motivo"),
        "{e:?}"
    );
    assert_eq!(
        c.resolver(&atiende(LUIS), EMPRESA, otro, resolver("inscrito"))
            .await
            .unwrap_err(),
        ErrorChats::Chat(ErrorChat::NoEsSuyo)
    );
    let v = c
        .resolver(&atiende(ANA), EMPRESA, otro, resolver("inscrito"))
        .await
        .unwrap();
    assert_eq!(
        (v.estado, v.motivo_cierre),
        (EstadoConversacion::Cerrada, Some(MotivoCierre::Inscrito))
    );
    assert_eq!(m.auditoria(), vec![("equipo", "resolver")]);
}

#[tokio::test]
async fn anotar_lo_puede_quien_atiende_tenga_o_no_el_chat_y_el_texto_se_valida() {
    // Aceptación: 017-A18
    let m = Mundo::nuevo();
    let chat = m.chat(EstadoConversacion::Equipo, Some(ANA), None);
    let c = comandos(&m);
    let n = c
        .anotar(
            &atiende(LUIS),
            EMPRESA,
            chat,
            Anotar {
                texto: "  Prefiere llamadas  ".into(),
            },
        )
        .await
        .unwrap();
    assert_eq!((n.texto.as_str(), n.autor), ("Prefiere llamadas", LUIS));
    for malo in ["", "  ", "a\0b", &"a".repeat(2001)] {
        let e = c
            .anotar(&atiende(LUIS), EMPRESA, chat, Anotar { texto: malo.into() })
            .await
            .unwrap_err();
        assert!(matches!(e, ErrorChats::DatoInvalido(_)), "{malo:?}");
    }
    m.con(|d| assert_eq!(d.notas.len(), 1));
    assert_eq!(m.auditoria(), vec![("equipo", "anotar")]);
}

// ---------------------------------------------------------------------------------------------------------------------
// Recepción de mensajes (sin ruta HTTP: la usará la conexión con WhatsApp)

#[tokio::test]
async fn un_mensaje_entrante_crea_el_contacto_el_chat_y_el_mensaje_una_sola_vez() {
    // Aceptación: 017-A19
    let m = Mundo::nuevo();
    let r = mensajeria(&m);
    let primero = r
        .recibir_mensaje(EMPRESA, LINEA, entrante("wamid.1", "+51987654321"))
        .await
        .unwrap();
    assert_eq!((primero.duplicado, primero.chat_nuevo), (false, true));
    m.con(|d| {
        assert_eq!(
            (d.chats.len(), d.mensajes.len(), d.llamadas_a_contactos),
            (1, 1, 1)
        );
        assert_eq!(
            d.chats[0].chat.estado(),
            EstadoConversacion::Esperando,
            "todo chat nuevo espera a una persona"
        );
    });
    // El mismo mensaje otra vez: lo mismo, sin tocar nada ni llamar a contactos.
    let otra = r
        .recibir_mensaje(EMPRESA, LINEA, entrante("wamid.1", "+51987654321"))
        .await
        .unwrap();
    assert_eq!(
        (otra.conversacion, otra.mensaje, otra.duplicado),
        (primero.conversacion, primero.mensaje, true)
    );
    m.con(|d| {
        assert_eq!(
            (d.chats.len(), d.mensajes.len(), d.llamadas_a_contactos),
            (1, 1, 1)
        )
    });
    // Otro mensaje de la misma persona va al mismo chat.
    let siguiente = r
        .recibir_mensaje(EMPRESA, LINEA, entrante("wamid.2", "+51987654321"))
        .await
        .unwrap();
    assert_eq!(
        (siguiente.conversacion, siguiente.chat_nuevo),
        (primero.conversacion, false)
    );
    assert_eq!(
        m.auditoria(),
        vec![("sistema", "recibir_mensaje"), ("sistema", "recibir_mensaje")]
    );
}

#[tokio::test]
async fn un_mensaje_a_un_chat_resuelto_abre_uno_nuevo_y_todo_chat_nuevo_espera() {
    // Aceptación: 017-A20
    let m = Mundo::nuevo();
    let r = mensajeria(&m);
    let primero = r
        .recibir_mensaje(EMPRESA, LINEA, entrante("a", "+51987654321"))
        .await
        .unwrap();
    m.con(|d| {
        let anterior = d.chats[0].chat.clone();
        d.chats[0].chat =
            conversaciones_domain::Conversacion::reconstruir(conversaciones_domain::DatosConversacion {
                id: anterior.id(),
                contacto: anterior.contacto(),
                canal: anterior.canal(),
                tema: anterior.tema(),
                estado: EstadoConversacion::Cerrada,
                asesor: None,
                motivo_cierre: Some(MotivoCierre::NoResponde),
                ultimo_mensaje_contacto_en: None,
                version: anterior.version(),
            })
            .unwrap();
    });
    let segundo = r
        .recibir_mensaje(EMPRESA, LINEA, entrante("b", "+51987654321"))
        .await
        .unwrap();
    assert_ne!(segundo.conversacion, primero.conversacion);
    assert!(segundo.chat_nuevo);
    assert_eq!(m.leer(primero.conversacion).estado(), EstadoConversacion::Cerrada);
    assert_eq!(
        m.leer(segundo.conversacion).estado(),
        EstadoConversacion::Esperando
    );

    let mut c = entrante("c", "+51911111111");
    c.tema = Some("contratacion".into());
    let contratacion = r.recibir_mensaje(EMPRESA, LINEA, c).await.unwrap();
    assert_eq!(
        m.leer(contratacion.conversacion).estado(),
        EstadoConversacion::Esperando
    );
}

#[tokio::test]
async fn un_entrante_roto_no_crea_nada_ni_siquiera_el_contacto() {
    // Aceptación: 017-A19
    let m = Mundo::nuevo();
    let r = mensajeria(&m);
    let malos: Vec<EntranteDeContacto> = vec![
        EntranteDeContacto {
            tipo: "plantilla".into(),
            ..entrante("b", "+51987654321")
        },
        EntranteDeContacto {
            contenido: None,
            ..entrante("c", "+51987654321")
        },
        EntranteDeContacto {
            id_externo: "con espacio".into(),
            ..entrante("d", "+51987654321")
        },
        EntranteDeContacto {
            tema: Some("otro".into()),
            ..entrante("f", "+51987654321")
        },
        EntranteDeContacto {
            enviado_en: Some(ahora() + Duration::hours(1)),
            ..entrante("g", "+51987654321")
        },
        entrante("h", "987654321"),
    ];
    for malo in malos {
        let e = r.recibir_mensaje(EMPRESA, LINEA, malo).await.unwrap_err();
        assert!(matches!(e, ErrorChats::DatoInvalido(_)), "{e:?}");
    }
    m.con(|d| assert_eq!((d.chats.len(), d.mensajes.len()), (0, 0)));
    m.con(|d| {
        assert_eq!(
            d.llamadas_a_contactos, 0,
            "el contacto solo se crea cuando todo lo demás sirve"
        )
    });
    // Un número que no es una línea de la empresa (de otro canal, o de otra empresa) no crea nada, ni el contacto.
    let otro_canal = CanalId::desde(Uuid::from_u128(0x99));
    for (empresa, linea) in [(EMPRESA, otro_canal), (OTRA_EMPRESA, LINEA)] {
        assert_eq!(
            r.recibir_mensaje(empresa, linea, entrante("k", "+51987654321"))
                .await
                .unwrap_err(),
            ErrorChats::LineaNoExiste
        );
    }
    m.con(|d| {
        assert_eq!(
            (d.chats.len(), d.mensajes.len(), d.llamadas_a_contactos),
            (0, 0, 0)
        )
    });
    // Empresa suspendida o inexistente.
    m.con(|d| d.empresas.insert(EMPRESA, EstadoEmpresa::Suspendida));
    assert_eq!(
        r.recibir_mensaje(EMPRESA, LINEA, entrante("i", "+51987654321"))
            .await
            .unwrap_err(),
        ErrorChats::EmpresaSuspendida
    );
    let sin = kernel::EmpresaId::desde(Uuid::from_u128(999));
    assert_eq!(
        r.recibir_mensaje(sin, LINEA, entrante("j", "+51987654321"))
            .await
            .unwrap_err(),
        ErrorChats::EmpresaNoExiste
    );
    m.con(|d| {
        assert_eq!(
            (d.chats.len(), d.mensajes.len(), d.llamadas_a_contactos),
            (0, 0, 0)
        )
    });
}

#[tokio::test]
async fn el_mismo_contacto_en_dos_numeros_son_dos_chats_y_el_id_externo_es_por_numero() {
    // Aceptación: 017-A37
    let m = Mundo::nuevo();
    let r = mensajeria(&m);
    let en_a = r
        .recibir_mensaje(EMPRESA, LINEA, entrante("wa", "+51987654321"))
        .await
        .unwrap();
    let en_b = r
        .recibir_mensaje(EMPRESA, LINEA_B, entrante("wb", "+51987654321"))
        .await
        .unwrap();
    assert_ne!(en_a.conversacion, en_b.conversacion);
    assert_eq!(m.leer(en_a.conversacion).canal(), LINEA);
    assert_eq!(m.leer(en_b.conversacion).canal(), LINEA_B);
    // El id externo es por número: el del B, en el A, es otro mensaje (no un duplicado); repetido en el mismo número, sí.
    let otro = r
        .recibir_mensaje(EMPRESA, LINEA, entrante("wb", "+51911111111"))
        .await
        .unwrap();
    assert_eq!((otro.duplicado, otro.chat_nuevo), (false, true));
    let repetido = r
        .recibir_mensaje(EMPRESA, LINEA, entrante("wb", "+51911111111"))
        .await
        .unwrap();
    assert_eq!((repetido.duplicado, repetido.mensaje), (true, otro.mensaje));
}

// ---------------------------------------------------------------------------------------------------------------------
// La cola de salida (sin ruta HTTP: la leerá quien envíe por WhatsApp)

#[tokio::test]
async fn la_cola_arrienda_con_tope_y_agota_los_arriendos() {
    // Aceptación: 017-A23
    let m = Mundo::nuevo();
    let chat = m.chat(EstadoConversacion::Equipo, Some(ANA), Some(ahora()));
    let c = comandos(&m);
    for t in ["uno", "dos"] {
        c.responder(&atiende(ANA), EMPRESA, chat, texto(t)).await.unwrap();
    }
    let s = mensajeria(&m);
    let primero = s.arrendar(EMPRESA, LINEA, 1).await.unwrap();
    assert_eq!(
        primero.iter().map(|x| x.contenido.as_str()).collect::<Vec<_>>(),
        ["uno"]
    );
    // Antes de que venza el arriendo, el siguiente es el otro.
    let segundo = s.arrendar(EMPRESA, LINEA, 5).await.unwrap();
    assert_eq!(
        segundo.iter().map(|x| x.contenido.as_str()).collect::<Vec<_>>(),
        ["dos"]
    );
    assert!(s.arrendar(EMPRESA, LINEA, 20).await.unwrap().is_empty());
    // Vencido el arriendo, vuelve a salir; tras 5 arriendos sin confirmar, queda fallido.
    for _ in 0..4 {
        m.vencer_arriendos();
        assert_eq!(s.arrendar(EMPRESA, LINEA, 10).await.unwrap().len(), 2);
    }
    m.vencer_arriendos();
    assert!(s.arrendar(EMPRESA, LINEA, 10).await.unwrap().is_empty());
    m.con(|d| {
        assert!(
            d.mensajes
                .iter()
                .all(|x| x.estado == Some(EstadoEntrega::Fallido))
        )
    });
}

#[tokio::test]
async fn el_tope_de_la_cola_se_acota_y_la_empresa_suspendida_no_entrega() {
    // Aceptación: 017-A23
    let m = Mundo::nuevo();
    let chat = m.chat(EstadoConversacion::Equipo, Some(ANA), Some(ahora()));
    for i in 0..60 {
        comandos(&m)
            .responder(&atiende(ANA), EMPRESA, chat, texto(&format!("m{i}")))
            .await
            .unwrap();
    }
    let s = mensajeria(&m);
    assert_eq!(
        s.arrendar(EMPRESA, LINEA, 500).await.unwrap().len(),
        50,
        "el lote máximo es 50"
    );
    assert_eq!(
        s.arrendar(EMPRESA, LINEA, 0).await.unwrap().len(),
        1,
        "cero se lleva a uno"
    );
    assert_eq!(s.arrendar(EMPRESA, LINEA, 20).await.unwrap().len(), 9, "el resto");
    m.con(|d| d.empresas.insert(EMPRESA, EstadoEmpresa::Suspendida));
    assert_eq!(
        s.arrendar(EMPRESA, LINEA, 20).await.unwrap_err(),
        ErrorSalida::EmpresaSuspendida
    );
}

#[tokio::test]
async fn confirmar_la_entrega_solo_avanza_y_lo_atrasado_no_retrocede() {
    // Aceptación: 017-A24
    let m = Mundo::nuevo();
    let chat = m.chat(EstadoConversacion::Equipo, Some(ANA), Some(ahora()));
    let enviado = comandos(&m)
        .responder(&atiende(ANA), EMPRESA, chat, texto("hola"))
        .await
        .unwrap()
        .id;
    let s = mensajeria(&m);
    let confirmar = |estado: Entrega, id: Option<&str>| ConfirmacionDeEntrega {
        estado,
        id_externo: id.map(str::to_owned),
    };
    assert_eq!(
        s.confirmar(
            EMPRESA,
            LINEA,
            enviado,
            confirmar(Entrega::Enviado, Some("wamid.out1"))
        )
        .await
        .unwrap(),
        Entrega::Enviado
    );
    assert_eq!(
        s.confirmar(EMPRESA, LINEA, enviado, confirmar(Entrega::Leido, None))
            .await
            .unwrap(),
        Entrega::Leido
    );
    // Una confirmación atrasada responde lo que ya había.
    assert_eq!(
        s.confirmar(EMPRESA, LINEA, enviado, confirmar(Entrega::Entregado, None))
            .await
            .unwrap(),
        Entrega::Leido
    );
    assert_eq!(
        s.confirmar(EMPRESA, LINEA, enviado, confirmar(Entrega::Fallido, None))
            .await
            .unwrap(),
        Entrega::Leido
    );
    m.con(|d| assert!(d.salidas.iter().all(|s| s.estado == "terminada")));
    // Un id externo roto, un mensaje que no existe y el de otro número.
    let e = s
        .confirmar(
            EMPRESA,
            LINEA,
            enviado,
            confirmar(Entrega::Enviado, Some("con espacio")),
        )
        .await
        .unwrap_err();
    assert!(
        matches!(
            e,
            ErrorSalida::DatoInvalido {
                campo: "id_externo",
                ..
            }
        ),
        "{e:?}"
    );
    let ajeno = kernel::MensajeId::desde(Uuid::from_u128(12345));
    assert_eq!(
        s.confirmar(EMPRESA, LINEA, ajeno, confirmar(Entrega::Enviado, None))
            .await
            .unwrap_err(),
        ErrorSalida::MensajeNoExiste
    );
    assert_eq!(
        s.confirmar(EMPRESA, LINEA_B, enviado, confirmar(Entrega::Enviado, None))
            .await
            .unwrap_err(),
        ErrorSalida::MensajeNoExiste,
        "el número B no confirma lo del A"
    );
}

#[tokio::test]
async fn cada_numero_lee_solo_su_cola_y_la_empresa_inexistente_no_entrega() {
    // Aceptación: 017-A23
    let m = Mundo::nuevo();
    let c = comandos(&m);
    let chat_a = m.chat_en(LINEA, EstadoConversacion::Equipo, Some(ANA), Some(ahora()));
    let chat_b = m.chat_en(LINEA_B, EstadoConversacion::Equipo, Some(LUIS), Some(ahora()));
    c.responder(&atiende(ANA), EMPRESA, chat_a, texto("de A"))
        .await
        .unwrap();
    c.responder(&atiende(LUIS), EMPRESA, chat_b, texto("de B"))
        .await
        .unwrap();
    let s = mensajeria(&m);
    let de_a = s.arrendar(EMPRESA, LINEA, 10).await.unwrap();
    assert_eq!(
        de_a.iter().map(|x| x.contenido.as_str()).collect::<Vec<_>>(),
        ["de A"]
    );
    assert_eq!(de_a[0].desde_linea, comun::TELEFONO_LINEA);
    let de_b = s.arrendar(EMPRESA, LINEA_B, 10).await.unwrap();
    assert_eq!(
        de_b.iter().map(|x| x.contenido.as_str()).collect::<Vec<_>>(),
        ["de B"]
    );
    let sin = kernel::EmpresaId::desde(Uuid::from_u128(999));
    assert_eq!(
        s.arrendar(sin, LINEA, 10).await.unwrap_err(),
        ErrorSalida::EmpresaNoExiste
    );
}

// ---------------------------------------------------------------------------------------------------------------------
// Consultas

#[tokio::test]
async fn leer_pide_chats_ver_y_lo_ajeno_no_existe() {
    // Aceptación: 017-A9, 017-A10
    let m = Mundo::nuevo();
    let q = consultas(&m);
    assert!(q.lineas(&solo_ve(LUIS), EMPRESA).await.is_ok());
    assert!(q.plantillas(&solo_ve(LUIS), EMPRESA, None).await.is_ok());
    assert!(q.respuestas_rapidas(&solo_ve(LUIS), EMPRESA).await.is_ok());
    let sin_permiso = actor(LUIS, &[Permiso::PersonasVer]);
    assert_eq!(
        q.lineas(&sin_permiso, EMPRESA).await.unwrap_err(),
        ErrorChats::SinPermiso
    );
    assert_eq!(
        q.listar(&sin_permiso, EMPRESA, FiltroBandeja::default())
            .await
            .unwrap_err(),
        ErrorChats::SinPermiso
    );
    let ajena = Actor {
        usuario: Some(LUIS),
        admin_plataforma: false,
        membresias: vec![],
    };
    assert_eq!(
        q.lineas(&ajena, EMPRESA).await.unwrap_err(),
        ErrorChats::EmpresaNoExiste
    );
    let chat = ConversacionId::desde(Uuid::from_u128(5));
    assert_eq!(
        q.ver(&solo_ve(LUIS), EMPRESA, chat, VerChat::default())
            .await
            .unwrap_err(),
        ErrorChats::NoExiste
    );
    // Una empresa suspendida se oculta a sus miembros y se lee con admin-plataforma.
    m.con(|d| d.empresas.insert(EMPRESA, EstadoEmpresa::Suspendida));
    assert_eq!(
        q.lineas(&solo_ve(LUIS), EMPRESA).await.unwrap_err(),
        ErrorChats::EmpresaNoExiste
    );
    let admin = Actor {
        usuario: None,
        admin_plataforma: true,
        membresias: vec![],
    };
    assert!(q.lineas(&admin, EMPRESA).await.is_ok());
}

#[tokio::test]
async fn el_filtro_de_la_bandeja_se_interpreta_en_el_servicio() {
    // Aceptación: 017-A12, 017-A14
    let m = Mundo::nuevo();
    let q = consultas(&m);
    let f = FiltroBandeja {
        linea: Some(LINEA),
        seccion: Some("espera".into()),
        q: Some("  ROSÁ ".into()),
        despues: None,
        limite: Some(500),
    };
    q.listar(&solo_ve(LUIS), EMPRESA, f).await.unwrap();
    let pedido = m.con(|d| d.filtro_pedido.clone().unwrap());
    assert_eq!(pedido.estado, Some(EstadoConversacion::Esperando));
    assert_eq!(pedido.busqueda, Some(Busqueda::Nombre("rosa".into())));
    assert_eq!((pedido.linea, pedido.limite.valor()), (Some(LINEA), 100));
    let digitos = FiltroBandeja {
        q: Some("+51 654".into()),
        ..FiltroBandeja::default()
    };
    q.listar(&solo_ve(LUIS), EMPRESA, digitos).await.unwrap();
    assert_eq!(
        m.con(|d| d.filtro_pedido.clone().unwrap().busqueda),
        Some(Busqueda::Digitos("51654".into()))
    );
    for (seccion, q_texto, despues) in [
        (Some("otra"), None, None),
        (None, Some("a\0b"), None),
        (None, None, Some("inventado")),
    ] {
        let f = FiltroBandeja {
            seccion: seccion.map(Into::into),
            q: q_texto.map(Into::into),
            despues: despues.map(Into::into),
            ..FiltroBandeja::default()
        };
        let e = q.listar(&solo_ve(LUIS), EMPRESA, f).await.unwrap_err();
        assert!(
            matches!(e, ErrorChats::DatoInvalido(_) | ErrorChats::CursorInvalido),
            "{e:?}"
        );
    }
    let mal_cursor = VerChat {
        mensajes_limite: None,
        antes: Some("x".into()),
    };
    let chat = ConversacionId::desde(Uuid::from_u128(5));
    assert_eq!(
        q.ver(&solo_ve(LUIS), EMPRESA, chat, mal_cursor)
            .await
            .unwrap_err(),
        ErrorChats::CursorInvalido
    );
}

#[tokio::test]
async fn marcar_leido_lo_hace_quien_atiende_y_deja_su_fila() {
    // Aceptación: 017-A39
    let m = Mundo::nuevo();
    let chat = m.chat(EstadoConversacion::Equipo, Some(ANA), None);
    let c = comandos(&m);
    c.marcar_leido(&atiende(LUIS), EMPRESA, chat).await.unwrap();
    assert_eq!(m.con(|d| d.leidos.clone()), vec![chat]);
    assert_eq!(m.auditoria(), vec![("equipo", "marcar_leido")]);
    assert_eq!(
        c.marcar_leido(&solo_ve(LUIS), EMPRESA, chat).await.unwrap_err(),
        ErrorChats::SinPermiso
    );
    let ajeno = ConversacionId::desde(Uuid::from_u128(5));
    assert_eq!(
        c.marcar_leido(&atiende(LUIS), EMPRESA, ajeno).await.unwrap_err(),
        ErrorChats::NoExiste
    );
    assert_eq!(m.con(|d| d.leidos.len()), 1);
}

#[tokio::test]
async fn los_asesores_los_lee_quien_ve_y_vienen_de_la_api_de_usuarios() {
    // Aceptación: 017-A40
    let m = Mundo::nuevo();
    let q = consultas(&m);
    let v = q.asesores(&solo_ve(LUIS), EMPRESA, None).await.unwrap();
    assert_eq!(v.iter().map(|a| a.id).collect::<Vec<_>>(), vec![ANA, LUIS]);
    let sin = actor(LUIS, &[Permiso::PersonasVer]);
    assert_eq!(
        q.asesores(&sin, EMPRESA, None).await.unwrap_err(),
        ErrorChats::SinPermiso
    );
    let ajena = Actor {
        usuario: Some(LUIS),
        admin_plataforma: false,
        membresias: vec![],
    };
    assert_eq!(
        q.asesores(&ajena, EMPRESA, None).await.unwrap_err(),
        ErrorChats::EmpresaNoExiste
    );
}

#[tokio::test]
async fn reenviar_un_mensaje_fallido_lo_deja_otra_vez_en_la_cola() {
    // Aceptación: 017-A41
    let m = Mundo::nuevo();
    let chat = m.chat(EstadoConversacion::Equipo, Some(ANA), Some(ahora()));
    let c = comandos(&m);
    let enviado = c
        .responder(&atiende(ANA), EMPRESA, chat, texto("hola"))
        .await
        .unwrap()
        .id;
    // Sin estar fallido no se reenvía.
    assert_eq!(
        c.reenviar(&atiende(ANA), EMPRESA, enviado).await.unwrap_err(),
        ErrorChats::Chat(ErrorChat::NoEstaFallido)
    );
    m.marcar_fallido(enviado);
    // Otra persona no lo reenvía; quien solo ve, tampoco; uno que no existe, no.
    assert_eq!(
        c.reenviar(&atiende(LUIS), EMPRESA, enviado).await.unwrap_err(),
        ErrorChats::Chat(ErrorChat::NoEsSuyo)
    );
    assert_eq!(
        c.reenviar(&solo_ve(ANA), EMPRESA, enviado).await.unwrap_err(),
        ErrorChats::SinPermiso
    );
    assert_eq!(
        c.reenviar(
            &atiende(ANA),
            EMPRESA,
            kernel::MensajeId::desde(Uuid::from_u128(77))
        )
        .await
        .unwrap_err(),
        ErrorChats::NoExiste
    );
    // Con la ventana cerrada, el texto no; con ella abierta, sí.
    m.mover_reloj(Duration::hours(30));
    assert_eq!(
        c.reenviar(&atiende(ANA), EMPRESA, enviado).await.unwrap_err(),
        ErrorChats::Chat(ErrorChat::VentanaCerrada)
    );
    m.mover_reloj(Duration::hours(-30));
    let v = c.reenviar(&atiende(ANA), EMPRESA, enviado).await.unwrap();
    assert_eq!((v.id, v.estado_entrega), (enviado, None));
    m.con(|d| {
        assert!(
            d.salidas
                .iter()
                .all(|s| s.estado == "pendiente" && s.intentos == 0)
        )
    });
    assert!(m.auditoria().contains(&("equipo", "reenviar")));
}

#[tokio::test]
async fn reenviar_una_plantilla_vuelve_a_comprobar_que_siga_aprobada() {
    // Aceptación: 017-A45, 017-A41
    let m = Mundo::nuevo();
    let chat = m.chat(EstadoConversacion::Equipo, Some(ANA), Some(ahora()));
    let c = comandos(&m);
    let id = c
        .responder(
            &atiende(ANA),
            EMPRESA,
            chat,
            ResponderChat {
                contenido: None,
                plantilla_id: Some(PLANTILLA),
            },
        )
        .await
        .unwrap()
        .id;
    m.marcar_fallido(id);
    // Mientras la plantilla siga aprobada, se reenvía (aunque la ventana esté cerrada: la plantilla vale siempre).
    m.mover_reloj(Duration::hours(30));
    // Editada (vuelve a pendiente) o borrada, ya no.
    let aprobada = |m: &Mundo, valor: bool| {
        m.con(|d| {
            for (_, p) in d.plantillas.iter_mut().filter(|(_, p)| p.id == PLANTILLA) {
                p.aprobada = valor;
            }
        })
    };
    aprobada(&m, false);
    assert_eq!(
        c.reenviar(&atiende(ANA), EMPRESA, id).await.unwrap_err(),
        ErrorChats::Chat(ErrorChat::PlantillaNoDisponible)
    );
    m.con(|d| assert_eq!(d.mensajes.last().unwrap().estado, Some(EstadoEntrega::Fallido)));
    m.con(|d| d.plantillas.retain(|(_, p)| p.id != PLANTILLA));
    assert_eq!(
        c.reenviar(&atiende(ANA), EMPRESA, id).await.unwrap_err(),
        ErrorChats::Chat(ErrorChat::PlantillaNoDisponible)
    );
    m.con(|d| {
        d.plantillas.push((
            EMPRESA,
            conversaciones_domain::Plantilla {
                id: PLANTILLA,
                canal: LINEA,
                cuerpo: "Hola".into(),
                aprobada: true,
            },
        ))
    });
    let v = c.reenviar(&atiende(ANA), EMPRESA, id).await.unwrap();
    assert_eq!((v.id, v.estado_entrega), (id, None));
}

// ---------------------------------------------------------------------------------------------------------------------
// Filtro por marca (spec 028)

/// Ana atiende solo la marca A: el número `LINEA` es de la A y el `LINEA_B`, de la B.
fn con_marcas() -> Mundo {
    let m = Mundo::nuevo();
    m.marca_de(LINEA, MARCA_A);
    m.marca_de(LINEA_B, MARCA_B);
    m.ve_solo(ANA, &[MARCA_A]);
    m
}

#[tokio::test]
async fn las_lecturas_piden_al_almacen_solo_las_marcas_que_ve_la_persona() {
    // Aceptación: 028-R1, 028-R5
    let m = con_marcas();
    let q = consultas(&m);
    q.lineas(&solo_ve(ANA), EMPRESA).await.unwrap();
    q.listar(&solo_ve(ANA), EMPRESA, FiltroBandeja::default())
        .await
        .unwrap();
    q.ver(
        &solo_ve(ANA),
        EMPRESA,
        ConversacionId::desde(Uuid::from_u128(5)),
        VerChat::default(),
    )
    .await
    .unwrap_err();
    q.plantillas(&solo_ve(ANA), EMPRESA, None).await.unwrap();
    let solo_a = MarcasVisibles::Solo(vec![MARCA_A]);
    assert_eq!(m.con(|d| d.filtro_pedido.clone().unwrap().marcas), solo_a);
    let pedidas = m.con(|d| d.marcas_pedidas.clone());
    assert_eq!(
        pedidas,
        vec![
            ("lineas", solo_a.clone()),
            ("chat", solo_a.clone()),
            ("plantillas", solo_a)
        ]
    );
    // Quien no tiene marcas asignadas (Luis) ve todas: sin filtro.
    q.lineas(&solo_ve(LUIS), EMPRESA).await.unwrap();
    assert_eq!(
        m.con(|d| d.marcas_pedidas.last().unwrap().1.clone()),
        MarcasVisibles::Todas
    );
}

#[tokio::test]
async fn el_admin_de_plataforma_ve_todas_las_marcas_sin_preguntar() {
    // Aceptación: 028-R1
    let m = con_marcas();
    let admin = Actor {
        usuario: None,
        admin_plataforma: true,
        membresias: vec![],
    };
    consultas(&m).lineas(&admin, EMPRESA).await.unwrap();
    assert_eq!(
        m.con(|d| (d.marcas_pedidas.clone(), d.preguntas_de_marcas)),
        (vec![("lineas", MarcasVisibles::Todas)], 0)
    );
}

#[tokio::test]
async fn sin_el_permiso_de_ver_no_se_leen_las_marcas() {
    // Aceptación: 028-R5
    // Seguridad: quien no puede ver chats no provoca ni una lectura de marcas
    let m = con_marcas();
    let sin_permiso = actor(ANA, &[]);
    assert_eq!(
        consultas(&m).lineas(&sin_permiso, EMPRESA).await.unwrap_err(),
        ErrorChats::SinPermiso
    );
    assert_eq!(m.con(|d| d.preguntas_de_marcas), 0);
}

#[tokio::test]
async fn un_fallo_al_leer_las_marcas_niega_la_lectura() {
    // Seguridad: si no se pueden leer las marcas, no se devuelve nada (se niega por defecto, no se ve todo)
    let m = con_marcas();
    m.con(|d| d.cae = true);
    let e = consultas(&m).lineas(&solo_ve(ANA), EMPRESA).await.unwrap_err();
    assert!(matches!(e, ErrorChats::Almacen(_)), "{e:?}");
}

#[tokio::test]
async fn los_comandos_sobre_un_chat_de_otra_marca_dan_404_y_no_cambian_nada() {
    // Aceptación: 028-R2
    // Seguridad: quien solo tiene la marca A no toma, responde, pasa, resuelve, anota ni marca leído un chat de la B
    let m = con_marcas();
    let c = comandos(&m);
    let ana = atiende(ANA);
    let b = m.chat_en(LINEA_B, EstadoConversacion::Esperando, None, None);
    let b_de_ana = m.chat_en(LINEA_B, EstadoConversacion::Equipo, Some(ANA), Some(ahora()));
    let no_existe = ErrorChats::NoExiste;
    assert_eq!(c.tomar(&ana, EMPRESA, b).await.unwrap_err(), no_existe);
    assert_eq!(
        c.responder(&ana, EMPRESA, b_de_ana, texto("hola"))
            .await
            .unwrap_err(),
        no_existe
    );
    let pasar = PasarChat {
        a: LUIS,
        nota: "te lo paso".into(),
    };
    assert_eq!(
        c.pasar(&ana, EMPRESA, b_de_ana, pasar).await.unwrap_err(),
        no_existe
    );
    let resolver = ResolverChat {
        motivo: "inscrito".into(),
    };
    assert_eq!(
        c.resolver(&ana, EMPRESA, b_de_ana, resolver).await.unwrap_err(),
        no_existe
    );
    let nota = Anotar {
        texto: "una nota".into(),
    };
    assert_eq!(
        c.anotar(&ana, EMPRESA, b_de_ana, nota).await.unwrap_err(),
        no_existe
    );
    assert_eq!(
        c.marcar_leido(&ana, EMPRESA, b_de_ana).await.unwrap_err(),
        no_existe
    );
    // Nada cambió: ni el estado, ni el asesor, ni mensajes, notas, lecturas o auditoría.
    assert_eq!(m.leer(b).estado(), EstadoConversacion::Esperando);
    assert_eq!(m.leer(b_de_ana).estado(), EstadoConversacion::Equipo);
    assert_eq!(m.leer(b_de_ana).asesor(), Some(ANA));
    m.con(|d| {
        assert!(d.mensajes.is_empty() && d.notas.is_empty() && d.leidos.is_empty() && d.pases.is_empty());
        assert!(d.auditoria.is_empty(), "{:?}", d.auditoria);
    });
}

#[tokio::test]
async fn reenviar_un_mensaje_de_un_chat_de_otra_marca_da_404() {
    // Aceptación: 028-R2
    // Seguridad: un mensaje fallido de una marca que ya no se ve no se reenvía
    let m = Mundo::nuevo();
    let chat = m.chat(EstadoConversacion::Equipo, Some(ANA), Some(ahora()));
    let c = comandos(&m);
    let enviado = c
        .responder(&atiende(ANA), EMPRESA, chat, texto("hola"))
        .await
        .unwrap()
        .id;
    m.marcar_fallido(enviado);
    // El Administrador le quita a Ana la marca del número después del envío.
    m.marca_de(LINEA, MARCA_B);
    m.ve_solo(ANA, &[MARCA_A]);
    assert_eq!(
        c.reenviar(&atiende(ANA), EMPRESA, enviado).await.unwrap_err(),
        ErrorChats::NoExiste
    );
    m.con(|d| assert_eq!(d.mensajes.last().unwrap().estado, Some(EstadoEntrega::Fallido)));
    // Con su marca, sí.
    m.ve_solo(ANA, &[MARCA_B]);
    assert!(c.reenviar(&atiende(ANA), EMPRESA, enviado).await.is_ok());
}

#[tokio::test]
async fn lo_de_su_marca_un_numero_sin_marca_y_quien_ve_todas_siguen_funcionando() {
    // Aceptación: 028-A5, 028-A6
    let m = con_marcas();
    let c = comandos(&m);
    // Su marca.
    let a = m.chat(EstadoConversacion::Esperando, None, None);
    assert!(c.tomar(&atiende(ANA), EMPRESA, a).await.is_ok());
    // Un número sin marca: se atiende sin preguntar qué marcas ve.
    let sin_marca = CanalId::desde(Uuid::from_u128(0x99));
    let preguntas = m.con(|d| d.preguntas_de_marcas);
    let libre = m.chat_en(sin_marca, EstadoConversacion::Esperando, None, None);
    assert!(c.tomar(&atiende(ANA), EMPRESA, libre).await.is_ok());
    assert_eq!(
        m.con(|d| d.preguntas_de_marcas),
        preguntas,
        "un número sin marca no pregunta"
    );
    // Quien ve todas (Luis, sin marcas asignadas) toma el de la B.
    let b = m.chat_en(LINEA_B, EstadoConversacion::Esperando, None, None);
    assert!(c.tomar(&atiende(LUIS), EMPRESA, b).await.is_ok());
}

// Asignar solo a quien ve la marca (spec 028, 028-R7)

/// Luis ve todas las marcas y Ana solo la B; el chat de Luis es del número `LINEA`, de la marca A.
fn chat_de_a_para_quien_no_ve_a() -> (Mundo, ConversacionId) {
    let m = con_marcas();
    m.ve_solo(ANA, &[MARCA_B]);
    let chat = m.chat(EstadoConversacion::Equipo, Some(LUIS), Some(ahora()));
    (m, chat)
}

#[tokio::test]
async fn pasar_a_quien_no_ve_la_marca_del_chat_da_422_en_a_y_no_cambia_nada() {
    // Aceptación: 028-R7, 028-A11
    // Seguridad: no se le deja a alguien un chat que recibe como 404 al abrirlo
    let (m, chat) = chat_de_a_para_quien_no_ve_a();
    let pasar = PasarChat {
        a: ANA,
        nota: "te lo paso".into(),
    };
    let e = comandos(&m)
        .pasar(&atiende(LUIS), EMPRESA, chat, pasar)
        .await
        .unwrap_err();
    assert!(
        matches!(e, ErrorChats::DatoInvalido(ref d) if d.campo == "a"),
        "{e:?}"
    );
    assert_eq!(m.leer(chat).asesor(), Some(LUIS));
    m.con(|d| assert!(d.pases.is_empty() && d.auditoria.is_empty()));
}

#[tokio::test]
async fn pasar_a_quien_ve_la_marca_o_en_un_numero_sin_marca_sigue_andando() {
    // Aceptación: 028-A11
    let (m, chat) = chat_de_a_para_quien_no_ve_a();
    let c = comandos(&m);
    // Con la marca A asignada a Ana, sí.
    m.ve_solo(ANA, &[MARCA_A]);
    let pasar = |a| PasarChat { a, nota: "x".into() };
    assert_eq!(
        c.pasar(&atiende(LUIS), EMPRESA, chat, pasar(ANA))
            .await
            .unwrap()
            .asesor,
        Some(ANA)
    );
    // Un número sin marca no pregunta qué ve el destinatario.
    let libre = m.chat_en(
        CanalId::desde(Uuid::from_u128(0x99)),
        EstadoConversacion::Equipo,
        Some(LUIS),
        None,
    );
    m.ve_solo(ANA, &[MARCA_B]);
    let preguntas = m.con(|d| d.preguntas_de_marcas);
    assert!(c.pasar(&atiende(LUIS), EMPRESA, libre, pasar(ANA)).await.is_ok());
    assert_eq!(m.con(|d| d.preguntas_de_marcas), preguntas);
}

#[tokio::test]
async fn los_asesores_de_un_chat_son_solo_quienes_ven_su_marca() {
    // Aceptación: 028-R7, 028-A11
    // Seguridad: la lista que arma el selector de «pasar» no ofrece a quien recibiría el chat como 404
    let (m, chat) = chat_de_a_para_quien_no_ve_a();
    let q = consultas(&m);
    let ids =
        |v: Vec<conversaciones_application::AsesorVista>| v.into_iter().map(|a| a.id).collect::<Vec<_>>();
    // Ana ve solo la B, Luis ve todas: del chat de la A solo se ofrece a Luis. Sin `chat`, a las dos personas.
    assert_eq!(
        ids(q.asesores(&solo_ve(LUIS), EMPRESA, Some(chat)).await.unwrap()),
        vec![LUIS]
    );
    assert_eq!(
        ids(q.asesores(&solo_ve(LUIS), EMPRESA, None).await.unwrap()),
        vec![ANA, LUIS]
    );
    // Con la marca A asignada, también a Ana.
    m.ve_solo(ANA, &[MARCA_A]);
    assert_eq!(
        ids(q.asesores(&solo_ve(LUIS), EMPRESA, Some(chat)).await.unwrap()),
        vec![ANA, LUIS]
    );
}

#[tokio::test]
async fn los_asesores_de_un_chat_preguntan_sus_marcas_en_un_solo_lote() {
    // Aceptación: 028-R7, 028-A11 (issue #49, punto 3)
    // La lista de asesores de un chat no pregunta una vez por asesor: una sola pregunta para todos.
    let (m, chat) = chat_de_a_para_quien_no_ve_a();
    let preguntas = m.con(|d| d.preguntas_de_marcas);
    let v = consultas(&m)
        .asesores(&solo_ve(LUIS), EMPRESA, Some(chat))
        .await
        .unwrap();
    assert_eq!(v.into_iter().map(|a| a.id).collect::<Vec<_>>(), vec![LUIS]);
    // Una pregunta suelta por las marcas del actor (Luis) y un solo lote con los dos asesores.
    assert_eq!(m.con(|d| d.preguntas_de_marcas), preguntas + 1);
    assert_eq!(m.con(|d| (d.lotes_de_marcas, d.personas_en_lotes)), (1, 2));
}

#[tokio::test]
async fn los_asesores_de_un_chat_sin_marca_son_todos_y_sin_preguntar() {
    // Aceptación: 028-A11
    let (m, _) = chat_de_a_para_quien_no_ve_a();
    let libre = m.chat_en(
        CanalId::desde(Uuid::from_u128(0x99)),
        EstadoConversacion::Equipo,
        Some(LUIS),
        None,
    );
    let preguntas = m.con(|d| d.preguntas_de_marcas);
    let v = consultas(&m)
        .asesores(&solo_ve(LUIS), EMPRESA, Some(libre))
        .await
        .unwrap();
    assert_eq!(v.len(), 2);
    // Solo se preguntó por las marcas del actor (Luis), no por las de cada asesor.
    assert_eq!(m.con(|d| d.preguntas_de_marcas), preguntas + 1);
}

#[tokio::test]
async fn los_asesores_de_un_chat_de_otra_marca_o_que_no_existe_dan_404() {
    // Aceptación: 028-A11
    // Seguridad: la lista de un chat que el actor no ve no revela que existe ni a quién se le podría pasar
    let (m, chat) = chat_de_a_para_quien_no_ve_a();
    let q = consultas(&m);
    // Ana ve solo la B: el chat de la A no existe para ella; uno inventado, tampoco.
    assert_eq!(
        q.asesores(&solo_ve(ANA), EMPRESA, Some(chat)).await.unwrap_err(),
        ErrorChats::NoExiste
    );
    let inventado = ConversacionId::desde(Uuid::from_u128(0xDEAD));
    assert_eq!(
        q.asesores(&solo_ve(LUIS), EMPRESA, Some(inventado))
            .await
            .unwrap_err(),
        ErrorChats::NoExiste
    );
    // Sin `chats:ver`, ni se mira el chat.
    let sin = actor(LUIS, &[Permiso::PersonasVer]);
    assert_eq!(
        q.asesores(&sin, EMPRESA, Some(chat)).await.unwrap_err(),
        ErrorChats::SinPermiso
    );
}
