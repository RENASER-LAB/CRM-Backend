//! Pruebas de los casos de uso de usuarios con dobles en memoria. Cada regla con su camino que debe fallar.
// En los ayudantes de prueba, un unwrap que falla es la prueba que falla.
#![allow(clippy::unwrap_used)]

mod comun;

use comun::{Almacen, Empresas};
use kernel::{
    Actor, Autor, EmpresaId, Limite, Membresia, Permiso, ROL_ADMINISTRADOR, RolId, UsuarioId, Version,
};
use usuarios_api::{AsegurarRolesBase, ConsultaPersonas, RolesDeEmpresa};
use usuarios_application::ports::outbound::EstadoEmpresa;
use usuarios_application::{
    AgregarPersona, CambiarPermisos, CambiarRol, ComandosUsuarios, ConsultasUsuarios, ErrorUsuarios,
    FiltroMiembros, ServicioComandosUsuarios, ServicioConsultasUsuarios,
};
use usuarios_domain::permisos_iniciales;
use uuid::Uuid;

const A: EmpresaId = EmpresaId::desde(Uuid::from_u128(0xa));
const B: EmpresaId = EmpresaId::desde(Uuid::from_u128(0xb));
const SUSPENDIDA: EmpresaId = EmpresaId::desde(Uuid::from_u128(0xc));
const NO_EXISTE: EmpresaId = EmpresaId::desde(Uuid::from_u128(0xd));
/// Existe pero nadie le pidió sus roles base todavía.
const NUEVA: EmpresaId = EmpresaId::desde(Uuid::from_u128(0xe));

/// Los dos lados sobre el mismo almacén y las mismas empresas en memoria: `c` cambia datos (comandos) y `q` solo lee
/// (consultas, que además dan la API pública `ConsultaPersonas`).
struct Servicio {
    /// El almacén que comparten los dos lados, para ver lo que se anotó en la auditoría.
    almacen: Almacen,
    c: ServicioComandosUsuarios<Almacen, Empresas>,
    q: ServicioConsultasUsuarios<Almacen, Empresas>,
}

fn admin() -> Actor {
    Actor {
        usuario: None,
        admin_plataforma: true,
        membresias: vec![],
    }
}

fn de(empresa: EmpresaId, rol: &str) -> Actor {
    Actor {
        usuario: None,
        admin_plataforma: false,
        membresias: vec![Membresia {
            empresa,
            rol: rol.into(),
            permisos: permisos_iniciales(rol),
            marcas: None,
            activa: true,
        }],
    }
}

/// Los servicios con las empresas A, B y la suspendida ya creadas y con sus roles base, como las deja el comando de crear
/// una empresa (`apps/api` pide `asegurar_roles_base` al crearla).
async fn servicio() -> Servicio {
    let empresas = Empresas::con(&[
        (A, EstadoEmpresa::Activa),
        (B, EstadoEmpresa::Activa),
        (SUSPENDIDA, EstadoEmpresa::Suspendida),
        (NUEVA, EstadoEmpresa::Activa),
    ]);
    let almacen = Almacen::default();
    let s = Servicio {
        almacen: almacen.clone(),
        c: ServicioComandosUsuarios::nuevo(almacen.clone(), empresas.clone()),
        q: ServicioConsultasUsuarios::nuevo(almacen, empresas),
    };
    for empresa in [A, B, SUSPENDIDA] {
        s.c.asegurar_roles_base(empresa).await.unwrap();
    }
    s
}

async fn rol(s: &Servicio, empresa: EmpresaId, nombre: &str) -> RolId {
    s.q.roles(&admin(), empresa)
        .await
        .unwrap()
        .into_iter()
        .find(|r| r.nombre == nombre)
        .unwrap()
        .id
}

fn persona(correo: &str, rol_id: RolId) -> AgregarPersona {
    AgregarPersona {
        correo: correo.into(),
        nombre: "Rosa Quispe".into(),
        rol_id,
    }
}

// Aceptación: 001-R2
#[tokio::test]
async fn toda_empresa_creada_tiene_sus_5_roles_base_y_pedirlos_otra_vez_no_los_repite() {
    let s = servicio().await;
    let antes = s.q.roles(&admin(), A).await.unwrap();
    s.c.asegurar_roles_base(A).await.unwrap();
    s.c.asegurar_roles_base(A).await.unwrap();
    let despues = s.q.roles(&admin(), A).await.unwrap();
    assert_eq!(despues.len(), 5);
    assert_eq!(antes, despues, "repetir no cambia ni los ids ni la cantidad");
    assert!(despues.iter().all(|r| r.es_sistema));
}

#[tokio::test]
async fn pedir_los_roles_solo_lee_no_crea_los_base() {
    let s = servicio().await;
    let otra = NUEVA;
    assert!(s.q.roles(&admin(), otra).await.unwrap().is_empty());
    assert!(s.q.roles(&admin(), otra).await.unwrap().is_empty());
    s.c.asegurar_roles_base(otra).await.unwrap();
    assert_eq!(s.q.roles(&admin(), otra).await.unwrap().len(), 5);
}

// Aceptación: 001-R7
#[tokio::test]
async fn agrega_una_persona_activa_con_su_rol_y_correo_normalizado() {
    let s = servicio().await;
    let gerencia = rol(&s, A, "Gerencia").await;
    let m =
        s.c.agregar(&admin(), A, persona("Rosa@Renaser.PE", gerencia))
            .await
            .unwrap();
    assert_eq!(
        (m.correo.as_str(), m.rol.nombre.as_str(), m.estado),
        ("rosa@renaser.pe", "Gerencia", "activa")
    );
}

// Aceptación: 001-R7, 001-R8
#[tokio::test]
async fn la_misma_persona_es_una_sola_en_dos_empresas_pero_no_dos_veces_en_una() {
    let s = servicio().await;
    let en_a =
        s.c.agregar(
            &admin(),
            A,
            persona("rosa@renaser.pe", rol(&s, A, "Marketing").await),
        )
        .await
        .unwrap();
    let en_b =
        s.c.agregar(
            &admin(),
            B,
            persona("rosa@renaser.pe", rol(&s, B, "Marketing").await),
        )
        .await
        .unwrap();
    assert_eq!(en_a.usuario_id, en_b.usuario_id);
    let repetida =
        s.c.agregar(
            &admin(),
            A,
            persona("rosa@renaser.pe", rol(&s, A, "Marketing").await),
        )
        .await;
    assert_eq!(repetida, Err(ErrorUsuarios::YaEsMiembro));
}

