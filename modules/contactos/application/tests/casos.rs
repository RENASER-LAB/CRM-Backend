//! Pruebas de los casos de uso de contactos con dobles en memoria. Cada regla con su camino que debe fallar. Los ids
//! `015-A#` son los escenarios de la spec 015.
// En los ayudantes de prueba, un unwrap que falla es la prueba que falla.
#![allow(clippy::unwrap_used)]

mod comun;

use comun::{Almacen, Empresas};
use contactos_api::{BuscarOCrearContacto, ConsultaContactos, ErrorBuscarOCrear};
use contactos_application::ports::outbound::EstadoEmpresa;
use contactos_application::{
    ComandosContactos, ConsultasContactos, CrearContacto, EditarContacto, ErrorContactos, FiltroContactos,
    RegistrarConsentimiento, ServicioComandosContactos, ServicioConsultasContactos,
};
use kernel::{Actor, ActorTipo, ContactoId, EmpresaId, Limite, Membresia, Permiso, UsuarioId, Version};
use uuid::Uuid;

const A: EmpresaId = EmpresaId::desde(Uuid::from_u128(0xa));
const B: EmpresaId = EmpresaId::desde(Uuid::from_u128(0xb));
const SUSPENDIDA: EmpresaId = EmpresaId::desde(Uuid::from_u128(0xc));
const NO_EXISTE: EmpresaId = EmpresaId::desde(Uuid::from_u128(0xd));
const PERSONA: UsuarioId = UsuarioId::desde(Uuid::from_u128(0x77));

/// Los dos lados sobre el mismo almacén y las mismas empresas en memoria: `c` cambia datos (comandos) y `q` solo lee
/// (consultas); los dos dan además la API pública.
struct Servicio {
    c: ServicioComandosContactos<Almacen, Empresas>,
    q: ServicioConsultasContactos<Almacen, Empresas>,
    almacen: Almacen,
}

fn servicio() -> Servicio {
    let empresas = Empresas::con(&[
        (A, EstadoEmpresa::Activa),
        (B, EstadoEmpresa::Activa),
        (SUSPENDIDA, EstadoEmpresa::Suspendida),
    ]);
    let almacen = Almacen::default();
    Servicio {
        c: ServicioComandosContactos::nuevo(almacen.clone(), empresas.clone()),
        q: ServicioConsultasContactos::nuevo(almacen.clone(), empresas),
        almacen,
    }
}

fn admin_plataforma() -> Actor {
    Actor {
        usuario: None,
        admin_plataforma: true,
        membresias: vec![],
    }
}

/// Una persona con membresía activa en la empresa y esos permisos.
fn de(empresa: EmpresaId, permisos: &[Permiso]) -> Actor {
    Actor {
        usuario: Some(PERSONA),
        admin_plataforma: false,
        membresias: vec![Membresia {
            empresa,
            rol: "Rol".into(),
            permisos: permisos.to_vec(),
            activa: true,
        }],
    }
}

fn maneja(empresa: EmpresaId) -> Actor {
    de(empresa, &[Permiso::ContactosVer, Permiso::ContactosManejar])
}

fn solo_ve(empresa: EmpresaId) -> Actor {
    de(empresa, &[Permiso::ContactosVer])
}

fn con_telefono(telefono: &str) -> CrearContacto {
    CrearContacto {
        telefono: Some(telefono.into()),
        ..CrearContacto::default()
    }
}

fn filtro(q: Option<&str>, despues: Option<ContactoId>, limite: u16) -> FiltroContactos {
    FiltroContactos {
        q: q.map(Into::into),
        despues,
        limite: Limite::desde(Some(limite)),
    }
}

async fn crear(s: &Servicio, empresa: EmpresaId, d: CrearContacto) -> ContactoId {
    s.c.crear(&maneja(empresa), empresa, d).await.unwrap().id
}

fn consentimiento(finalidad: &str, canal: &str, otorgado: bool) -> RegistrarConsentimiento {
    RegistrarConsentimiento {
        finalidad: finalidad.into(),
        canal: canal.into(),
        otorgado,
        fuente: "manual".into(),
    }
}

