//! Pedir una publicación: permiso por rol, lo ajeno se oculta, la marca debe existir y estar activa, el pedido es
//! idempotente y deja auditoría con actor «equipo». Aceptación de los requisitos 1, 9 y 14 de la spec 012.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod doble;

use doble::*;
use kernel::{Actor, MarcaId, MarcasVisibles, Permiso, UsuarioId};
use publicaciones_application::ports::outbound::ActorAuditoria;
use publicaciones_application::use_cases::{
    DatosEvento, EntradaTrabajo, ErrorPedido, PLATAFORMA_POR_DEFECTO, PedidoPublicacion, PedirPublicacion,
};
use publicaciones_domain::{Formato, Plataforma};

type Caso = PedirPublicacion<MarcasDoble, MarcasDoble, ColaMem, AuditoriaDoble, EntornoDoble, VisiblesDoble>;

fn caso(cola: &ColaMem, auditoria: &AuditoriaDoble, marcas: MarcasDoble) -> Caso {
    caso_con(cola, auditoria, marcas, VisiblesDoble::default())
}

/// El caso con las marcas que ve la persona (spec 019).
fn caso_con(
    cola: &ColaMem,
    auditoria: &AuditoriaDoble,
    marcas: MarcasDoble,
    visibles: VisiblesDoble,
) -> Caso {
    PedirPublicacion::nuevo(
        marcas.clone(),
        marcas,
        cola.clone(),
        auditoria.clone(),
        EntornoDoble::nuevo(1),
        visibles,
    )
}

fn pedido(formato: Formato) -> PedidoPublicacion {
    PedidoPublicacion {
        marca: MARCA,
        formato,
        plataforma: Some(Plataforma::Instagram),
        tema: "Cómo fijar tu precio".into(),
        brief: Some("  para emprendedores ".into()),
        laminas: None,
        evento: None,
        id_pedido: "pedido-1".into(),
    }
}

fn evento() -> DatosEvento {
    doble::evento()
}

#[tokio::test]
async fn cuatro_roles_piden_y_se_encola_con_quien_pidio() {
    for rol in [
        "Marketing",
        "Coordinación de marketing",
        "Gerencia",
        "Administrador",
    ] {
        let (cola, aud) = (ColaMem::default(), AuditoriaDoble::default());
        let id = caso(&cola, &aud, MarcasDoble::default())
            .pedir(&actor(rol, EMPRESA), EMPRESA, pedido(Formato::Carrusel))
            .await
            .unwrap();
        let encolados = cola.encolados();
        assert_eq!(encolados.len(), 1, "{rol}");
        assert_eq!(encolados[0].clave, "publicacion:pedido-1");
        let entrada: EntradaTrabajo = serde_json::from_str(&encolados[0].entrada).unwrap();
        assert_eq!(entrada.solicitado_por, PERSONA);
        assert_eq!(entrada.brief.as_deref(), Some("para emprendedores"));
        // El id de la publicación queda reservado en la entrada; el trabajo nace sin publicación (la conecta la entrega).
        assert!(!entrada.publicacion.is_nil());
        // La auditoría del pedido es del equipo, de esa persona, sin herramienta.
        let anotadas = aud.0.lock().unwrap().clone();
        assert_eq!(anotadas.len(), 1);
        assert_eq!(anotadas[0].0, id);
        assert_eq!(anotadas[0].1.actor, ActorAuditoria::Equipo);
        assert_eq!(anotadas[0].1.usuario, Some(PERSONA));
        assert_eq!(anotadas[0].1.herramienta, None);
    }
}

#[tokio::test]
async fn atencion_al_cliente_no_puede_pedir_y_no_se_encola_nada() {
    let (cola, aud) = (ColaMem::default(), AuditoriaDoble::default());
    let e = caso(&cola, &aud, MarcasDoble::default())
        .pedir(
            &actor("Atención al cliente", EMPRESA),
            EMPRESA,
            pedido(Formato::Imagen),
        )
        .await
        .unwrap_err();
    assert_eq!(e, ErrorPedido::SinPermiso);
    assert!(cola.encolados().is_empty() && aud.0.lock().unwrap().is_empty());
}