// Seguridad: un rol de otra empresa no se puede usar.
#[tokio::test]
async fn un_rol_de_otra_empresa_no_sirve() {
    let s = servicio().await;
    let rol_de_b = rol(&s, B, "Gerencia").await;
    assert_eq!(
        s.c.agregar(&admin(), A, persona("rosa@renaser.pe", rol_de_b))
            .await,
        Err(ErrorUsuarios::RolNoExiste)
    );
}

#[tokio::test]
async fn empresa_suspendida_no_acepta_cambios_y_la_inexistente_es_404() {
    let s = servicio().await;
    let r = rol(&s, SUSPENDIDA, "Gerencia").await;
    assert_eq!(
        s.c.agregar(&admin(), SUSPENDIDA, persona("rosa@renaser.pe", r))
            .await,
        Err(ErrorUsuarios::EmpresaSuspendida)
    );
    assert_eq!(
        s.q.roles(&admin(), NO_EXISTE).await,
        Err(ErrorUsuarios::EmpresaNoExiste)
    );
}

// Aceptación: 001-R12
// Seguridad: una empresa no ve a las personas de otra.
#[tokio::test]
async fn una_empresa_no_ve_a_las_personas_de_otra() {
    let s = servicio().await;
    let m =
        s.c.agregar(
            &admin(),
            A,
            persona("rosa@renaser.pe", rol(&s, A, "Gerencia").await),
        )
        .await
        .unwrap();
    assert_eq!(
        s.q.ver(&admin(), B, m.usuario_id).await,
        Err(ErrorUsuarios::NoExiste)
    );
    let filtro = FiltroMiembros {
        estado: None,
        rol_id: None,
        despues: None,
        limite: Limite::desde(None),
    };
    assert!(s.q.listar(&admin(), B, filtro).await.unwrap().datos.is_empty());
}

// Aceptación: 001-R10
#[tokio::test]
async fn cambiar_rol_exige_la_version() {
    let s = servicio().await;
    let m =
        s.c.agregar(
            &admin(),
            A,
            persona("rosa@renaser.pe", rol(&s, A, "Marketing").await),
        )
        .await
        .unwrap();
    let atencion = rol(&s, A, "Atención al cliente").await;
    let cambio = |v| CambiarRol {
        version: Version(v),
        rol_id: atencion,
    };
    let nuevo =
        s.c.cambiar_rol(&admin(), A, m.usuario_id, cambio(1))
            .await
            .unwrap();
    assert_eq!(
        (nuevo.rol.nombre.as_str(), nuevo.version),
        ("Atención al cliente", Version(2))
    );
    assert_eq!(
        s.c.cambiar_rol(&admin(), A, m.usuario_id, cambio(1)).await,
        Err(ErrorUsuarios::ConflictoVersion)
    );
}

// Aceptación: 001-R11
#[tokio::test]
async fn suspender_dos_veces_no_cambia_nada_la_segunda() {
    let s = servicio().await;
    let m =
        s.c.agregar(
            &admin(),
            A,
            persona("rosa@renaser.pe", rol(&s, A, "Gerencia").await),
        )
        .await
        .unwrap();
    let una = s.c.suspender(&admin(), A, m.usuario_id).await.unwrap();
    let dos = s.c.suspender(&admin(), A, m.usuario_id).await.unwrap();
    assert_eq!(
        (una.estado, una.version, dos.version),
        ("suspendida", Version(2), Version(2))
    );
    assert_eq!(
        s.c.activar(&admin(), A, m.usuario_id).await.unwrap().estado,
        "activa"
    );
}

// Aceptación: 001-R9
#[tokio::test]
async fn lista_por_paginas_filtra_por_rol_y_rechaza_estado_desconocido() {
    let s = servicio().await;
    let mk = rol(&s, A, "Marketing").await;
    for c in ["a@renaser.pe", "b@renaser.pe", "c@renaser.pe"] {
        s.c.agregar(&admin(), A, persona(c, mk)).await.unwrap();
    }
    let f = |despues, rol_id| FiltroMiembros {
        estado: None,
        rol_id,
        despues,
        limite: Limite::desde(Some(2)),
    };
    let p1 = s.q.listar(&admin(), A, f(None, Some(mk))).await.unwrap();
    let p2 = s.q.listar(&admin(), A, f(p1.siguiente, Some(mk))).await.unwrap();
    assert_eq!((p1.datos.len(), p2.datos.len(), p2.siguiente), (2, 1, None));
    let otro = rol(&s, A, "Gerencia").await;
    assert!(
        s.q.listar(&admin(), A, f(None, Some(otro)))
            .await
            .unwrap()
            .datos
            .is_empty()
    );
    let malo = FiltroMiembros {
        estado: Some("borrada".into()),
        rol_id: None,
        despues: None,
        limite: Limite::desde(None),
    };
    assert!(matches!(
        s.q.listar(&admin(), A, malo).await,
        Err(ErrorUsuarios::DatoInvalido(_))
    ));
}

#[tokio::test]
async fn con_permiso_los_datos_invalidos_dicen_el_campo() {
    let s = servicio().await;
    let r =
        s.c.agregar(
            &admin(),
            A,
            AgregarPersona {
                correo: "mal".into(),
                nombre: "Rosa".into(),
                rol_id: RolId::desde(Uuid::nil()),
            },
        )
        .await;
    assert!(matches!(r, Err(ErrorUsuarios::DatoInvalido(d)) if d.campo == "correo"));
}

#[tokio::test]
async fn ver_a_alguien_que_no_esta_es_no_existe() {
    let s = servicio().await;
    assert_eq!(
        s.q.ver(&admin(), A, UsuarioId::desde(Uuid::nil())).await,
        Err(ErrorUsuarios::NoExiste)
    );
}

