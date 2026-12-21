//! Pruebas de los casos de uso de contactos con dobles en memoria. Cada regla con su camino que debe fallar. Los ids
//! `015-A#` son los escenarios de la spec 015.
// En los ayudantes de prueba, un unwrap que falla es la prueba que falla.
#![allow(clippy::unwrap_used)]

mod comun;

use comun::{Almacen, Empresas};
use contactos_api::{
    AceptacionDeLanding, BuscarOCrearContacto, ConsultaContactos, ErrorAceptacion, ErrorBuscarOCrear,
    ErrorResumenes, MAX_RESUMENES, RegistrarAceptacionDeLanding,
};
use contactos_application::ports::outbound::EstadoEmpresa;
use contactos_application::{
    AgregarIdentidad, ComandosContactos, ConsultasContactos, CrearContacto, EditarContacto, ErrorContactos,
    FiltroContactos, RegistrarConsentimiento, ServicioComandosContactos, ServicioConsultasContactos,
};
use kernel::{
    Actor, ActorTipo, CanalConsentimiento, CoberturaConsentimiento, ContactoId, EmpresaId,
    FinalidadConsentimiento, Limite, Membresia, Permiso, UsuarioId, Version,
};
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
            marcas: None,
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

fn agregar(version: i32, tipo: &str, valor: &str) -> AgregarIdentidad {
    AgregarIdentidad {
        version: Version(version),
        tipo: tipo.into(),
        valor: valor.into(),
    }
}

/// Los (tipo, valor, principal) de las identidades de un contacto, en el orden en que salen.
fn identidades(v: &contactos_application::ContactoVista) -> Vec<(&'static str, String, bool)> {
    v.identidades
        .iter()
        .map(|i| (i.tipo, i.valor.clone(), i.es_principal))
        .collect()
}

#[tokio::test]
async fn agregar_una_identidad_sube_la_version_y_solo_la_primera_de_su_tipo_es_principal() {
    // Aceptación: 015-A22
    let s = servicio();
    let id = crear(&s, A, con_telefono("+51987654321")).await;
    let v =
        s.c.agregar_identidad(&maneja(A), A, id, agregar(1, "telefono", "+51 911 111 111"))
            .await
            .unwrap();
    assert_eq!(v.version, Version(2));
    assert_eq!(
        identidades(&v),
        vec![
            ("telefono", "+51987654321".into(), true),
            ("telefono", "+51911111111".into(), false)
        ]
    );
    // Un correo que no tenía queda como su principal; el id de WhatsApp, igual.
    s.c.agregar_identidad(&maneja(A), A, id, agregar(2, "email", "Rosa@Renaser.pe"))
        .await
        .unwrap();
    let v =
        s.c.agregar_identidad(&maneja(A), A, id, agregar(3, "whatsapp_id", "wa-1"))
            .await
            .unwrap();
    assert_eq!(v.version, Version(4));
    let principales: Vec<_> = v
        .identidades
        .iter()
        .filter(|i| i.es_principal)
        .map(|i| i.tipo)
        .collect();
    assert_eq!(principales, vec!["email", "telefono", "whatsapp_id"]);
    assert!(identidades(&v).contains(&("email", "rosa@renaser.pe".into(), true)));
}

#[tokio::test]
async fn un_valor_repetido_al_agregar_es_un_error_y_no_cambia_nada() {
    // Aceptación: 015-A23
    let s = servicio();
    let a = crear(&s, A, con_telefono("+51987654321")).await;
    let b = crear(&s, A, con_telefono("+51911111111")).await;
    // El de otro contacto de la empresa y el del mismo contacto.
    for (contacto, valor) in [(a, "+51911111111"), (a, "+51 987 654 321")] {
        let e =
            s.c.agregar_identidad(&maneja(A), A, contacto, agregar(1, "telefono", valor))
                .await
                .unwrap_err();
        assert_eq!(e, ErrorContactos::IdentidadRepetida, "{valor}");
    }
    assert_eq!(s.q.ver(&solo_ve(A), A, a).await.unwrap().version, Version(1));
    // En otra empresa, el mismo valor es otro contacto: se puede.
    let en_b = crear(&s, B, con_telefono("+51955555555")).await;
    assert!(
        s.c.agregar_identidad(&maneja(B), B, en_b, agregar(1, "telefono", "+51911111111"))
            .await
            .is_ok()
    );
    let _ = b;
}