#[tokio::test]
async fn quien_es_de_otra_empresa_o_esta_suspendido_no_ve_ni_que_existe() {
    let (cola, aud) = (ColaMem::default(), AuditoriaDoble::default());
    let c = caso(&cola, &aud, MarcasDoble::default());
    let de_fuera = actor("Marketing", OTRA_EMPRESA);
    assert_eq!(
        c.pedir(&de_fuera, EMPRESA, pedido(Formato::Imagen))
            .await
            .unwrap_err(),
        ErrorPedido::Oculto
    );
    let mut suspendido = actor("Marketing", EMPRESA);
    suspendido.membresias[0].activa = false;
    assert_eq!(
        c.pedir(&suspendido, EMPRESA, pedido(Formato::Imagen))
            .await
            .unwrap_err(),
        ErrorPedido::Oculto
    );
    let c2 = caso(
        &cola,
        &aud,
        MarcasDoble {
            empresa_activa: Some(false),
            ..MarcasDoble::default()
        },
    );
    assert_eq!(
        c2.pedir(&actor("Marketing", EMPRESA), EMPRESA, pedido(Formato::Imagen))
            .await
            .unwrap_err(),
        ErrorPedido::Oculto
    );
    assert!(cola.encolados().is_empty());
}

#[tokio::test]
async fn sin_persona_enlazada_no_hay_a_nombre_de_quien_producir() {
    let (cola, aud) = (ColaMem::default(), AuditoriaDoble::default());
    let admin = Actor {
        usuario: None,
        admin_plataforma: true,
        membresias: vec![],
    };
    let e = caso(&cola, &aud, MarcasDoble::default())
        .pedir(&admin, EMPRESA, pedido(Formato::Imagen))
        .await
        .unwrap_err();
    assert_eq!(e, ErrorPedido::SinPermiso);
}

#[tokio::test]
async fn un_admin_de_plataforma_sin_membresia_permitida_se_rechaza_porque_el_trabajador_no_podria_producir() {
    // Antes recibía 202 y el trabajador, que lo reconstruye sin ser admin, cerraba el trabajo como negado sin avisarle.
    let (cola, aud) = (ColaMem::default(), AuditoriaDoble::default());
    let sin_membresia = Actor {
        usuario: Some(UsuarioId::desde(PERSONA)),
        admin_plataforma: true,
        membresias: vec![],
    };
    let con_rol_sin_permiso = Actor {
        membresias: actor("Atención al cliente", EMPRESA).membresias,
        ..sin_membresia.clone()
    };
    let de_otra_empresa = Actor {
        membresias: actor("Marketing", OTRA_EMPRESA).membresias,
        ..sin_membresia.clone()
    };
    for (nombre, quien) in [
        ("sin membresías", &sin_membresia),
        ("rol sin permiso", &con_rol_sin_permiso),
        ("miembro solo de otra empresa", &de_otra_empresa),
    ] {
        let e = caso(&cola, &aud, MarcasDoble::default())
            .pedir(quien, EMPRESA, pedido(Formato::Imagen))
            .await
            .unwrap_err();
        assert_eq!(e, ErrorPedido::SinPermiso, "{nombre}");
    }
    assert!(cola.encolados().is_empty());
    // Con una membresía activa y un rol permitido sí puede, sea o no admin de plataforma.
    let con_membresia = Actor {
        admin_plataforma: true,
        ..actor("Marketing", EMPRESA)
    };
    caso(&cola, &aud, MarcasDoble::default())
        .pedir(&con_membresia, EMPRESA, pedido(Formato::Imagen))
        .await
        .unwrap();
}

#[tokio::test]
async fn la_marca_de_otra_empresa_o_inexistente_se_oculta_y_la_archivada_se_rechaza() {
    let (cola, aud) = (ColaMem::default(), AuditoriaDoble::default());
    let actor = actor("Gerencia", EMPRESA);
    let sin_marca = MarcasDoble {
        marca: None,
        ..MarcasDoble::default()
    };
    let e = caso(&cola, &aud, sin_marca)
        .pedir(&actor, EMPRESA, pedido(Formato::Imagen))
        .await
        .unwrap_err();
    assert_eq!(e, ErrorPedido::Oculto);
    let mut otra = pedido(Formato::Imagen);
    otra.marca = kernel::MarcaId::desde(uuid::Uuid::from_u128(0xBEEF));
    let e = caso(&cola, &aud, MarcasDoble::default())
        .pedir(&actor, EMPRESA, otra)
        .await
        .unwrap_err();
    assert_eq!(e, ErrorPedido::Oculto);
    let mut archivada = marca();
    archivada.activa = false;
    let e = caso(
        &cola,
        &aud,
        MarcasDoble {
            marca: Some(archivada),
            ..MarcasDoble::default()
        },
    )
    .pedir(&actor, EMPRESA, pedido(Formato::Imagen))
    .await
    .unwrap_err();
    assert_eq!(e, ErrorPedido::MarcaArchivada);
    assert!(cola.encolados().is_empty());
}