#[tokio::test]
async fn cada_empresa_ve_su_propio_nombre_para_la_misma_persona() {
    let s = servicio().await;
    let alta = |nombre: &str, rol_id| AgregarPersona {
        correo: "rosa@renaser.pe".into(),
        nombre: nombre.into(),
        rol_id,
    };
    let en_b =
        s.c.agregar(&admin(), B, alta("Rosa Quispe", rol(&s, B, "Gerencia").await))
            .await
            .unwrap();
    let en_a =
        s.c.agregar(&admin(), A, alta("R. Q.", rol(&s, A, "Marketing").await))
            .await
            .unwrap();
    assert_eq!(
        (en_a.nombre.as_str(), en_a.usuario_id),
        ("R. Q.", en_b.usuario_id)
    );
    assert_eq!(
        s.q.ver(&admin(), B, en_b.usuario_id).await.unwrap().nombre,
        "Rosa Quispe"
    );
}

// Aceptación: 003-H3-E1, 003-H3-E2
// Seguridad: solo el Administrador maneja personas.
#[tokio::test]
async fn el_administrador_de_la_empresa_maneja_personas_y_otro_rol_no() {
    let s = servicio().await;
    let mk = rol(&s, A, "Marketing").await;
    let ok =
        s.c.agregar(&de(A, ROL_ADMINISTRADOR), A, persona("ana@renaser.pe", mk))
            .await;
    assert!(ok.is_ok());
    let r =
        s.c.agregar(&de(A, "Gerencia"), A, persona("luis@renaser.pe", mk))
            .await;
    assert_eq!(r, Err(ErrorUsuarios::SinPermiso));
    let filtro = FiltroMiembros {
        estado: None,
        rol_id: None,
        despues: None,
        limite: Limite::desde(None),
    };
    assert_eq!(
        s.q.listar(&de(A, "Gerencia"), A, filtro)
            .await
            .unwrap()
            .datos
            .len(),
        1
    );
}

// Aceptación: 003-H3-E3
// Seguridad: quien no es de la empresa no ve nada ni se entera de que existe.
#[tokio::test]
async fn alguien_de_otra_empresa_no_ve_nada_y_ni_se_entera_de_que_existe() {
    let s = servicio().await;
    let de_b = de(B, ROL_ADMINISTRADOR);
    assert_eq!(s.q.roles(&de_b, A).await, Err(ErrorUsuarios::EmpresaNoExiste));
    let mk = rol(&s, A, "Marketing").await;
    assert_eq!(
        s.c.agregar(&de_b, A, persona("x@renaser.pe", mk)).await,
        Err(ErrorUsuarios::EmpresaNoExiste)
    );
}

// Seguridad: la gente de una empresa suspendida no ve nada.
#[tokio::test]
async fn la_gente_de_una_empresa_suspendida_no_ve_nada_pero_admin_plataforma_si() {
    let s = servicio().await;
    assert_eq!(
        s.q.roles(&de(SUSPENDIDA, ROL_ADMINISTRADOR), SUSPENDIDA).await,
        Err(ErrorUsuarios::EmpresaNoExiste)
    );
    assert!(s.q.roles(&admin(), SUSPENDIDA).await.is_ok());
}

// Seguridad: sin permiso no se revisan ni los datos del pedido.
#[tokio::test]
async fn sin_permiso_no_se_revisan_los_datos() {
    let s = servicio().await;
    let r =
        s.c.agregar(
            &de(A, "Gerencia"),
            A,
            AgregarPersona {
                correo: "mal".into(),
                nombre: "R".into(),
                rol_id: RolId::desde(Uuid::nil()),
            },
        )
        .await;
    assert_eq!(r, Err(ErrorUsuarios::SinPermiso));
}

#[tokio::test]
async fn consulta_personas_da_la_persona_del_correo_y_todas_sus_membresias() {
    let s = servicio().await;
    let m =
        s.c.agregar(
            &admin(),
            A,
            persona("rosa@renaser.pe", rol(&s, A, "Gerencia").await),
        )
        .await
        .unwrap();
    s.c.agregar(
        &admin(),
        B,
        persona("rosa@renaser.pe", rol(&s, B, ROL_ADMINISTRADOR).await),
    )
    .await
    .unwrap();
    // Otra Administrador en B, para que suspender a Rosa no deje a B sin ninguno (013-R15).
    s.c.agregar(
        &admin(),
        B,
        persona("otra@renaser.pe", rol(&s, B, ROL_ADMINISTRADOR).await),
    )
    .await
    .unwrap();
    s.c.suspender(&admin(), B, m.usuario_id).await.unwrap();

    assert_eq!(
        s.q.por_correo("rosa@renaser.pe").await.unwrap(),
        Some(m.usuario_id)
    );
    assert_eq!(s.q.por_correo("nadie@renaser.pe").await.unwrap(), None);

    let mut todas = s.q.membresias(m.usuario_id).await.unwrap();
    todas.sort_by_key(|x| x.empresa);
    assert_eq!(
        todas,
        vec![
            Membresia {
                empresa: A,
                rol: "Gerencia".into(),
                permisos: permisos_iniciales("Gerencia"),
                marcas: None,
                activa: true
            },
            Membresia {
                empresa: B,
                rol: ROL_ADMINISTRADOR.into(),
                permisos: permisos_iniciales(ROL_ADMINISTRADOR),
                marcas: None,
                activa: false
            },
        ]
    );
}