#[tokio::test]
async fn crear_deja_sus_identidades_principales_en_la_version_1() {
    // Aceptación: 015-A1
    let s = servicio();
    let v =
        s.c.crear(
            &maneja(A),
            A,
            CrearContacto {
                nombre: Some(" Rosa  Quispe ".into()),
                telefono: Some("+51 987 654 321".into()),
                correo: Some("Rosa@Renaser.PE".into()),
                ..CrearContacto::default()
            },
        )
        .await
        .unwrap();
    assert_eq!(v.version, Version(1));
    assert_eq!(v.nombre.as_deref(), Some("Rosa Quispe"));
    let identidades: Vec<_> = v
        .identidades
        .iter()
        .map(|i| (i.tipo, i.valor.as_str(), i.es_principal))
        .collect();
    assert_eq!(
        identidades,
        vec![
            ("email", "rosa@renaser.pe", true),
            ("telefono", "+51987654321", true)
        ]
    );
    assert!(v.consentimientos.is_empty());
}

#[tokio::test]
async fn el_mismo_telefono_o_correo_en_la_empresa_es_un_error_y_no_duplica() {
    // Aceptación: 015-A2
    let s = servicio();
    crear(
        &s,
        A,
        CrearContacto {
            correo: Some("rosa@renaser.pe".into()),
            ..con_telefono("+51987654321")
        },
    )
    .await;
    for repetido in [
        con_telefono("+51 987-654-321"),
        CrearContacto {
            correo: Some("ROSA@renaser.pe".into()),
            ..CrearContacto::default()
        },
        // Una identidad nueva junto a una repetida tampoco deja nada.
        CrearContacto {
            whatsapp_id: Some("nueva".into()),
            ..con_telefono("+51987654321")
        },
    ] {
        let e = s.c.crear(&maneja(A), A, repetido).await.unwrap_err();
        assert_eq!(e, ErrorContactos::IdentidadRepetida);
    }
    assert_eq!(s.almacen.contactos_de(A), 1);
    // En otra empresa el mismo teléfono es otro contacto.
    crear(&s, B, con_telefono("+51987654321")).await;
    assert_eq!(s.almacen.contactos_de(B), 1);
}

#[tokio::test]
async fn el_documento_repetido_en_la_empresa_es_un_error() {
    // Aceptación: 015-A2
    let s = servicio();
    let con_documento = |tel: &str| CrearContacto {
        tipo_documento: Some("dni".into()),
        numero_documento: Some("12345678".into()),
        ..con_telefono(tel)
    };
    crear(&s, A, con_documento("+51987654321")).await;
    let e =
        s.c.crear(&maneja(A), A, con_documento("+51911111111"))
            .await
            .unwrap_err();
    assert_eq!(e, ErrorContactos::DocumentoRepetido);
    crear(&s, B, con_documento("+51911111111")).await;
}

#[tokio::test]
async fn un_dato_invalido_dice_su_campo_y_no_guarda_nada() {
    // Aceptación: 015-A3
    let s = servicio();
    let casos = [
        (con_telefono("987654321"), "telefono"),
        (con_telefono("+51abc654321"), "telefono"),
        (con_telefono("+1234567890123456"), "telefono"),
        (CrearContacto::default(), "identidades"),
        (
            CrearContacto {
                nombre: Some("Rosa".into()),
                ..CrearContacto::default()
            },
            "identidades",
        ),
        (
            CrearContacto {
                tipo_documento: Some("dni".into()),
                ..con_telefono("+51987654321")
            },
            "documento",
        ),
    ];
    for (datos, campo) in casos {
        match s.c.crear(&maneja(A), A, datos).await.unwrap_err() {
            ErrorContactos::DatoInvalido(d) => assert_eq!(d.campo, campo),
            otro => panic!("se esperaba un dato inválido de {campo}, llegó {otro:?}"),
        }
    }
    assert_eq!(s.almacen.contactos_de(A), 0);
}

#[tokio::test]
async fn la_lista_pagina_por_cursor_sin_repetir_ni_saltar() {
    // Aceptación: 015-A4
    let s = servicio();
    let mut ids = Vec::new();
    for n in 1..=5 {
        ids.push(crear(&s, A, con_telefono(&format!("+5198765432{n}"))).await);
    }
    crear(&s, B, con_telefono("+51900000000")).await;
    let mut vistos = Vec::new();
    let mut despues = None;
    let mut tamanos = Vec::new();
    loop {
        let p =
            s.q.listar(&solo_ve(A), A, filtro(None, despues, 2))
                .await
                .unwrap();
        tamanos.push(p.datos.len());
        vistos.extend(p.datos.iter().map(|c| c.id));
        match p.siguiente {
            Some(c) => despues = Some(c),
            None => break,
        }
    }
    assert_eq!(tamanos, vec![2, 2, 1]);
    assert_eq!(vistos, ids);
}