#[tokio::test]
async fn agregar_identidad_dice_su_campo_si_el_dato_es_malo_y_exige_la_version() {
    // Aceptación: 015-A22
    let s = servicio();
    let id = crear(&s, A, con_telefono("+51987654321")).await;
    for (tipo, valor, campo) in [
        ("telefono", "987654321", "valor"),
        ("email", "sin-arroba", "valor"),
        ("whatsapp_id", "con espacio", "valor"),
        ("correo", "a@b.pe", "tipo"),
    ] {
        match s
            .c
            .agregar_identidad(&maneja(A), A, id, agregar(1, tipo, valor))
            .await
            .unwrap_err()
        {
            ErrorContactos::DatoInvalido(d) => assert_eq!(d.campo, campo, "{tipo} {valor}"),
            otro => panic!("se esperaba un dato inválido, llegó {otro:?}"),
        }
    }
    let e =
        s.c.agregar_identidad(&maneja(A), A, id, agregar(7, "telefono", "+51911111111"))
            .await
            .unwrap_err();
    assert_eq!(e, ErrorContactos::ConflictoVersion);
    let e =
        s.c.agregar_identidad(&maneja(B), B, id, agregar(1, "telefono", "+51911111111"))
            .await
            .unwrap_err();
    assert_eq!(e, ErrorContactos::NoExiste);
}

#[tokio::test]
async fn quitar_la_principal_promueve_la_mas_antigua_y_nunca_se_queda_sin_identidades() {
    // Aceptación: 015-A24
    let s = servicio();
    let id = crear(&s, A, con_telefono("+51987654321")).await;
    s.c.agregar_identidad(&maneja(A), A, id, agregar(1, "telefono", "+51911111111"))
        .await
        .unwrap();
    s.c.agregar_identidad(&maneja(A), A, id, agregar(2, "telefono", "+51922222222"))
        .await
        .unwrap();
    let v = s.q.ver(&solo_ve(A), A, id).await.unwrap();
    let principal = v.identidades[0].id;
    // Se quita la principal: pasa a serlo la más antigua de las otras (+51911111111).
    let v =
        s.c.quitar_identidad(&maneja(A), A, id, principal, Version(3))
            .await
            .unwrap();
    assert_eq!(v.version, Version(4));
    assert_eq!(
        identidades(&v),
        vec![
            ("telefono", "+51911111111".into(), true),
            ("telefono", "+51922222222".into(), false)
        ]
    );
    // Una versión vieja es conflicto; un id ajeno, que no existe.
    let (segunda, ultima) = (v.identidades[1].id, v.identidades[0].id);
    assert_eq!(
        s.c.quitar_identidad(&maneja(A), A, id, segunda, Version(3))
            .await
            .unwrap_err(),
        ErrorContactos::ConflictoVersion
    );
    assert_eq!(
        s.c.quitar_identidad(&maneja(A), A, id, principal, Version(4))
            .await
            .unwrap_err(),
        ErrorContactos::IdentidadNoExiste
    );
    // Quitar la otra deja una sola, y esa última no se quita (y no sube la versión).
    let v =
        s.c.quitar_identidad(&maneja(A), A, id, segunda, Version(4))
            .await
            .unwrap();
    assert_eq!((v.identidades.len(), v.version), (1, Version(5)));
    assert_eq!(
        s.c.quitar_identidad(&maneja(A), A, id, ultima, Version(5))
            .await
            .unwrap_err(),
        ErrorContactos::UltimaIdentidad
    );
    assert_eq!(s.q.ver(&solo_ve(A), A, id).await.unwrap().version, Version(5));
    // Quitar la principal de un tipo sin otras de ese tipo no promueve nada de otro tipo.
    let v =
        s.c.agregar_identidad(&maneja(A), A, id, agregar(5, "email", "a@renaser.pe"))
            .await
            .unwrap();
    let telefono = v.identidades.iter().find(|i| i.tipo == "telefono").unwrap().id;
    let v =
        s.c.quitar_identidad(&maneja(A), A, id, telefono, Version(6))
            .await
            .unwrap();
    assert_eq!(identidades(&v), vec![("email", "a@renaser.pe".into(), true)]);
}