#[tokio::test]
async fn consulta_personas_da_las_personas_activas_de_la_empresa_con_un_permiso() {
    // Lo usa el listado de asesores de la spec 017 (017-A40, en el PR de chats); aquí aún no hay esa spec.
    let s = servicio().await;
    let mut ids = Vec::new();
    for (correo, rol_) in [
        ("ana@renaser.pe", "Atención al cliente"),
        ("luis@renaser.pe", "Coordinación de marketing"),
        ("juan@renaser.pe", "Gerencia"),
        ("eva@renaser.pe", "Atención al cliente"),
    ] {
        let m =
            s.c.agregar(&admin(), A, persona(correo, rol(&s, A, rol_).await))
                .await
                .unwrap();
        ids.push(m.usuario_id);
    }
    // contactos:manejar lo tienen Atención y Coordinación. Eva está suspendida; Rosa, de otra empresa, no cuenta aquí.
    s.c.suspender(&admin(), A, ids[3]).await.unwrap();
    s.c.agregar(
        &admin(),
        B,
        persona("rosa@renaser.pe", rol(&s, B, "Atención al cliente").await),
    )
    .await
    .unwrap();
    let con = s.q.con_permiso(A, Permiso::ContactosManejar).await.unwrap();
    let mut esperadas = vec![ids[0], ids[1]];
    esperadas.sort();
    let mut vistas: Vec<_> = con.iter().map(|p| p.id).collect();
    vistas.sort();
    assert_eq!(
        vistas, esperadas,
        "solo quien maneja contactos, activo y de esta empresa"
    );
    assert!(con.iter().all(|p| p.nombre == "Rosa Quispe"));
    assert!(
        s.q.con_permiso(NUEVA, Permiso::ContactosManejar)
            .await
            .unwrap()
            .is_empty()
    );
}

/// Un Administrador de la empresa que además es una persona del CRM, para ver quién queda como autor de lo anotado.
fn administrador_de(empresa: EmpresaId) -> Actor {
    Actor {
        usuario: Some(UsuarioId::desde(Uuid::from_u128(77))),
        ..de(empresa, ROL_ADMINISTRADOR)
    }
}

// Aceptación: 013-R9
#[tokio::test]
async fn cada_comando_le_pasa_al_almacen_al_autor_del_actor() {
    let s = servicio().await;
    let actor = administrador_de(A);
    let autor = Autor::equipo(&actor);
    assert_eq!(autor.usuario(), actor.usuario);
    let marketing = rol(&s, A, "Marketing").await;
    let gerencia = rol(&s, A, "Gerencia").await;
    let ana =
        s.c.agregar(&actor, A, persona("ana@renaser.pe", marketing))
            .await
            .unwrap();
    let cambio = CambiarRol {
        version: ana.version,
        rol_id: gerencia,
    };
    s.c.cambiar_rol(&actor, A, ana.usuario_id, cambio).await.unwrap();
    s.c.suspender(&actor, A, ana.usuario_id).await.unwrap();
    s.c.activar(&actor, A, ana.usuario_id).await.unwrap();
    let id = ana.usuario_id;
    assert_eq!(
        s.almacen.anotadas(),
        [
            ("agregar", id.valor(), autor.clone()),
            ("cambiar_rol", id.valor(), autor.clone()),
            ("suspender", id.valor(), autor.clone()),
            ("activar", id.valor(), autor)
        ]
    );
}

// Aceptación: 013-R9
#[tokio::test]
async fn lo_que_falla_o_se_niega_no_deja_nada_anotado() {
    let s = servicio().await;
    let admin_a = administrador_de(A);
    let marketing = rol(&s, A, "Marketing").await;
    let ana =
        s.c.agregar(&admin_a, A, persona("ana@renaser.pe", marketing))
            .await
            .unwrap();
    let sin_permiso = Actor {
        usuario: Some(UsuarioId::desde(Uuid::from_u128(78))),
        ..de(A, "Gerencia")
    };
    // Ya es miembro, versión vieja, sin permiso, empresa suspendida y persona que no existe: ninguno anota.
    assert!(
        s.c.agregar(&admin_a, A, persona("ana@renaser.pe", marketing))
            .await
            .is_err()
    );
    let vieja = CambiarRol {
        version: Version(99),
        rol_id: marketing,
    };
    assert!(s.c.cambiar_rol(&admin_a, A, ana.usuario_id, vieja).await.is_err());
    assert!(s.c.suspender(&sin_permiso, A, ana.usuario_id).await.is_err());
    assert!(s.c.suspender(&admin(), SUSPENDIDA, ana.usuario_id).await.is_err());
    assert!(
        s.c.activar(&admin_a, A, UsuarioId::desde(Uuid::from_u128(999)))
            .await
            .is_err()
    );
    assert_eq!(s.almacen.anotadas().len(), 1, "solo el alta del principio");
}

// Aceptación: 013-R9
#[tokio::test]
async fn repetir_un_estado_no_anota_otra_vez_porque_no_cambio_nada() {
    let s = servicio().await;
    let actor = administrador_de(A);
    let marketing = rol(&s, A, "Marketing").await;
    let ana =
        s.c.agregar(&actor, A, persona("ana@renaser.pe", marketing))
            .await
            .unwrap();
    s.c.suspender(&actor, A, ana.usuario_id).await.unwrap();
    s.c.suspender(&actor, A, ana.usuario_id).await.unwrap();
    let acciones: Vec<_> = s.almacen.anotadas().into_iter().map(|(a, _, _)| a).collect();
    assert_eq!(acciones, ["agregar", "suspender"]);
}

// Aceptación: 013-R9
#[tokio::test]
async fn cambiar_al_mismo_rol_no_anota_nada_pero_cambiar_a_otro_si() {
    let s = servicio().await;
    let actor = administrador_de(A);
    let marketing = rol(&s, A, "Marketing").await;
    let gerencia = rol(&s, A, "Gerencia").await;
    let ana =
        s.c.agregar(&actor, A, persona("ana@renaser.pe", marketing))
            .await
            .unwrap();
    let mismo = CambiarRol {
        version: ana.version,
        rol_id: marketing,
    };
    let igual = s.c.cambiar_rol(&actor, A, ana.usuario_id, mismo).await.unwrap();
    assert_eq!(igual.version, Version(2), "la versión sube");
    assert_eq!(s.almacen.anotadas().len(), 1, "solo el alta");
    let otro = CambiarRol {
        version: igual.version,
        rol_id: gerencia,
    };
    s.c.cambiar_rol(&actor, A, ana.usuario_id, otro).await.unwrap();
    let acciones: Vec<_> = s.almacen.anotadas().into_iter().map(|(a, _, _)| a).collect();
    assert_eq!(acciones, ["agregar", "cambiar_rol"]);
}

