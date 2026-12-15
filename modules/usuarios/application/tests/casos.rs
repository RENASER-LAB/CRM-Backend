//! Pruebas de los casos de uso de usuarios con dobles en memoria. Cada regla con su camino que debe fallar.
// En los ayudantes de prueba, un unwrap que falla es la prueba que falla.
#![allow(clippy::unwrap_used)]

mod comun;

use comun::{Almacen, Empresas};
use kernel::{Actor, Autor, EmpresaId, Limite, Membresia, ROL_ADMINISTRADOR, RolId, UsuarioId, Version};
use usuarios_api::{AsegurarRolesBase, ConsultaPersonas};
use usuarios_application::ports::outbound::EstadoEmpresa;
use usuarios_application::{
    AgregarPersona, CambiarRol, ComandosUsuarios, ConsultasUsuarios, ErrorUsuarios, FiltroMiembros,
    ServicioComandosUsuarios, ServicioConsultasUsuarios,
};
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
            permisos: vec![],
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

#[tokio::test]
async fn la_gente_de_una_empresa_suspendida_no_ve_nada_pero_admin_plataforma_si() {
    let s = servicio().await;
    assert_eq!(
        s.q.roles(&de(SUSPENDIDA, ROL_ADMINISTRADOR), SUSPENDIDA).await,
        Err(ErrorUsuarios::EmpresaNoExiste)
    );
    assert!(s.q.roles(&admin(), SUSPENDIDA).await.is_ok());
}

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
                permisos: vec![],
                activa: true
            },
            Membresia {
                empresa: B,
                rol: ROL_ADMINISTRADOR.into(),
                permisos: vec![],
                activa: false
            },
        ]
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
            ("agregar", id, autor.clone()),
            ("cambiar_rol", id, autor.clone()),
            ("suspender", id, autor.clone()),
            ("activar", id, autor)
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