#[tokio::test]
async fn las_identidades_piden_contactos_manejar_y_cada_cambio_anota_quien_lo_hizo() {
    // Aceptación: 015-A22 y 015-A20
    let s = servicio();
    let id = crear(&s, A, con_telefono("+51987654321")).await;
    let v = s.q.ver(&solo_ve(A), A, id).await.unwrap();
    let primera = v.identidades[0].id;
    // Quien solo ve no puede, y a quien no ve la empresa se le oculta.
    assert_eq!(
        s.c.agregar_identidad(&solo_ve(A), A, id, agregar(1, "telefono", "+51911111111"))
            .await
            .unwrap_err(),
        ErrorContactos::SinPermiso
    );
    assert_eq!(
        s.c.quitar_identidad(&solo_ve(A), A, id, primera, Version(1))
            .await
            .unwrap_err(),
        ErrorContactos::SinPermiso
    );
    assert_eq!(
        s.c.agregar_identidad(&maneja(B), A, id, agregar(1, "telefono", "+51911111111"))
            .await
            .unwrap_err(),
        ErrorContactos::EmpresaNoExiste
    );
    assert_eq!(
        s.c.agregar_identidad(
            &maneja(SUSPENDIDA),
            SUSPENDIDA,
            id,
            agregar(1, "telefono", "+51911111111")
        )
        .await
        .unwrap_err(),
        ErrorContactos::EmpresaNoExiste
    );
    // Un cuerpo malo de quien no tiene permiso es 403, no 422.
    assert_eq!(
        s.c.agregar_identidad(&solo_ve(A), A, id, agregar(1, "telefono", "mal"))
            .await
            .unwrap_err(),
        ErrorContactos::SinPermiso
    );
    assert_eq!(s.almacen.anotaciones().len(), 1);
    s.c.agregar_identidad(&maneja(A), A, id, agregar(1, "telefono", "+51911111111"))
        .await
        .unwrap();
    s.c.quitar_identidad(&maneja(A), A, id, primera, Version(2))
        .await
        .unwrap();
    assert_eq!(
        s.almacen.anotaciones(),
        vec![
            ("crear", ActorTipo::Equipo, Some(PERSONA)),
            ("agregar_identidad", ActorTipo::Equipo, Some(PERSONA)),
            ("quitar_identidad", ActorTipo::Equipo, Some(PERSONA)),
        ]
    );
}