/// Un actor de la empresa A con el rol y los permisos que se digan (no los del rol: para probar que manda el permiso).
fn con_permisos(rol: &str, permisos: &[Permiso]) -> Actor {
    Actor {
        usuario: None,
        admin_plataforma: false,
        membresias: vec![Membresia {
            empresa: A,
            rol: rol.into(),
            permisos: permisos.to_vec(),
            marcas: None,
            activa: true,
        }],
    }
}

fn todo_el_listado() -> FiltroMiembros {
    FiltroMiembros {
        estado: None,
        rol_id: None,
        despues: None,
        limite: Limite::desde(None),
    }
}

#[tokio::test]
async fn manda_el_permiso_y_no_el_nombre_del_rol() {
    // Aceptación: 013-R4
    let s = servicio().await;
    let mk = rol(&s, A, "Marketing").await;
    // Un «Administrador» sin personas:manejar no puede agregar...
    let sin = con_permisos(ROL_ADMINISTRADOR, &[Permiso::PersonasVer]);
    assert_eq!(
        s.c.agregar(&sin, A, persona("ana@renaser.pe", mk)).await,
        Err(ErrorUsuarios::SinPermiso)
    );
    // ...y alguien de Gerencia con personas:manejar sí.
    let con = con_permisos("Gerencia", &[Permiso::PersonasManejar]);
    let m = s.c.agregar(&con, A, persona("ana@renaser.pe", mk)).await.unwrap();
    // Y también puede cambiarle el rol, suspenderla y reactivarla: todo es el mismo permiso.
    let gerencia = rol(&s, A, "Gerencia").await;
    let cambio = CambiarRol {
        version: m.version,
        rol_id: gerencia,
    };
    assert!(s.c.cambiar_rol(&con, A, m.usuario_id, cambio).await.is_ok());
    assert!(s.c.suspender(&con, A, m.usuario_id).await.is_ok());
    assert!(s.c.activar(&con, A, m.usuario_id).await.is_ok());
}

#[tokio::test]
async fn leer_personas_y_roles_pide_su_permiso_y_lo_ajeno_sigue_siendo_404() {
    // Aceptación: 013-R4
    let s = servicio().await;
    let solo_personas = con_permisos("Gerencia", &[Permiso::PersonasVer]);
    let solo_roles = con_permisos("Gerencia", &[Permiso::RolesVer]);
    assert!(s.q.listar(&solo_personas, A, todo_el_listado()).await.is_ok());
    assert!(s.q.roles(&solo_roles, A).await.is_ok());
    // Cruzados: ver personas no da ver roles, ni al revés (403: es miembro y sabe que la empresa existe).
    assert_eq!(s.q.roles(&solo_personas, A).await, Err(ErrorUsuarios::SinPermiso));
    assert_eq!(
        s.q.listar(&solo_roles, A, todo_el_listado()).await,
        Err(ErrorUsuarios::SinPermiso)
    );
    assert_eq!(
        s.q.ver(&solo_roles, A, UsuarioId::desde(Uuid::nil())).await,
        Err(ErrorUsuarios::SinPermiso)
    );
    // De otra empresa, aunque tenga los permisos allá: 404.
    let de_b = de(B, ROL_ADMINISTRADOR);
    assert_eq!(
        s.q.listar(&de_b, A, todo_el_listado()).await,
        Err(ErrorUsuarios::EmpresaNoExiste)
    );
}

#[tokio::test]
async fn el_catalogo_trae_todos_los_permisos_de_kernel() {
    // Aceptación: 013-R1
    let s = servicio().await;
    let codigos: Vec<&str> = s.q.catalogo_de_permisos().iter().map(|p| p.codigo).collect();
    let esperados: Vec<&str> = Permiso::TODOS.iter().map(|p| p.codigo()).collect();
    assert_eq!(codigos, esperados);
    assert!(
        s.q.catalogo_de_permisos()
            .iter()
            .all(|p| !p.descripcion.is_empty())
    );
}

#[tokio::test]
async fn el_administrador_cambia_los_permisos_de_otro_rol_y_vale_en_el_siguiente_pedido() {
    // Aceptación: 013-R3
    let s = servicio().await;
    let gerencia = rol(&s, A, "Gerencia").await;
    let juan =
        s.c.agregar(&admin(), A, persona("juan@renaser.pe", gerencia))
            .await
            .unwrap();
    // Antes Gerencia solo ve: no agrega.
    let antes = Actor {
        usuario: Some(juan.usuario_id),
        admin_plataforma: false,
        membresias: s.q.membresias(juan.usuario_id).await.unwrap(),
    };
    let mk = rol(&s, A, "Marketing").await;
    assert_eq!(
        s.c.agregar(&antes, A, persona("ana@renaser.pe", mk)).await,
        Err(ErrorUsuarios::SinPermiso)
    );
    // El Administrador le da personas:manejar (con un repetido y fuera de orden: queda sin repetir y en orden).
    let vista =
        s.c.cambiar_permisos(
            &de(A, ROL_ADMINISTRADOR),
            A,
            gerencia,
            CambiarPermisos {
                version: Version(1),
                permisos: vec![
                    "personas:manejar".into(),
                    "personas:ver".into(),
                    "personas:manejar".into(),
                ],
            },
        )
        .await
        .unwrap();
    assert_eq!(
        vista.permisos,
        vec![Permiso::PersonasVer, Permiso::PersonasManejar]
    );
    assert_eq!(vista.version, Version(2));
    assert!(vista.editable);
    // La lectura devuelve lo mismo.
    let leida =
        s.q.permisos_de_rol(&de(A, ROL_ADMINISTRADOR), A, gerencia)
            .await
            .unwrap();
    assert_eq!(leida, vista);
    // En el siguiente pedido, las membresías de Juan ya traen el permiso y ya puede agregar.
    let despues = Actor {
        usuario: Some(juan.usuario_id),
        admin_plataforma: false,
        membresias: s.q.membresias(juan.usuario_id).await.unwrap(),
    };
    assert!(
        s.c.agregar(&despues, A, persona("ana@renaser.pe", mk))
            .await
            .is_ok()
    );
    // Se lo quita (lista sin personas:manejar) y vuelve el 403.
    s.c.cambiar_permisos(
        &de(A, ROL_ADMINISTRADOR),
        A,
        gerencia,
        CambiarPermisos {
            version: vista.version,
            permisos: vec!["personas:ver".into()],
        },
    )
    .await
    .unwrap();
    let sin = Actor {
        usuario: Some(juan.usuario_id),
        admin_plataforma: false,
        membresias: s.q.membresias(juan.usuario_id).await.unwrap(),
    };
    assert_eq!(
        s.c.agregar(&sin, A, persona("eva@renaser.pe", mk)).await,
        Err(ErrorUsuarios::SinPermiso)
    );
}

