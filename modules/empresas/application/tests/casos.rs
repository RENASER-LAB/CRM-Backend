//! Pruebas de los casos de uso de empresas con el almacén en memoria. Cada regla con su camino que debe fallar.

mod comun;

use comun::EnMemoria;
use empresas_api::{ConsultaEmpresas, EstadoEmpresaPublico};
use empresas_application::{
    CasosEmpresas, CrearEmpresa, EditarEmpresa, ErrorEmpresas, FiltroEmpresas, ServicioEmpresas,
};
use kernel::{Actor, EmpresaId, ErrorAlmacen, Limite, Membresia, ROL_ADMINISTRADOR, Version};

fn crear(slug: &str, ruc: Option<&str>) -> CrearEmpresa {
    CrearEmpresa {
        nombre: "Renaser".into(),
        slug: slug.into(),
        ruc: ruc.map(Into::into),
        zona_horaria: None,
    }
}

fn admin() -> Actor {
    Actor {
        usuario: None,
        admin_plataforma: true,
        membresias: vec![],
    }
}

fn miembro_de(empresa: EmpresaId, rol: &str) -> Actor {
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

fn servicio() -> ServicioEmpresas<EnMemoria> {
    ServicioEmpresas::nuevo(EnMemoria::default())
}

// Aceptación: 001-R1
#[tokio::test]
async fn crea_una_empresa_activa_en_version_1_con_zona_de_lima() {
    let e = servicio()
        .crear(&admin(), crear("renaser", Some("20601234567")))
        .await
        .unwrap();
    assert_eq!(
        (e.estado, e.version, e.zona_horaria.as_str()),
        ("activa", Version(1), "America/Lima")
    );
}

#[tokio::test]
async fn rechaza_datos_invalidos_con_el_campo() {
    let r = servicio().crear(&admin(), crear("Mal Slug", None)).await;
    assert!(matches!(r, Err(ErrorEmpresas::DatoInvalido(d)) if d.campo == "slug"));
}

// Aceptación: 001-R6
#[tokio::test]
async fn slug_y_ruc_no_se_repiten() {
    let s = servicio();
    s.crear(&admin(), crear("renaser", Some("20601234567")))
        .await
        .unwrap();
    assert_eq!(
        s.crear(&admin(), crear("renaser", None)).await,
        Err(ErrorEmpresas::SlugRepetido)
    );
    assert_eq!(
        s.crear(&admin(), crear("otra", Some("20601234567"))).await,
        Err(ErrorEmpresas::RucRepetido)
    );
}

// Aceptación: 001-R14
#[tokio::test]
async fn editar_con_version_vieja_es_conflicto() {
    let s = servicio();
    let e = s.crear(&admin(), crear("renaser", None)).await.unwrap();
    let cambio = |v| EditarEmpresa {
        version: Version(v),
        nombre: Some("Renaser SAC".into()),
        ruc: None,
        zona_horaria: None,
    };
    let editada = s.editar(&admin(), e.id, cambio(1)).await.unwrap();
    assert_eq!(
        (editada.nombre.as_str(), editada.version),
        ("Renaser SAC", Version(2))
    );
    assert_eq!(
        s.editar(&admin(), e.id, cambio(1)).await,
        Err(ErrorEmpresas::ConflictoVersion)
    );
}

#[tokio::test]
async fn editar_sin_cambios_es_dato_invalido() {
    let s = servicio();
    let e = s.crear(&admin(), crear("renaser", None)).await.unwrap();
    let r = s
        .editar(
            &admin(),
            e.id,
            EditarEmpresa {
                version: Version(1),
                nombre: None,
                ruc: None,
                zona_horaria: None,
            },
        )
        .await;
    assert!(matches!(r, Err(ErrorEmpresas::DatoInvalido(_))));
}

#[tokio::test]
async fn suspender_dos_veces_no_cambia_la_version_la_segunda_vez() {
    let s = servicio();
    let e = s.crear(&admin(), crear("renaser", None)).await.unwrap();
    let una = s.suspender(&admin(), e.id).await.unwrap();
    let dos = s.suspender(&admin(), e.id).await.unwrap();
    assert_eq!((una.estado, una.version), ("suspendida", Version(2)));
    assert_eq!(dos.version, Version(2));
    assert_eq!(s.activar(&admin(), e.id).await.unwrap().estado, "activa");
}

#[tokio::test]
async fn lo_que_no_existe_es_no_existe() {
    let id = EmpresaId::desde(uuid::Uuid::from_u128(999));
    assert_eq!(servicio().ver(&admin(), id).await, Err(ErrorEmpresas::NoExiste));
    assert_eq!(
        servicio().suspender(&admin(), id).await,
        Err(ErrorEmpresas::NoExiste)
    );
}

// Aceptación: 001-R3
#[tokio::test]
async fn lista_por_paginas_y_filtra_por_estado() {
    let s = servicio();
    for slug in ["uno-1", "dos-2", "tres-3"] {
        s.crear(&admin(), crear(slug, None)).await.unwrap();
    }
    let filtro = |despues| FiltroEmpresas {
        estado: None,
        despues,
        limite: Limite::desde(Some(2)),
    };
    let p1 = s.listar(&admin(), filtro(None)).await.unwrap();
    assert_eq!(p1.datos.len(), 2);
    let p2 = s.listar(&admin(), filtro(p1.siguiente)).await.unwrap();
    assert_eq!((p2.datos.len(), p2.siguiente), (1, None));
    let malo = FiltroEmpresas {
        estado: Some("borrada".into()),
        despues: None,
        limite: Limite::desde(None),
    };
    assert!(matches!(
        s.listar(&admin(), malo).await,
        Err(ErrorEmpresas::DatoInvalido(_))
    ));
}

#[tokio::test]
async fn otros_modulos_ven_el_estado_publico() {
    let s = servicio();
    let e = s.crear(&admin(), crear("renaser", None)).await.unwrap();
    s.suspender(&admin(), e.id).await.unwrap();
    assert_eq!(
        s.estado(e.id).await.unwrap(),
        Some(EstadoEmpresaPublico::Suspendida)
    );
    assert_eq!(s.estado(EmpresaId::desde(uuid::Uuid::nil())).await.unwrap(), None);
}

#[tokio::test]
async fn si_el_almacen_no_responde_se_dice_no_disponible() {
    let s = ServicioEmpresas::nuevo(EnMemoria::caido());
    assert_eq!(
        s.crear(&admin(), crear("renaser", None)).await,
        Err(ErrorEmpresas::Almacen(ErrorAlmacen::NoDisponible))
    );
}

// Aceptación: 003-H2-E1, 003-H2-E2
// Seguridad: solo admin-plataforma crea y lista empresas.
#[tokio::test]
async fn solo_admin_plataforma_crea_y_lista_empresas() {
    let s = servicio();
    let alguien = miembro_de(EmpresaId::desde(uuid::Uuid::nil()), ROL_ADMINISTRADOR);
    assert_eq!(
        s.crear(&alguien, crear("renaser", None)).await,
        Err(ErrorEmpresas::SinPermiso)
    );
    let filtro = FiltroEmpresas {
        estado: None,
        despues: None,
        limite: Limite::desde(None),
    };
    assert_eq!(s.listar(&alguien, filtro).await, Err(ErrorEmpresas::SinPermiso));
}

// Aceptación: 003-H2-E3
// Seguridad: un miembro no edita su empresa y la ajena no existe.
#[tokio::test]
async fn un_miembro_ve_su_empresa_y_no_la_puede_editar_y_la_ajena_no_existe() {
    let s = servicio();
    let a = s.crear(&admin(), crear("empresa-a", None)).await.unwrap();
    let b = s.crear(&admin(), crear("empresa-b", None)).await.unwrap();
    let de_a = miembro_de(a.id, ROL_ADMINISTRADOR);
    assert!(s.ver(&de_a, a.id).await.is_ok());
    assert_eq!(s.ver(&de_a, b.id).await, Err(ErrorEmpresas::NoExiste));
    let cambio = EditarEmpresa {
        version: Version(1),
        nombre: Some("Otro".into()),
        ruc: None,
        zona_horaria: None,
    };
    assert_eq!(
        s.editar(&de_a, a.id, cambio.clone()).await,
        Err(ErrorEmpresas::SinPermiso)
    );
    assert_eq!(s.editar(&de_a, b.id, cambio).await, Err(ErrorEmpresas::NoExiste));
    assert_eq!(s.suspender(&de_a, a.id).await, Err(ErrorEmpresas::SinPermiso));
}

// Seguridad: a la gente de una empresa suspendida se le oculta todo.
#[tokio::test]
async fn una_empresa_suspendida_se_le_oculta_a_su_gente() {
    let s = servicio();
    let a = s.crear(&admin(), crear("empresa-a", None)).await.unwrap();
    s.suspender(&admin(), a.id).await.unwrap();
    assert_eq!(
        s.ver(&miembro_de(a.id, "Gerencia"), a.id).await,
        Err(ErrorEmpresas::NoExiste)
    );
    assert!(s.ver(&admin(), a.id).await.is_ok());
}