#[tokio::test]
async fn la_busqueda_encuentra_por_nombre_o_por_digitos_y_el_resto_es_texto() {
    // Aceptación: 015-A5
    let s = servicio();
    let rosa = crear(
        &s,
        A,
        CrearContacto {
            nombre: Some("Rosa Quispe".into()),
            ..con_telefono("+51911111111")
        },
    )
    .await;
    let luis = crear(&s, A, con_telefono("+51987654321")).await;
    let buscar = |q: &'static str| {
        let s = &s;
        async move {
            s.q.listar(&solo_ve(A), A, filtro(Some(q), None, 10))
                .await
                .unwrap()
                .datos
                .iter()
                .map(|c| c.id)
                .collect::<Vec<_>>()
        }
    };
    assert_eq!(buscar("ROSA").await, vec![rosa]);
    assert_eq!(buscar("98765").await, vec![luis]);
    assert_eq!(buscar("+51 9876").await, vec![luis]);
    assert_eq!(buscar("zzz").await, Vec::<ContactoId>::new());
    for hostil in ["%", "_", "'; DROP TABLE contactos.contactos; --", "\\"] {
        assert_eq!(buscar(hostil).await, Vec::<ContactoId>::new(), "{hostil}");
    }
    let e =
        s.q.listar(&solo_ve(A), A, filtro(Some(&"a".repeat(101)), None, 10))
            .await
            .unwrap_err();
    assert!(matches!(e, ErrorContactos::DatoInvalido(d) if d.campo == "q"));
}

#[tokio::test]
async fn ver_trae_las_identidades_y_solo_el_consentimiento_vigente_de_cada_par() {
    // Aceptación: 015-A6
    let s = servicio();
    let id = crear(&s, A, con_telefono("+51987654321")).await;
    let registrar = |f: &'static str, c: &'static str, o: bool| {
        let s = &s;
        async move {
            s.c.registrar_consentimiento(&maneja(A), A, id, consentimiento(f, c, o))
                .await
                .unwrap();
        }
    };
    registrar("promociones", "whatsapp", true).await;
    registrar("promociones", "whatsapp", false).await;
    registrar("recordatorios", "email", true).await;
    let v = s.q.ver(&solo_ve(A), A, id).await.unwrap();
    assert_eq!(v.identidades.len(), 1);
    let vigentes: Vec<_> = v
        .consentimientos
        .iter()
        .map(|k| (k.finalidad, k.canal, k.otorgado))
        .collect();
    assert_eq!(
        vigentes,
        vec![
            ("promociones", "whatsapp", false),
            ("recordatorios", "email", true)
        ]
    );
}

#[tokio::test]
async fn editar_exige_la_version_y_distingue_quitar_de_no_mandar() {
    // Aceptación: 015-A7
    let s = servicio();
    let id =
        s.c.crear(
            &maneja(A),
            A,
            CrearContacto {
                nombre: Some("Rosa Quispe".into()),
                ..con_telefono("+51987654321")
            },
        )
        .await
        .unwrap()
        .id;
    let cambio = |version: i32| EditarContacto {
        version: Version(version),
        nombre: None,
        tipo_documento: None,
        numero_documento: None,
    };
    let v =
        s.c.editar(
            &maneja(A),
            A,
            id,
            EditarContacto {
                numero_documento: Some(Some("a12345678".into())),
                tipo_documento: Some(Some("ce".into())),
                ..cambio(1)
            },
        )
        .await
        .unwrap();
    assert_eq!(
        (v.version, v.nombre.as_deref(), v.numero_documento.as_deref()),
        (Version(2), Some("Rosa Quispe"), Some("A12345678"))
    );
    // La misma versión otra vez: conflicto.
    let e =
        s.c.editar(
            &maneja(A),
            A,
            id,
            EditarContacto {
                nombre: Some(Some("Ana".into())),
                ..cambio(1)
            },
        )
        .await
        .unwrap_err();
    assert_eq!(e, ErrorContactos::ConflictoVersion);
    // `nombre: null` lo quita.
    let v =
        s.c.editar(
            &maneja(A),
            A,
            id,
            EditarContacto {
                nombre: Some(None),
                ..cambio(2)
            },
        )
        .await
        .unwrap();
    assert_eq!((v.version, v.nombre), (Version(3), None));
    // Un documento sin número es un dato inválido y un contacto ajeno, inexistente.
    let e =
        s.c.editar(
            &maneja(A),
            A,
            id,
            EditarContacto {
                tipo_documento: Some(Some("dni".into())),
                ..cambio(3)
            },
        )
        .await
        .unwrap_err();
    assert!(matches!(e, ErrorContactos::DatoInvalido(d) if d.campo == "documento"));
    let e =
        s.c.editar(
            &maneja(B),
            B,
            id,
            EditarContacto {
                nombre: Some(None),
                ..cambio(1)
            },
        )
        .await
        .unwrap_err();
    assert_eq!(e, ErrorContactos::NoExiste);
}