#[tokio::test]
async fn repetir_el_pedido_devuelve_el_mismo_trabajo_sin_duplicar() {
    let (cola, aud) = (ColaMem::default(), AuditoriaDoble::default());
    let c = caso(&cola, &aud, MarcasDoble::default());
    let a = actor("Marketing", EMPRESA);
    let uno = c.pedir(&a, EMPRESA, pedido(Formato::Carrusel)).await.unwrap();
    let dos = c.pedir(&a, EMPRESA, pedido(Formato::Carrusel)).await.unwrap();
    assert_eq!(uno, dos);
    assert_eq!(cola.encolados().len(), 1);
    // Otro id de pedido es otro trabajo.
    let mut otro = pedido(Formato::Carrusel);
    otro.id_pedido = "pedido-2".into();
    assert_ne!(c.pedir(&a, EMPRESA, otro).await.unwrap(), uno);
}

#[tokio::test]
async fn los_pedidos_que_no_sirven_se_rechazan_con_su_campo() {
    let (cola, aud) = (ColaMem::default(), AuditoriaDoble::default());
    let c = caso(&cola, &aud, MarcasDoble::default());
    let a = actor("Marketing", EMPRESA);
    let casos: Vec<(&str, PedidoPublicacion)> = vec![
        (
            "tema",
            PedidoPublicacion {
                tema: "   ".into(),
                ..pedido(Formato::Carrusel)
            },
        ),
        (
            "id_pedido",
            PedidoPublicacion {
                id_pedido: String::new(),
                ..pedido(Formato::Carrusel)
            },
        ),
        (
            "id_pedido",
            PedidoPublicacion {
                id_pedido: "x".repeat(101),
                ..pedido(Formato::Carrusel)
            },
        ),
        (
            "brief",
            PedidoPublicacion {
                brief: Some("x".repeat(4001)),
                ..pedido(Formato::Carrusel)
            },
        ),
        (
            "laminas",
            PedidoPublicacion {
                laminas: Some(0),
                ..pedido(Formato::Carrusel)
            },
        ),
        (
            "laminas",
            PedidoPublicacion {
                laminas: Some(3),
                ..pedido(Formato::Flyer)
            },
        ),
        ("evento", pedido(Formato::Flyer)),
        (
            "evento",
            PedidoPublicacion {
                evento: Some(evento()),
                ..pedido(Formato::Carrusel)
            },
        ),
        (
            "evento.titulo",
            PedidoPublicacion {
                evento: Some(DatosEvento {
                    titulo: " ".into(),
                    ..evento()
                }),
                ..pedido(Formato::Flyer)
            },
        ),
    ];
    for (campo, p) in casos {
        let e = c.pedir(&a, EMPRESA, p).await.unwrap_err();
        assert!(
            matches!(&e, ErrorPedido::Invalido { campo: c, .. } if *c == campo),
            "{campo}: {e:?}"
        );
    }
    assert!(cola.encolados().is_empty());
}

#[tokio::test]
async fn un_flyer_con_evento_y_sin_tema_se_acepta() {
    let (cola, aud) = (ColaMem::default(), AuditoriaDoble::default());
    let p = PedidoPublicacion {
        tema: String::new(),
        evento: Some(evento()),
        ..pedido(Formato::Flyer)
    };
    caso(&cola, &aud, MarcasDoble::default())
        .pedir(&actor("Marketing", EMPRESA), EMPRESA, p)
        .await
        .unwrap();
    assert_eq!(cola.encolados().len(), 1);
}

#[tokio::test]
async fn sin_red_se_usa_instagram_y_con_red_se_respeta() {
    let (cola, aud) = (ColaMem::default(), AuditoriaDoble::default());
    let c = caso(&cola, &aud, MarcasDoble::default());
    let a = actor("Marketing", EMPRESA);
    let sin_red = PedidoPublicacion {
        plataforma: None,
        ..pedido(Formato::Imagen)
    };
    c.pedir(&a, EMPRESA, sin_red).await.unwrap();
    let con_red = PedidoPublicacion {
        plataforma: Some(Plataforma::Tiktok),
        id_pedido: "pedido-2".into(),
        ..pedido(Formato::Imagen)
    };
    c.pedir(&a, EMPRESA, con_red).await.unwrap();
    let redes: Vec<String> = cola
        .encolados()
        .iter()
        .map(|e| {
            serde_json::from_str::<EntradaTrabajo>(&e.entrada)
                .unwrap()
                .plataforma
        })
        .collect();
    assert_eq!(redes, ["instagram", "tiktok"]);
    assert_eq!(PLATAFORMA_POR_DEFECTO, Plataforma::Instagram);
}

