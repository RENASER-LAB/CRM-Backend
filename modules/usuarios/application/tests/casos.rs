//! Pruebas de los casos de uso de usuarios con dobles en memoria. Cada regla con su camino que debe fallar.
// En los ayudantes de prueba, un unwrap que falla es la prueba que falla.
#![allow(clippy::unwrap_used)]

mod comun;

use comun::{Almacen, Empresas};
use kernel::{Actor, EmpresaId, Limite, Membresia, ROL_ADMINISTRADOR, RolId, UsuarioId, Version};
use usuarios_api::ConsultaPersonas;
use usuarios_application::ports::outbound::EstadoEmpresa;
use usuarios_application::{
    AgregarPersona, CambiarRol, CasosUsuarios, ErrorUsuarios, FiltroMiembros, ServicioUsuarios,
};
use uuid::Uuid;

const A: EmpresaId = EmpresaId::desde(Uuid::from_u128(0xa));
const B: EmpresaId = EmpresaId::desde(Uuid::from_u128(0xb));
const SUSPENDIDA: EmpresaId = EmpresaId::desde(Uuid::from_u128(0xc));
const NO_EXISTE: EmpresaId = EmpresaId::desde(Uuid::from_u128(0xd));

type Servicio = ServicioUsuarios<Almacen, Empresas>;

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
            activa: true,
        }],
    }
}

fn servicio() -> Servicio {
    let empresas = Empresas::con(&[
        (A, EstadoEmpresa::Activa),
        (B, EstadoEmpresa::Activa),
        (SUSPENDIDA, EstadoEmpresa::Suspendida),
    ]);
    ServicioUsuarios::nuevo(Almacen::default(), empresas)
}