#[tokio::test]
async fn los_resumenes_por_lotes_traen_solo_los_de_la_empresa_sin_repetir_y_con_tope() {
    // Aceptación: 015-A27
    let s = servicio();
    let uno = crear(&s, A, con_telefono("+51911111111")).await;
    let dos =
        s.c.crear(
            &maneja(A),
            A,
            CrearContacto {
                nombre: Some("Rosa Quispe".into()),
                correo: Some("rosa@renaser.pe".into()),
                ..con_telefono("+51922222222")
            },
        )
        .await
        .unwrap()
        .id;
    let ajeno = crear(&s, B, con_telefono("+51933333333")).await;
    let no_existe = ContactoId::desde(Uuid::from_u128(999));
    let r =
        s.q.resumenes(A, &[dos, ajeno, no_existe, uno, dos])
            .await
            .unwrap();
    let ids: Vec<ContactoId> = r.iter().map(|x| x.id).collect();
    assert_eq!(
        ids,
        vec![uno, dos],
        "solo los de la empresa, por id y sin repetir"
    );
    assert_eq!(r[1].nombre.as_deref(), Some("Rosa Quispe"));
    assert_eq!(r[1].telefono.as_deref(), Some("+51922222222"));
    assert_eq!(r[1].correo.as_deref(), Some("rosa@renaser.pe"));
    // Una lista vacía no es un error; más del tope sí, y justo el tope pasa.
    assert_eq!(s.q.resumenes(A, &[]).await.unwrap(), vec![]);
    let tope: Vec<ContactoId> = (0..MAX_RESUMENES as u128)
        .map(|n| ContactoId::desde(Uuid::from_u128(n + 1000)))
        .collect();
    assert!(s.q.resumenes(A, &tope).await.is_ok());
    let pasado: Vec<ContactoId> = (0..=MAX_RESUMENES as u128)
        .map(|n| ContactoId::desde(Uuid::from_u128(n + 1000)))
        .collect();
    assert_eq!(
        s.q.resumenes(A, &pasado).await.unwrap_err(),
        ErrorResumenes::Demasiados
    );
}

fn aceptacion(nombre: Option<&str>, correo: Option<&str>) -> AceptacionDeLanding {
    AceptacionDeLanding {
        nombre: nombre.map(Into::into),
        correo: correo.map(Into::into),
        version: "2026-11-v1".into(),
        texto: "Autorizo a RENASER a escribirme por WhatsApp.".into(),
        ip: Some("203.0.113.9".parse().unwrap()),
        cubre: vec![WHATSAPP],
        contacto_esperado: None,
    }
}

/// Lo que cubre la mayoría de las aceptaciones de estas pruebas: promociones por WhatsApp.
const WHATSAPP: CoberturaConsentimiento = CoberturaConsentimiento {
    finalidad: FinalidadConsentimiento::Promociones,
    canal: CanalConsentimiento::Whatsapp,
};
const CORREO: CoberturaConsentimiento = CoberturaConsentimiento {
    finalidad: FinalidadConsentimiento::Promociones,
    canal: CanalConsentimiento::Email,
};

#[tokio::test]
async fn la_aceptacion_de_landing_suma_el_consentimiento_el_nombre_y_el_correo() {
    // Aceptación: 027-A1
    let s = servicio();
    let id = crear(&s, A, con_telefono("+51987654321")).await;
    let devuelto =
        s.c.registrar_aceptacion_de_landing(
            A,
            "+51987654321",
            aceptacion(Some("Ana  Pérez"), Some("ANA@correo.com")),
        )
        .await
        .unwrap();
    assert_eq!(devuelto, id, "devuelve el contacto que ya tenía ese teléfono");
    assert_eq!(s.almacen.filas_de_historial(A), 1);
    let ficha = s.q.ver(&maneja(A), A, id).await.unwrap();
    assert_eq!(ficha.nombre.as_deref(), Some("Ana Pérez"));
    assert!(
        ficha
            .identidades
            .iter()
            .any(|i| i.tipo == "email" && i.valor == "ana@correo.com")
    );
    let k = &ficha.consentimientos[0];
    assert_eq!(
        (k.finalidad, k.canal, k.otorgado, k.fuente.as_str()),
        ("promociones", "whatsapp", true, "landing")
    );
    let notas = s.almacen.anotaciones();
    assert_eq!(
        notas.last().unwrap(),
        &("aceptar_desde_landing", ActorTipo::Sistema, None)
    );
}