// Aceptación: 021-R2
// Seguridad: sin `publicaciones:pedir` no se pide, aunque el rol ya viera publicaciones.
#[tokio::test]
async fn sin_el_permiso_de_pedir_no_se_pide_y_no_se_encola_nada() {
    let (cola, aud) = (ColaMem::default(), AuditoriaDoble::default());
    let sin = actor_con(
        "Marketing",
        EMPRESA,
        permisos_sin("Marketing", Permiso::PublicacionesPedir),
    );
    // Solo con `publicaciones:ver` tampoco: ver no es pedir.
    let solo_ver = actor_con("Marketing", EMPRESA, vec![Permiso::PublicacionesVer]);
    for quien in [&sin, &solo_ver] {
        let e = caso(&cola, &aud, MarcasDoble::default())
            .pedir(quien, EMPRESA, pedido(Formato::Imagen))
            .await
            .unwrap_err();
        assert_eq!(e, ErrorPedido::SinPermiso);
    }
    assert!(cola.encolados().is_empty() && aud.0.lock().unwrap().is_empty());
}

// Regla 021: el Administrador le da `publicaciones:pedir` a Atención al cliente y ya puede pedir.
#[tokio::test]
async fn si_el_administrador_le_da_el_permiso_a_atencion_al_cliente_ya_puede_pedir() {
    let (cola, aud) = (ColaMem::default(), AuditoriaDoble::default());
    let atencion = actor_con(
        "Atención al cliente",
        EMPRESA,
        permisos_con("Atención al cliente", Permiso::PublicacionesPedir),
    );
    caso(&cola, &aud, MarcasDoble::default())
        .pedir(&atencion, EMPRESA, pedido(Formato::Imagen))
        .await
        .unwrap();
    assert_eq!(cola.encolados().len(), 1);
}

// Aceptación: 019-R2
#[tokio::test]
async fn quien_tiene_marcas_asignadas_solo_pide_para_ellas_y_las_otras_no_existen() {
    let otra_marca = MarcaId::desde(uuid::Uuid::from_u128(0xA2));
    let a = actor("Marketing", EMPRESA);
    // Solo ve la marca de otro: pedir para MARCA es como si no existiera, y no se encola ni se audita nada.
    let (cola, aud) = (ColaMem::default(), AuditoriaDoble::default());
    let visibles = VisiblesDoble::con(MarcasVisibles::Solo(vec![otra_marca]));
    let e = caso_con(&cola, &aud, MarcasDoble::default(), visibles)
        .pedir(&a, EMPRESA, pedido(Formato::Imagen))
        .await
        .unwrap_err();
    assert_eq!(e, ErrorPedido::Oculto);
    assert!(cola.encolados().is_empty() && aud.0.lock().unwrap().is_empty());
    // Con su marca en la lista, o con todas, sí se encola.
    for visibles in [
        MarcasVisibles::Solo(vec![MARCA, otra_marca]),
        MarcasVisibles::Todas,
    ] {
        let (cola, aud) = (ColaMem::default(), AuditoriaDoble::default());
        caso_con(&cola, &aud, MarcasDoble::default(), VisiblesDoble::con(visibles))
            .pedir(&a, EMPRESA, pedido(Formato::Imagen))
            .await
            .unwrap();
        assert_eq!(cola.encolados().len(), 1);
    }
}

// Seguridad: sin ninguna marca visible no se pide nada, y primero va el permiso (sin él no se consulta a usuarios).
// Aceptación: 019-R2
#[tokio::test]
async fn sin_marcas_visibles_no_se_pide_y_sin_permiso_ni_se_pregunta_por_ellas() {
    let (cola, aud) = (ColaMem::default(), AuditoriaDoble::default());
    let ninguna = VisiblesDoble::con(MarcasVisibles::Solo(vec![]));
    let e = caso_con(&cola, &aud, MarcasDoble::default(), ninguna)
        .pedir(&actor("Gerencia", EMPRESA), EMPRESA, pedido(Formato::Imagen))
        .await
        .unwrap_err();
    assert_eq!(e, ErrorPedido::Oculto);
    let visibles = VisiblesDoble::default();
    let e = caso_con(&cola, &aud, MarcasDoble::default(), visibles.clone())
        .pedir(
            &actor("Atención al cliente", EMPRESA),
            EMPRESA,
            pedido(Formato::Imagen),
        )
        .await
        .unwrap_err();
    assert_eq!(e, ErrorPedido::SinPermiso);
    assert!(visibles.preguntas().is_empty());
    assert!(cola.encolados().is_empty());
}