#[tokio::test]
async fn el_consentimiento_es_un_historial_y_el_vigente_es_el_ultimo() {
    // Aceptación: 015-A8
    let s = servicio();
    let id = crear(&s, A, con_telefono("+51987654321")).await;
    let acepta =
        s.c.registrar_consentimiento(&maneja(A), A, id, consentimiento("promociones", "whatsapp", true))
            .await
            .unwrap();
    assert!(acepta.otorgado);
    let retira =
        s.c.registrar_consentimiento(
            &maneja(A),
            A,
            id,
            consentimiento("promociones", "whatsapp", false),
        )
        .await
        .unwrap();
    assert!(!retira.otorgado);
    assert!(retira.registrado_en > acepta.registrado_en);
    assert_eq!(s.almacen.filas_de_historial(A), 2);
    let v = s.q.ver(&solo_ve(A), A, id).await.unwrap();
    assert_eq!(v.consentimientos.len(), 1);
    assert!(!v.consentimientos[0].otorgado);
    // Valores fuera de las listas y contactos ajenos.
    for (f, c, campo) in [
        ("ofertas", "whatsapp", "finalidad"),
        ("promociones", "sms", "canal"),
    ] {
        let e =
            s.c.registrar_consentimiento(&maneja(A), A, id, consentimiento(f, c, true))
                .await
                .unwrap_err();
        assert!(matches!(e, ErrorContactos::DatoInvalido(d) if d.campo == campo));
    }
    let e =
        s.c.registrar_consentimiento(&maneja(B), B, id, consentimiento("promociones", "whatsapp", true))
            .await
            .unwrap_err();
    assert_eq!(e, ErrorContactos::NoExiste);
    assert_eq!(s.almacen.filas_de_historial(A), 2);
}

#[tokio::test]
async fn quien_solo_ve_lee_y_no_escribe_y_a_quien_no_tiene_ni_ver_se_le_niega_todo() {
    // Aceptación: 015-A9
    let s = servicio();
    let id = crear(&s, A, con_telefono("+51987654321")).await;
    let ve = solo_ve(A);
    assert!(s.q.listar(&ve, A, filtro(None, None, 10)).await.is_ok());
    assert!(s.q.ver(&ve, A, id).await.is_ok());
    let sin_nada = de(A, &[Permiso::PersonasVer]);
    for actor in [&ve, &sin_nada] {
        assert_eq!(
            s.c.crear(actor, A, con_telefono("+51911111111"))
                .await
                .unwrap_err(),
            ErrorContactos::SinPermiso
        );
        let edicion = EditarContacto {
            version: Version(1),
            nombre: Some(None),
            tipo_documento: None,
            numero_documento: None,
        };
        assert_eq!(
            s.c.editar(actor, A, id, edicion).await.unwrap_err(),
            ErrorContactos::SinPermiso
        );
        assert_eq!(
            s.c.registrar_consentimiento(actor, A, id, consentimiento("promociones", "email", true))
                .await
                .unwrap_err(),
            ErrorContactos::SinPermiso
        );
    }
    assert_eq!(
        s.q.listar(&sin_nada, A, filtro(None, None, 10))
            .await
            .unwrap_err(),
        ErrorContactos::SinPermiso
    );
    assert_eq!(
        s.q.ver(&sin_nada, A, id).await.unwrap_err(),
        ErrorContactos::SinPermiso
    );
    // Solo `contactos:manejar`, sin `ver`, no lee.
    let solo_manejar = de(A, &[Permiso::ContactosManejar]);
    assert_eq!(
        s.q.ver(&solo_manejar, A, id).await.unwrap_err(),
        ErrorContactos::SinPermiso
    );
    // Nada se escribió ni se anotó por los intentos negados.
    assert_eq!(s.almacen.contactos_de(A), 1);
    assert_eq!(s.almacen.filas_de_historial(A), 0);
    assert_eq!(s.almacen.anotaciones().len(), 1);
}