#[tokio::test]
async fn un_telefono_nuevo_crea_el_contacto_con_su_aceptacion_en_una_operacion() {
    // Aceptación: 027-A15
    let s = servicio();
    let id =
        s.c.registrar_aceptacion_de_landing(A, "+51955550000", aceptacion(Some("Rosa Díaz"), None))
            .await
            .unwrap();
    assert_eq!(
        (s.almacen.contactos_de(A), s.almacen.filas_de_historial(A)),
        (1, 1)
    );
    let ficha = s.q.ver(&maneja(A), A, id).await.unwrap();
    assert_eq!(ficha.nombre.as_deref(), Some("Rosa Díaz"));
    // Otra empresa con el mismo teléfono es otro contacto.
    let otro =
        s.c.registrar_aceptacion_de_landing(B, "+51955550000", aceptacion(None, None))
            .await
            .unwrap();
    assert_ne!(otro, id);
    assert_eq!(s.almacen.contactos_de(A), 1, "lo de A no se tocó");
}

#[tokio::test]
async fn con_contacto_esperado_otro_telefono_no_deja_nada_ni_el_contacto_nuevo() {
    // Aceptación: 027-A18
    // Seguridad: completar el lead de un contacto con el teléfono de otro no suma consentimiento ni crea contactos.
    let s = servicio();
    let id = crear(&s, A, con_telefono("+51987654321")).await;
    let esperado = |telefono: &'static str| {
        s.c.registrar_aceptacion_de_landing(
            A,
            telefono,
            AceptacionDeLanding {
                contacto_esperado: Some(id),
                ..aceptacion(Some("Ana"), None)
            },
        )
    };
    assert_eq!(esperado("+51987654321").await.unwrap(), id);
    let (contactos, filas) = (s.almacen.contactos_de(A), s.almacen.filas_de_historial(A));
    assert_eq!(
        esperado("+51922222222").await.unwrap_err(),
        ErrorAceptacion::ContactoDistinto
    );
    assert_eq!(
        (s.almacen.contactos_de(A), s.almacen.filas_de_historial(A)),
        (contactos, filas)
    );
}

#[tokio::test]
async fn la_aceptacion_guarda_una_fila_por_cobertura_y_las_repetidas_una_sola_vez() {
    // Aceptación: 027-A14
    let s = servicio();
    let id = crear(&s, A, con_telefono("+51987654321")).await;
    s.c.registrar_aceptacion_de_landing(
        A,
        "+51987654321",
        AceptacionDeLanding {
            cubre: vec![WHATSAPP, CORREO, WHATSAPP],
            ..aceptacion(None, None)
        },
    )
    .await
    .unwrap();
    assert_eq!(
        s.almacen.filas_de_historial(A),
        2,
        "una por cobertura, sin repetir"
    );
    let vigentes: Vec<(&str, &str, bool)> =
        s.q.ver(&maneja(A), A, id)
            .await
            .unwrap()
            .consentimientos
            .iter()
            .map(|k| (k.finalidad, k.canal, k.otorgado))
            .collect();
    assert!(vigentes.contains(&("promociones", "whatsapp", true)));
    assert!(vigentes.contains(&("promociones", "email", true)));
}

#[tokio::test]
async fn quien_se_dio_de_baja_y_vuelve_a_aceptar_por_la_landing_queda_aceptado_con_una_fila_nueva() {
    // Aceptación: 027-A3
    // Seguridad: la baja anterior queda en el historial, intacta: la aceptación nueva es una fila más, nunca una corrección.
    let s = servicio();
    let id = crear(&s, A, con_telefono("+51987654321")).await;
    s.c.registrar_consentimiento(
        &maneja(A),
        A,
        id,
        consentimiento("promociones", "whatsapp", false),
    )
    .await
    .unwrap();
    let antes = s.almacen.filas_de_historial(A);
    s.c.registrar_aceptacion_de_landing(A, "+51987654321", aceptacion(Some("Ana"), None))
        .await
        .unwrap();
    assert_eq!(s.almacen.filas_de_historial(A), antes + 1);
    let ficha = s.q.ver(&maneja(A), A, id).await.unwrap();
    let k = &ficha.consentimientos[0];
    assert_eq!(
        (k.finalidad, k.canal, k.otorgado, k.fuente.as_str()),
        ("promociones", "whatsapp", true, "landing"),
        "lo vigente es la aceptación"
    );
}