#[tokio::test]
async fn los_permisos_del_administrador_no_se_cambian_ni_por_admin_plataforma() {
    // Aceptación: 013-R3
    let s = servicio().await;
    let administrador = rol(&s, A, ROL_ADMINISTRADOR).await;
    for actor in [de(A, ROL_ADMINISTRADOR), admin()] {
        let r =
            s.c.cambiar_permisos(
                &actor,
                A,
                administrador,
                CambiarPermisos {
                    version: Version(1),
                    permisos: vec![],
                },
            )
            .await;
        assert_eq!(r, Err(ErrorUsuarios::RolProtegido));
    }
    // Sigue con todos y se lee como no editable.
    let leida = s.q.permisos_de_rol(&admin(), A, administrador).await.unwrap();
    assert_eq!(leida.permisos, Permiso::TODOS.to_vec());
    assert!(!leida.editable);
}

#[tokio::test]
async fn cambiar_permisos_exige_roles_manejar_y_dice_por_que_falla() {
    // Aceptación: 013-R3
    let s = servicio().await;
    let gerencia = rol(&s, A, "Gerencia").await;
    let cambio = |version, codigos: &[&str]| CambiarPermisos {
        version: Version(version),
        permisos: codigos.iter().map(|c| (*c).to_owned()).collect(),
    };
    // Sin roles:manejar: 403, y ni se revisan los datos (un código inventado no cambia la respuesta).
    for actor in [
        de(A, "Gerencia"),
        con_permisos("Administrador", &[Permiso::RolesVer]),
    ] {
        assert_eq!(
            s.c.cambiar_permisos(&actor, A, gerencia, cambio(1, &["inventado:x"]))
                .await,
            Err(ErrorUsuarios::SinPermiso)
        );
    }
    let admin_a = de(A, ROL_ADMINISTRADOR);
    // Con permiso: un código fuera del catálogo es un dato inválido del campo permisos.
    let r =
        s.c.cambiar_permisos(&admin_a, A, gerencia, cambio(1, &["inventado:x"]))
            .await;
    assert!(matches!(r, Err(ErrorUsuarios::DatoInvalido(e)) if e.campo == "permisos"));
    // Versión vieja: conflicto. Rol de otra empresa o inexistente: no existe.
    s.c.cambiar_permisos(&admin_a, A, gerencia, cambio(1, &[]))
        .await
        .unwrap();
    assert_eq!(
        s.c.cambiar_permisos(&admin_a, A, gerencia, cambio(1, &[])).await,
        Err(ErrorUsuarios::ConflictoVersion)
    );
    let de_b = rol(&s, B, "Gerencia").await;
    assert_eq!(
        s.c.cambiar_permisos(&admin_a, A, de_b, cambio(1, &[])).await,
        Err(ErrorUsuarios::RolNoEncontrado)
    );
    // Empresa ajena: 404; suspendida: no admite cambios.
    assert_eq!(
        s.c.cambiar_permisos(&de(B, ROL_ADMINISTRADOR), A, gerencia, cambio(2, &[]))
            .await,
        Err(ErrorUsuarios::EmpresaNoExiste)
    );
    let en_suspendida = rol(&s, SUSPENDIDA, "Gerencia").await;
    assert_eq!(
        s.c.cambiar_permisos(&admin(), SUSPENDIDA, en_suspendida, cambio(1, &[]))
            .await,
        Err(ErrorUsuarios::EmpresaSuspendida)
    );
}

#[tokio::test]
async fn leer_los_permisos_de_un_rol_pide_roles_ver_y_el_rol_tiene_que_ser_de_la_empresa() {
    // Aceptación: 013-R4
    let s = servicio().await;
    let gerencia = rol(&s, A, "Gerencia").await;
    assert!(
        s.q.permisos_de_rol(&de(A, "Atención al cliente"), A, gerencia)
            .await
            .is_ok()
    );
    assert_eq!(
        s.q.permisos_de_rol(&con_permisos("Gerencia", &[Permiso::PersonasVer]), A, gerencia)
            .await,
        Err(ErrorUsuarios::SinPermiso)
    );
    assert_eq!(
        s.q.permisos_de_rol(&de(B, "Gerencia"), A, gerencia).await,
        Err(ErrorUsuarios::EmpresaNoExiste)
    );
    let de_b = rol(&s, B, "Gerencia").await;
    assert_eq!(
        s.q.permisos_de_rol(&de(A, "Gerencia"), A, de_b).await,
        Err(ErrorUsuarios::RolNoEncontrado)
    );
}

// Aceptación: 013-R9
#[tokio::test]
async fn cambiar_los_permisos_de_un_rol_se_anota_con_su_autor_y_solo_si_cambia_algo() {
    let s = servicio().await;
    let actor = administrador_de(A);
    let gerencia = rol(&s, A, "Gerencia").await;
    let pedir = |version: i32, codigos: &[&str]| CambiarPermisos {
        version: Version(version),
        permisos: codigos.iter().map(|c| (*c).to_owned()).collect(),
    };
    // Cambia de verdad: queda anotado sobre el rol, con quien lo hizo.
    s.c.cambiar_permisos(&actor, A, gerencia, pedir(1, &["personas:ver"]))
        .await
        .unwrap();
    assert_eq!(
        s.almacen.anotadas(),
        [("cambiar_permisos", gerencia.valor(), Autor::equipo(&actor))]
    );
    // Pedir lo mismo que ya tiene sube la versión y no anota otra fila.
    s.c.cambiar_permisos(&actor, A, gerencia, pedir(2, &["personas:ver"]))
        .await
        .unwrap();
    assert_eq!(s.almacen.anotadas().len(), 1, "no cambió nada");
}