#[tokio::test]
async fn el_permiso_se_decide_antes_de_mirar_los_datos() {
    // Aceptación: 015-A9
    let s = servicio();
    // Un cuerpo inválido de alguien sin permiso es 403, no 422: no se le dice nada de los datos.
    let e =
        s.c.crear(&solo_ve(A), A, CrearContacto::default())
            .await
            .unwrap_err();
    assert_eq!(e, ErrorContactos::SinPermiso);
}

#[tokio::test]
async fn lo_ajeno_no_existe_y_admin_plataforma_puede_en_cualquier_empresa() {
    // Aceptación: 015-A10
    let s = servicio();
    let id = crear(&s, A, con_telefono("+51987654321")).await;
    let de_b = maneja(B);
    assert_eq!(
        s.q.ver(&de_b, A, id).await.unwrap_err(),
        ErrorContactos::EmpresaNoExiste
    );
    assert_eq!(
        s.q.listar(&de_b, A, filtro(None, None, 10)).await.unwrap_err(),
        ErrorContactos::EmpresaNoExiste
    );
    assert_eq!(
        s.c.crear(&de_b, A, con_telefono("+51911111111"))
            .await
            .unwrap_err(),
        ErrorContactos::EmpresaNoExiste
    );
    // Un contacto de A pedido con la ruta de B es 404 aunque el actor sea de B.
    assert_eq!(s.q.ver(&de_b, B, id).await.unwrap_err(), ErrorContactos::NoExiste);
    // Una empresa que no existe, también.
    assert_eq!(
        s.q.listar(&admin_plataforma(), NO_EXISTE, filtro(None, None, 10))
            .await
            .unwrap_err(),
        ErrorContactos::EmpresaNoExiste
    );
    // Admin-plataforma puede en cualquier empresa.
    assert!(
        s.c.crear(&admin_plataforma(), B, con_telefono("+51922222222"))
            .await
            .is_ok()
    );
}

#[tokio::test]
async fn una_membresia_suspendida_se_oculta_igual_que_lo_ajeno() {
    // Aceptación: 015-A10
    let s = servicio();
    let mut actor = maneja(A);
    actor.membresias[0].activa = false;
    assert_eq!(
        s.q.listar(&actor, A, filtro(None, None, 10)).await.unwrap_err(),
        ErrorContactos::EmpresaNoExiste
    );
}

#[tokio::test]
async fn una_empresa_suspendida_solo_la_lee_admin_plataforma_y_nadie_la_cambia() {
    // Aceptación: 015-A11
    let s = servicio();
    let admin = admin_plataforma();
    assert!(
        s.q.listar(&admin, SUSPENDIDA, filtro(None, None, 10))
            .await
            .is_ok()
    );
    // Un miembro ya no ve una empresa suspendida (como en usuarios): 404, también al leer.
    assert_eq!(
        s.q.listar(&solo_ve(SUSPENDIDA), SUSPENDIDA, filtro(None, None, 10))
            .await
            .unwrap_err(),
        ErrorContactos::EmpresaNoExiste
    );
    assert_eq!(
        s.c.crear(&maneja(SUSPENDIDA), SUSPENDIDA, con_telefono("+51987654321"))
            .await
            .unwrap_err(),
        ErrorContactos::EmpresaNoExiste
    );
    // Admin-plataforma sí la ve, pero tampoco puede cambiar nada en ella.
    let e =
        s.c.crear(&admin, SUSPENDIDA, con_telefono("+51987654321"))
            .await
            .unwrap_err();
    assert_eq!(e, ErrorContactos::EmpresaSuspendida);
    assert_eq!(s.almacen.contactos_de(SUSPENDIDA), 0);
}