#[tokio::test]
async fn la_aceptacion_no_pisa_el_nombre_y_un_correo_ajeno_se_ignora_sin_error() {
    // Aceptación: 027-A9
    let s = servicio();
    let con_nombre = crear(
        &s,
        A,
        CrearContacto {
            nombre: Some("Beto Ruiz".into()),
            telefono: Some("+51987654321".into()),
            correo: Some("beto@correo.com".into()),
            ..CrearContacto::default()
        },
    )
    .await;
    let otro = crear(&s, A, con_telefono("+51911111111")).await;
    // El nombre que ya había no se pisa.
    s.c.registrar_aceptacion_de_landing(A, "+51987654321", aceptacion(Some("Otro Nombre"), None))
        .await
        .unwrap();
    assert_eq!(
        s.q.ver(&maneja(A), A, con_nombre)
            .await
            .unwrap()
            .nombre
            .as_deref(),
        Some("Beto Ruiz")
    );
    // Un correo que es de otro contacto de la empresa se ignora: sin error y sin revelar de quién es.
    s.c.registrar_aceptacion_de_landing(
        A,
        "+51911111111",
        aceptacion(Some("Cami"), Some("beto@correo.com")),
    )
    .await
    .unwrap();
    let ficha = s.q.ver(&maneja(A), A, otro).await.unwrap();
    assert!(ficha.identidades.iter().all(|i| i.tipo != "email"));
    assert_eq!(ficha.nombre.as_deref(), Some("Cami"));
}

#[tokio::test]
async fn la_aceptacion_rechaza_datos_malos_telefonos_malos_y_empresas_que_no_sirven() {
    // Aceptación: 027-A7
    // Seguridad: nada se guarda con datos hostiles ni cruzando empresas.
    let s = servicio();
    crear(&s, A, con_telefono("+51987654321")).await;
    let casos = [
        (aceptacion(Some("A"), None), "nombre"),
        (aceptacion(None, Some("sin-arroba")), "correo"),
        (
            AceptacionDeLanding {
                version: String::new(),
                ..aceptacion(None, None)
            },
            "version",
        ),
        (
            AceptacionDeLanding {
                texto: "x\u{0}y".into(),
                ..aceptacion(None, None)
            },
            "texto",
        ),
        (
            AceptacionDeLanding {
                texto: "x".repeat(2_001),
                ..aceptacion(None, None)
            },
            "texto",
        ),
        (
            AceptacionDeLanding {
                cubre: vec![],
                ..aceptacion(None, None)
            },
            "cubre",
        ),
    ];
    for (a, campo) in casos {
        assert_eq!(
            s.c.registrar_aceptacion_de_landing(A, "+51987654321", a)
                .await
                .unwrap_err(),
            ErrorAceptacion::DatoInvalido { campo },
            "{campo}"
        );
    }
    assert_eq!(s.almacen.filas_de_historial(A), 0);
    // Un teléfono que no es E.164 no deja nada, ni el contacto.
    let contactos = s.almacen.contactos_de(A);
    assert_eq!(
        s.c.registrar_aceptacion_de_landing(A, "987654321", aceptacion(None, None))
            .await
            .unwrap_err(),
        ErrorAceptacion::TelefonoInvalido
    );
    assert_eq!(s.almacen.contactos_de(A), contactos);
    assert_eq!(
        s.c.registrar_aceptacion_de_landing(SUSPENDIDA, "+51987654321", aceptacion(None, None))
            .await
            .unwrap_err(),
        ErrorAceptacion::EmpresaSuspendida
    );
    assert_eq!(
        s.c.registrar_aceptacion_de_landing(NO_EXISTE, "+51987654321", aceptacion(None, None))
            .await
            .unwrap_err(),
        ErrorAceptacion::EmpresaNoExiste
    );
    assert_eq!(
        s.almacen.filas_de_historial(B) + s.almacen.filas_de_historial(SUSPENDIDA),
        0
    );
}