// Aceptación: 013-R9
#[tokio::test]
async fn un_cambio_de_permisos_que_falla_o_se_niega_no_deja_nada_anotado() {
    let s = servicio().await;
    let gerencia = rol(&s, A, "Gerencia").await;
    let administrador = rol(&s, A, ROL_ADMINISTRADOR).await;
    let admin_a = administrador_de(A);
    let sin_permiso = administrador_de_gerencia();
    let cambio = |version: i32, codigos: &[&str]| CambiarPermisos {
        version: Version(version),
        permisos: codigos.iter().map(|c| (*c).to_owned()).collect(),
    };
    // Sin permiso, código inventado, versión vieja y rol protegido: ninguno anota.
    assert!(
        s.c.cambiar_permisos(&sin_permiso, A, gerencia, cambio(1, &[]))
            .await
            .is_err()
    );
    assert!(
        s.c.cambiar_permisos(&admin_a, A, gerencia, cambio(1, &["inventado:x"]))
            .await
            .is_err()
    );
    assert!(
        s.c.cambiar_permisos(&admin_a, A, gerencia, cambio(9, &[]))
            .await
            .is_err()
    );
    assert!(
        s.c.cambiar_permisos(&admin_a, A, administrador, cambio(1, &[]))
            .await
            .is_err()
    );
    assert!(s.almacen.anotadas().is_empty());
}

/// Alguien de Gerencia que es una persona del CRM: puede ver, pero no cambiar permisos de roles.
fn administrador_de_gerencia() -> Actor {
    Actor {
        usuario: Some(UsuarioId::desde(Uuid::from_u128(78))),
        ..de(A, "Gerencia")
    }
}

/// Alguien de Gerencia a quien el Administrador le dio `personas:manejar` (issue #45): maneja personas, pero no es
/// Administrador.
fn gerencia_que_maneja_personas() -> Actor {
    let mut a = de(A, "Gerencia");
    a.membresias[0].permisos.push(Permiso::PersonasManejar);
    a
}

// Aceptación: 013-R13
// Seguridad: quien solo tiene personas:manejar no puede nombrar Administradores al agregar (issue #45).
#[tokio::test]
async fn quien_solo_maneja_personas_no_agrega_a_nadie_como_administrador() {
    let s = servicio().await;
    let administrador = rol(&s, A, ROL_ADMINISTRADOR).await;
    let marketing = rol(&s, A, "Marketing").await;
    let gerente = gerencia_que_maneja_personas();
    // Los demás roles sí los maneja.
    assert!(
        s.c.agregar(&gerente, A, persona("ana@renaser.pe", marketing))
            .await
            .is_ok()
    );
    // El camino que falla: dar el Administrador no guarda ni anota nada.
    let anotadas = s.almacen.anotadas().len();
    assert_eq!(
        s.c.agregar(&gerente, A, persona("luis@renaser.pe", administrador))
            .await,
        Err(ErrorUsuarios::SoloAdministrador)
    );
    assert_eq!(s.almacen.anotadas().len(), anotadas);
    // El Administrador de la empresa y admin-plataforma sí pueden darlo.
    for quien in [de(A, ROL_ADMINISTRADOR), admin()] {
        let correo = format!("a{}@renaser.pe", s.almacen.anotadas().len());
        let m =
            s.c.agregar(&quien, A, persona(&correo, administrador))
                .await
                .unwrap();
        assert_eq!(m.rol.nombre, ROL_ADMINISTRADOR);
    }
    // Un Administrador suspendido ya no es Administrador activo: no puede darlo.
    let mut suspendido = de(A, ROL_ADMINISTRADOR);
    suspendido.membresias[0].activa = false;
    assert!(
        s.c.agregar(&suspendido, A, persona("zoe@renaser.pe", administrador))
            .await
            .is_err()
    );
}

// Aceptación: 013-R13
// Seguridad: quien solo tiene personas:manejar no se asciende ni ascende a otro a Administrador, ni degrada a uno (issue #45).
#[tokio::test]
async fn quien_solo_maneja_personas_no_da_ni_quita_el_rol_de_administrador() {
    let s = servicio().await;
    let administrador = rol(&s, A, ROL_ADMINISTRADOR).await;
    let marketing = rol(&s, A, "Marketing").await;
    let atencion = rol(&s, A, "Atención al cliente").await;
    let colega =
        s.c.agregar(&admin(), A, persona("ana@renaser.pe", marketing))
            .await
            .unwrap();
    let jefa =
        s.c.agregar(&admin(), A, persona("jefa@renaser.pe", administrador))
            .await
            .unwrap();
    let gerente = gerencia_que_maneja_personas();
    let cambio = |rol_id, version| CambiarRol {
        version: Version(version),
        rol_id,
    };
    // Los demás roles sí los cambia.
    let c =
        s.c.cambiar_rol(&gerente, A, colega.usuario_id, cambio(atencion, 1))
            .await
            .unwrap();
    assert_eq!(c.rol.nombre, "Atención al cliente");
    // Dar el Administrador (ascender a otra persona) y quitarlo (degradar a la jefa) dan SoloAdministrador y no guardan nada.
    let anotadas = s.almacen.anotadas().len();
    assert_eq!(
        s.c.cambiar_rol(&gerente, A, colega.usuario_id, cambio(administrador, 2))
            .await,
        Err(ErrorUsuarios::SoloAdministrador)
    );
    assert_eq!(
        s.c.cambiar_rol(&gerente, A, jefa.usuario_id, cambio(marketing, 1))
            .await,
        Err(ErrorUsuarios::SoloAdministrador)
    );
    assert_eq!(s.almacen.anotadas().len(), anotadas);
    // La versión no subió: el mismo pedido de un Administrador sí entra.
    let admin_de_a = de(A, ROL_ADMINISTRADOR);
    let ascendida =
        s.c.cambiar_rol(&admin_de_a, A, colega.usuario_id, cambio(administrador, 2))
            .await
            .unwrap();
    assert_eq!(ascendida.rol.nombre, ROL_ADMINISTRADOR);
    let degradada =
        s.c.cambiar_rol(&admin(), A, jefa.usuario_id, cambio(marketing, 1))
            .await
            .unwrap();
    assert_eq!(degradada.rol.nombre, "Marketing");
}