#[tokio::test]
async fn cada_cambio_anota_quien_lo_hizo() {
    // Aceptación: 015-A20
    let s = servicio();
    let id = crear(&s, A, con_telefono("+51987654321")).await;
    s.c.editar(
        &maneja(A),
        A,
        id,
        EditarContacto {
            version: Version(1),
            nombre: Some(Some("Rosa Quispe".into())),
            tipo_documento: None,
            numero_documento: None,
        },
    )
    .await
    .unwrap();
    s.c.registrar_consentimiento(&maneja(A), A, id, consentimiento("promociones", "email", true))
        .await
        .unwrap();
    s.c.buscar_o_crear_por_telefono(A, "+51911111111").await.unwrap();
    assert_eq!(
        s.almacen.anotaciones(),
        vec![
            ("crear", ActorTipo::Equipo, Some(PERSONA)),
            ("editar", ActorTipo::Equipo, Some(PERSONA)),
            ("registrar_consentimiento", ActorTipo::Equipo, Some(PERSONA)),
            ("crear", ActorTipo::Sistema, None),
        ]
    );
}

#[tokio::test]
async fn buscar_o_crear_por_telefono_es_idempotente_y_normaliza() {
    // Aceptación: 015-A16
    let s = servicio();
    let primero =
        s.c.buscar_o_crear_por_telefono(A, "+51 987 654 321")
            .await
            .unwrap();
    assert!(primero.creado);
    assert_eq!(primero.contacto.telefono.as_deref(), Some("+51987654321"));
    assert_eq!(primero.contacto.nombre, None);
    let otra_vez = s.c.buscar_o_crear_por_telefono(A, "+51987654321").await.unwrap();
    assert!(!otra_vez.creado);
    assert_eq!(otra_vez.contacto.id, primero.contacto.id);
    assert_eq!(s.almacen.contactos_de(A), 1);
    // También encuentra uno creado por la API HTTP.
    let id = crear(&s, A, con_telefono("+51955555555")).await;
    assert_eq!(
        s.c.buscar_o_crear_por_telefono(A, "+51955555555")
            .await
            .unwrap()
            .contacto
            .id,
        id
    );
    // En otra empresa es otro contacto.
    let en_b = s.c.buscar_o_crear_por_telefono(B, "+51987654321").await.unwrap();
    assert!(en_b.creado);
    assert_ne!(en_b.contacto.id, primero.contacto.id);
}

#[tokio::test]
async fn buscar_o_crear_rechaza_un_telefono_malo_y_una_empresa_que_no_sirve() {
    // Aceptación: 015-A16
    let s = servicio();
    assert_eq!(
        s.c.buscar_o_crear_por_telefono(A, "987654321").await.unwrap_err(),
        ErrorBuscarOCrear::TelefonoInvalido
    );
    assert_eq!(
        s.c.buscar_o_crear_por_telefono(SUSPENDIDA, "+51987654321")
            .await
            .unwrap_err(),
        ErrorBuscarOCrear::EmpresaSuspendida
    );
    assert_eq!(
        s.c.buscar_o_crear_por_telefono(NO_EXISTE, "+51987654321")
            .await
            .unwrap_err(),
        ErrorBuscarOCrear::EmpresaNoExiste
    );
    assert_eq!(s.almacen.contactos_de(A) + s.almacen.contactos_de(SUSPENDIDA), 0);
}

#[tokio::test]
async fn el_resumen_de_un_contacto_de_otra_empresa_no_existe() {
    // Aceptación: 015-A17
    let s = servicio();
    let id =
        s.c.crear(
            &maneja(A),
            A,
            CrearContacto {
                nombre: Some("Rosa Quispe".into()),
                correo: Some("rosa@renaser.pe".into()),
                whatsapp_id: Some("51987654321".into()),
                ..con_telefono("+51987654321")
            },
        )
        .await
        .unwrap()
        .id;
    let r = s.q.resumen(A, id).await.unwrap().unwrap();
    assert_eq!(r.id, id);
    assert_eq!(r.nombre.as_deref(), Some("Rosa Quispe"));
    assert_eq!(r.telefono.as_deref(), Some("+51987654321"));
    assert_eq!(r.correo.as_deref(), Some("rosa@renaser.pe"));
    assert_eq!(r.whatsapp_id.as_deref(), Some("51987654321"));
    assert_eq!(s.q.resumen(B, id).await.unwrap(), None);
    assert_eq!(
        s.q.resumen(A, ContactoId::desde(Uuid::from_u128(999)))
            .await
            .unwrap(),
        None
    );
}