async fn rol(s: &Servicio, empresa: EmpresaId, nombre: &str) -> RolId {
    s.roles(&admin(), empresa)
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
async fn toda_empresa_tiene_sus_5_roles_base_sin_repetirse() {
    let s = servicio();
    assert_eq!(s.roles(&admin(), A).await.unwrap().len(), 5);
    assert_eq!(s.roles(&admin(), A).await.unwrap().len(), 5);
    assert!(s.roles(&admin(), A).await.unwrap().iter().all(|r| r.es_sistema));
}

// Aceptación: 001-R7
#[tokio::test]
async fn agrega_una_persona_activa_con_su_rol_y_correo_normalizado() {
    let s = servicio();
    let gerencia = rol(&s, A, "Gerencia").await;
    let m = s
        .agregar(&admin(), A, persona("Rosa@Renaser.PE", gerencia))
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
    let s = servicio();
    let en_a = s
        .agregar(
            &admin(),
            A,
            persona("rosa@renaser.pe", rol(&s, A, "Marketing").await),
        )
        .await
        .unwrap();
    let en_b = s
        .agregar(
            &admin(),
            B,
            persona("rosa@renaser.pe", rol(&s, B, "Marketing").await),
        )
        .await
        .unwrap();
    assert_eq!(en_a.usuario_id, en_b.usuario_id);
    let repetida = s
        .agregar(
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
    let s = servicio();
    let rol_de_b = rol(&s, B, "Gerencia").await;
    assert_eq!(
        s.agregar(&admin(), A, persona("rosa@renaser.pe", rol_de_b)).await,
        Err(ErrorUsuarios::RolNoExiste)
    );
}

#[tokio::test]
async fn empresa_suspendida_no_acepta_cambios_y_la_inexistente_es_404() {
    let s = servicio();
    let r = rol(&s, SUSPENDIDA, "Gerencia").await;
    assert_eq!(
        s.agregar(&admin(), SUSPENDIDA, persona("rosa@renaser.pe", r))
            .await,
        Err(ErrorUsuarios::EmpresaSuspendida)
    );
    assert_eq!(
        s.roles(&admin(), NO_EXISTE).await,
        Err(ErrorUsuarios::EmpresaNoExiste)
    );
}

// Aceptación: 001-R12
// Seguridad: una empresa no ve a las personas de otra.
#[tokio::test]
async fn una_empresa_no_ve_a_las_personas_de_otra() {
    let s = servicio();
    let m = s
        .agregar(
            &admin(),
            A,
            persona("rosa@renaser.pe", rol(&s, A, "Gerencia").await),
        )
        .await
        .unwrap();
    assert_eq!(
        s.ver(&admin(), B, m.usuario_id).await,
        Err(ErrorUsuarios::NoExiste)
    );
    let filtro = FiltroMiembros {
        estado: None,
        rol_id: None,
        despues: None,
        limite: Limite::desde(None),
    };
    assert!(s.listar(&admin(), B, filtro).await.unwrap().datos.is_empty());
}

// Aceptación: 001-R10
#[tokio::test]
async fn cambiar_rol_exige_la_version() {
    let s = servicio();
    let m = s
        .agregar(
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
    let nuevo = s.cambiar_rol(&admin(), A, m.usuario_id, cambio(1)).await.unwrap();
    assert_eq!(
        (nuevo.rol.nombre.as_str(), nuevo.version),
        ("Atención al cliente", Version(2))
    );
    assert_eq!(
        s.cambiar_rol(&admin(), A, m.usuario_id, cambio(1)).await,
        Err(ErrorUsuarios::ConflictoVersion)
    );
}

// Aceptación: 001-R11
#[tokio::test]
async fn suspender_dos_veces_no_cambia_nada_la_segunda() {
    let s = servicio();
    let m = s
        .agregar(
            &admin(),
            A,
            persona("rosa@renaser.pe", rol(&s, A, "Gerencia").await),
        )
        .await
        .unwrap();
    let una = s.suspender(&admin(), A, m.usuario_id).await.unwrap();
    let dos = s.suspender(&admin(), A, m.usuario_id).await.unwrap();
    assert_eq!(
        (una.estado, una.version, dos.version),
        ("suspendida", Version(2), Version(2))
    );
    assert_eq!(
        s.activar(&admin(), A, m.usuario_id).await.unwrap().estado,
        "activa"
    );
}

// Aceptación: 001-R9
#[tokio::test]
async fn lista_por_paginas_filtra_por_rol_y_rechaza_estado_desconocido() {
    let s = servicio();
    let mk = rol(&s, A, "Marketing").await;
    for c in ["a@renaser.pe", "b@renaser.pe", "c@renaser.pe"] {
        s.agregar(&admin(), A, persona(c, mk)).await.unwrap();
    }
    let f = |despues, rol_id| FiltroMiembros {
        estado: None,
        rol_id,
        despues,
        limite: Limite::desde(Some(2)),
    };
    let p1 = s.listar(&admin(), A, f(None, Some(mk))).await.unwrap();
    let p2 = s.listar(&admin(), A, f(p1.siguiente, Some(mk))).await.unwrap();
    assert_eq!((p1.datos.len(), p2.datos.len(), p2.siguiente), (2, 1, None));
    let otro = rol(&s, A, "Gerencia").await;
    assert!(
        s.listar(&admin(), A, f(None, Some(otro)))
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
        s.listar(&admin(), A, malo).await,
        Err(ErrorUsuarios::DatoInvalido(_))
    ));
}

#[tokio::test]
async fn con_permiso_los_datos_invalidos_dicen_el_campo() {
    let s = servicio();
    let r = s
        .agregar(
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
    let s = servicio();
    assert_eq!(
        s.ver(&admin(), A, UsuarioId::desde(Uuid::nil())).await,
        Err(ErrorUsuarios::NoExiste)
    );
}

#[tokio::test]
async fn cada_empresa_ve_su_propio_nombre_para_la_misma_persona() {
    let s = servicio();
    let alta = |nombre: &str, rol_id| AgregarPersona {
        correo: "rosa@renaser.pe".into(),
        nombre: nombre.into(),
        rol_id,
    };
    let en_b = s
        .agregar(&admin(), B, alta("Rosa Quispe", rol(&s, B, "Gerencia").await))
        .await
        .unwrap();
    let en_a = s
        .agregar(&admin(), A, alta("R. Q.", rol(&s, A, "Marketing").await))
        .await
        .unwrap();
    assert_eq!(
        (en_a.nombre.as_str(), en_a.usuario_id),
        ("R. Q.", en_b.usuario_id)
    );
    assert_eq!(
        s.ver(&admin(), B, en_b.usuario_id).await.unwrap().nombre,
        "Rosa Quispe"
    );
}

// Aceptación: 003-H3-E1, 003-H3-E2
// Seguridad: solo el Administrador maneja personas.
#[tokio::test]
async fn el_administrador_de_la_empresa_maneja_personas_y_otro_rol_no() {
    let s = servicio();
    let mk = rol(&s, A, "Marketing").await;
    let ok = s
        .agregar(&de(A, ROL_ADMINISTRADOR), A, persona("ana@renaser.pe", mk))
        .await;
    assert!(ok.is_ok());
    let r = s
        .agregar(&de(A, "Gerencia"), A, persona("luis@renaser.pe", mk))
        .await;
    assert_eq!(r, Err(ErrorUsuarios::SinPermiso));
    let filtro = FiltroMiembros {
        estado: None,
        rol_id: None,
        despues: None,
        limite: Limite::desde(None),
    };
    assert_eq!(
        s.listar(&de(A, "Gerencia"), A, filtro).await.unwrap().datos.len(),
        1
    );
}

// Aceptación: 003-H3-E3
// Seguridad: quien no es de la empresa no ve nada ni se entera de que existe.
#[tokio::test]
async fn alguien_de_otra_empresa_no_ve_nada_y_ni_se_entera_de_que_existe() {
    let s = servicio();
    let de_b = de(B, ROL_ADMINISTRADOR);
    assert_eq!(s.roles(&de_b, A).await, Err(ErrorUsuarios::EmpresaNoExiste));
    let mk = rol(&s, A, "Marketing").await;
    assert_eq!(
        s.agregar(&de_b, A, persona("x@renaser.pe", mk)).await,
        Err(ErrorUsuarios::EmpresaNoExiste)
    );
}

// Seguridad: la gente de una empresa suspendida no ve nada.
#[tokio::test]
async fn la_gente_de_una_empresa_suspendida_no_ve_nada_pero_admin_plataforma_si() {
    let s = servicio();
    assert_eq!(
        s.roles(&de(SUSPENDIDA, ROL_ADMINISTRADOR), SUSPENDIDA).await,
        Err(ErrorUsuarios::EmpresaNoExiste)
    );
    assert!(s.roles(&admin(), SUSPENDIDA).await.is_ok());
}

// Seguridad: sin permiso no se revisan ni los datos del pedido.
#[tokio::test]
async fn sin_permiso_no_se_revisan_los_datos() {
    let s = servicio();
    let r = s
        .agregar(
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
    let s = servicio();
    let m = s
        .agregar(
            &admin(),
            A,
            persona("rosa@renaser.pe", rol(&s, A, "Gerencia").await),
        )
        .await
        .unwrap();
    s.agregar(
        &admin(),
        B,
        persona("rosa@renaser.pe", rol(&s, B, ROL_ADMINISTRADOR).await),
    )
    .await
    .unwrap();
    s.suspender(&admin(), B, m.usuario_id).await.unwrap();

    assert_eq!(s.por_correo("rosa@renaser.pe").await.unwrap(), Some(m.usuario_id));
    assert_eq!(s.por_correo("nadie@renaser.pe").await.unwrap(), None);

    let mut todas = s.membresias(m.usuario_id).await.unwrap();
    todas.sort_by_key(|x| x.empresa);
    assert_eq!(
        todas,
        vec![
            Membresia {
                empresa: A,
                rol: "Gerencia".into(),
                activa: true
            },
            Membresia {
                empresa: B,
                rol: ROL_ADMINISTRADOR.into(),
                activa: false
            },
        ]
    );
}