// Aceptación: 013-R13
// Seguridad: quien solo tiene personas:manejar no suspende ni reactiva a un Administrador, pero sí a los demás (decisión del 2026-12-17).
#[tokio::test]
async fn quien_solo_maneja_personas_no_suspende_ni_reactiva_a_un_administrador() {
    let s = servicio().await;
    let jefa =
        s.c.agregar(
            &admin(),
            A,
            persona("jefa@renaser.pe", rol(&s, A, ROL_ADMINISTRADOR).await),
        )
        .await
        .unwrap();
    let colega =
        s.c.agregar(
            &admin(),
            A,
            persona("ana@renaser.pe", rol(&s, A, "Marketing").await),
        )
        .await
        .unwrap();
    let gerente = gerencia_que_maneja_personas();
    // A las demás personas sí las suspende y reactiva.
    assert!(s.c.suspender(&gerente, A, colega.usuario_id).await.is_ok());
    assert!(s.c.activar(&gerente, A, colega.usuario_id).await.is_ok());
    // El camino que falla: al Administrador no, y no cambia nada ni se anota.
    let anotadas = s.almacen.anotadas().len();
    assert_eq!(
        s.c.suspender(&gerente, A, jefa.usuario_id).await,
        Err(ErrorUsuarios::SoloAdministrador)
    );
    assert_eq!(s.almacen.anotadas().len(), anotadas);
    // Un Administrador suspendido por quien sí puede (con otra Administrador activa, 013-R15) tampoco lo reactiva el gerente.
    s.c.agregar(
        &admin(),
        A,
        persona("otra@renaser.pe", rol(&s, A, ROL_ADMINISTRADOR).await),
    )
    .await
    .unwrap();
    s.c.suspender(&de(A, ROL_ADMINISTRADOR), A, jefa.usuario_id)
        .await
        .unwrap();
    assert_eq!(
        s.c.activar(&gerente, A, jefa.usuario_id).await,
        Err(ErrorUsuarios::SoloAdministrador)
    );
    let v = s.c.activar(&admin(), A, jefa.usuario_id).await.unwrap();
    assert_eq!(v.estado, "activa");
}

// Aceptación: 013-R15
// Seguridad: nadie se cambia el rol ni se suspende a sí mismo (SobreSiMismo, sin llegar al almacén), y la empresa no se queda sin
// un Administrador activo (UltimoAdministrador).
#[tokio::test]
async fn nadie_actua_sobre_si_mismo_y_no_se_quita_el_ultimo_administrador() {
    let s = servicio().await;
    let administrador = rol(&s, A, ROL_ADMINISTRADOR).await;
    let marketing = rol(&s, A, "Marketing").await;
    let jefa =
        s.c.agregar(&admin(), A, persona("jefa@renaser.pe", administrador))
            .await
            .unwrap();
    let a_marketing = CambiarRol {
        version: Version(1),
        rol_id: marketing,
    };
    // La jefa sobre sí misma: SobreSiMismo, y no se anota nada.
    let yo = Actor {
        usuario: Some(jefa.usuario_id),
        ..de(A, ROL_ADMINISTRADOR)
    };
    let anotadas = s.almacen.anotadas().len();
    assert_eq!(
        s.c.cambiar_rol(&yo, A, jefa.usuario_id, a_marketing.clone())
            .await,
        Err(ErrorUsuarios::SobreSiMismo)
    );
    assert_eq!(
        s.c.suspender(&yo, A, jefa.usuario_id).await,
        Err(ErrorUsuarios::SobreSiMismo)
    );
    assert_eq!(s.almacen.anotadas().len(), anotadas);
    // Es la única Administrador: ni admin-plataforma la degrada ni la suspende.
    assert_eq!(
        s.c.cambiar_rol(&admin(), A, jefa.usuario_id, a_marketing.clone())
            .await,
        Err(ErrorUsuarios::UltimoAdministrador)
    );
    assert_eq!(
        s.c.suspender(&admin(), A, jefa.usuario_id).await,
        Err(ErrorUsuarios::UltimoAdministrador)
    );
    // Con otra Administrador, sí.
    s.c.agregar(&admin(), A, persona("otra@renaser.pe", administrador))
        .await
        .unwrap();
    assert!(s.c.suspender(&admin(), A, jefa.usuario_id).await.is_ok());
}

#[tokio::test]
async fn roles_de_empresa_da_los_ids_de_sus_roles_y_el_rol_solo_si_la_membresia_esta_activa() {
    // Aceptación: 025-R5
    let s = servicio().await;
    let gerencia = rol(&s, A, "Gerencia").await;
    let ids = s.q.ids_de_roles(A).await.unwrap();
    assert_eq!(ids.len(), 5, "los 5 roles base de A");
    assert!(ids.contains(&gerencia));
    let de_b = s.q.ids_de_roles(B).await.unwrap();
    assert!(!de_b.contains(&gerencia), "un rol de A no es de B");

    let rosa =
        s.c.agregar(&admin(), A, persona("rosa@renaser.pe", gerencia))
            .await
            .unwrap();
    assert_eq!(s.q.rol_activo(A, rosa.usuario_id).await.unwrap(), Some(gerencia));
    // Seguridad: quien no es de la empresa no tiene rol en ella, y una membresía suspendida tampoco.
    assert_eq!(s.q.rol_activo(B, rosa.usuario_id).await.unwrap(), None);
    s.c.suspender(&admin(), A, rosa.usuario_id).await.unwrap();
    assert_eq!(s.q.rol_activo(A, rosa.usuario_id).await.unwrap(), None);
}
