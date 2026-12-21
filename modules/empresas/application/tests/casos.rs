//! Pruebas de los casos de uso de empresas con el almacén en memoria. Cada regla con su camino que debe fallar.

mod comun;

use comun::EnMemoria;
use empresas_api::{ConsultaEmpresas, EstadoEmpresaPublico};
use empresas_application::{
    ComandosEmpresas, ConsultasEmpresas, CrearEmpresa, EditarEmpresa, ErrorEmpresas, FiltroEmpresas,
    ServicioComandosEmpresas, ServicioConsultasEmpresas,
};
use kernel::{
    Actor, Autor, EmpresaId, ErrorAlmacen, Limite, Membresia, ROL_ADMINISTRADOR, UsuarioId, Version,
};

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
            permisos: vec![],
            marcas: None,
            activa: true,
        }],
    }
}

/// Los dos lados sobre el mismo almacén en memoria: `c` cambia datos (comandos) y `q` solo lee (consultas).
struct Sistema {
    c: ServicioComandosEmpresas<EnMemoria>,
    q: ServicioConsultasEmpresas<EnMemoria>,
}

impl Sistema {
    fn sobre(almacen: EnMemoria) -> Self {
        Self {
            c: ServicioComandosEmpresas::nuevo(almacen.clone()),
            q: ServicioConsultasEmpresas::nuevo(almacen),
        }
    }
}

fn servicio() -> Sistema {
    Sistema::sobre(EnMemoria::default())
}

// Aceptación: 001-R1
#[tokio::test]
async fn crea_una_empresa_activa_en_version_1_con_zona_de_lima() {
    let e = servicio()
        .c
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
    let r = servicio().c.crear(&admin(), crear("Mal Slug", None)).await;
    assert!(matches!(r, Err(ErrorEmpresas::DatoInvalido(d)) if d.campo == "slug"));
}

// Aceptación: 001-R6
#[tokio::test]
async fn slug_y_ruc_no_se_repiten() {
    let s = servicio();
    s.c.crear(&admin(), crear("renaser", Some("20601234567")))
        .await
        .unwrap();
    assert_eq!(
        s.c.crear(&admin(), crear("renaser", None)).await,
        Err(ErrorEmpresas::SlugRepetido)
    );
    assert_eq!(
        s.c.crear(&admin(), crear("otra", Some("20601234567"))).await,
        Err(ErrorEmpresas::RucRepetido)
    );
}

// Aceptación: 001-R14
#[tokio::test]
async fn editar_con_version_vieja_es_conflicto() {
    let s = servicio();
    let e = s.c.crear(&admin(), crear("renaser", None)).await.unwrap();
    let cambio = |v| EditarEmpresa {
        version: Version(v),
        nombre: Some("Renaser SAC".into()),
        ruc: None,
        zona_horaria: None,
    };
    let editada = s.c.editar(&admin(), e.id, cambio(1)).await.unwrap();
    assert_eq!(
        (editada.nombre.as_str(), editada.version),
        ("Renaser SAC", Version(2))
    );
    assert_eq!(
        s.c.editar(&admin(), e.id, cambio(1)).await,
        Err(ErrorEmpresas::ConflictoVersion)
    );
}

#[tokio::test]
async fn editar_sin_cambios_es_dato_invalido() {
    let s = servicio();
    let e = s.c.crear(&admin(), crear("renaser", None)).await.unwrap();
    let r =
        s.c.editar(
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
    let e = s.c.crear(&admin(), crear("renaser", None)).await.unwrap();
    let una = s.c.suspender(&admin(), e.id).await.unwrap();
    let dos = s.c.suspender(&admin(), e.id).await.unwrap();
    assert_eq!((una.estado, una.version), ("suspendida", Version(2)));
    assert_eq!(dos.version, Version(2));
    assert_eq!(s.c.activar(&admin(), e.id).await.unwrap().estado, "activa");
}

#[tokio::test]
async fn lo_que_no_existe_es_no_existe() {
    let id = EmpresaId::desde(uuid::Uuid::from_u128(999));
    assert_eq!(servicio().q.ver(&admin(), id).await, Err(ErrorEmpresas::NoExiste));
    assert_eq!(
        servicio().c.suspender(&admin(), id).await,
        Err(ErrorEmpresas::NoExiste)
    );
    // Con datos inválidos, lo que no existe sigue siendo 404, no 422.
    let invalida = EditarEmpresa {
        version: Version(1),
        nombre: Some(String::new()),
        ruc: None,
        zona_horaria: None,
    };
    assert_eq!(
        servicio().c.editar(&admin(), id, invalida).await,
        Err(ErrorEmpresas::NoExiste)
    );
}

// Aceptación: 001-R3
#[tokio::test]
async fn lista_por_paginas_y_filtra_por_estado() {
    let s = servicio();
    for slug in ["uno-1", "dos-2", "tres-3"] {
        s.c.crear(&admin(), crear(slug, None)).await.unwrap();
    }
    let filtro = |despues| FiltroEmpresas {
        estado: None,
        despues,
        limite: Limite::desde(Some(2)),
    };
    let p1 = s.q.listar(&admin(), filtro(None)).await.unwrap();
    assert_eq!(p1.datos.len(), 2);
    let p2 = s.q.listar(&admin(), filtro(p1.siguiente)).await.unwrap();
    assert_eq!((p2.datos.len(), p2.siguiente), (1, None));
    let malo = FiltroEmpresas {
        estado: Some("borrada".into()),
        despues: None,
        limite: Limite::desde(None),
    };
    assert!(matches!(
        s.q.listar(&admin(), malo).await,
        Err(ErrorEmpresas::DatoInvalido(_))
    ));
}

#[tokio::test]
async fn otros_modulos_ven_el_estado_publico() {
    let s = servicio();
    let e = s.c.crear(&admin(), crear("renaser", None)).await.unwrap();
    s.c.suspender(&admin(), e.id).await.unwrap();
    assert_eq!(
        s.q.estado(e.id).await.unwrap(),
        Some(EstadoEmpresaPublico::Suspendida)
    );
    assert_eq!(
        s.q.estado(EmpresaId::desde(uuid::Uuid::nil())).await.unwrap(),
        None
    );
}

#[tokio::test]
async fn otros_modulos_piden_la_zona_horaria_de_la_empresa() {
    let s = servicio();
    // Sin zona pedida, la de por defecto; con una pedida, esa.
    let por_defecto = s.c.crear(&admin(), crear("renaser", None)).await.unwrap();
    assert_eq!(
        s.q.zona_horaria(por_defecto.id).await.unwrap().as_deref(),
        Some("America/Lima")
    );
    let con_zona = CrearEmpresa {
        zona_horaria: Some("America/Bogota".into()),
        ..crear("kelin", None)
    };
    let bogota = s.c.crear(&admin(), con_zona).await.unwrap();
    assert_eq!(
        s.q.zona_horaria(bogota.id).await.unwrap().as_deref(),
        Some("America/Bogota")
    );
    // Una empresa que no existe no tiene zona.
    assert_eq!(
        s.q.zona_horaria(EmpresaId::desde(uuid::Uuid::nil()))
            .await
            .unwrap(),
        None
    );
}

#[tokio::test]
async fn otros_modulos_recorren_todas_las_empresas_por_paginas_de_ids() {
    let s = servicio();
    let mut creadas = Vec::new();
    for slug in ["uno-1", "dos-2", "tres-3", "cuatro-4", "cinco-5"] {
        creadas.push(s.c.crear(&admin(), crear(slug, None)).await.unwrap().id);
    }
    s.c.suspender(&admin(), creadas[1]).await.unwrap();
    // Páginas de 2: 2 + 2 + 1, sin repetir ni saltar, y la suspendida también viene.
    let mut vistas = Vec::new();
    let mut despues = None;
    loop {
        let pagina = s.q.ids(despues, Limite::desde(Some(2))).await.unwrap();
        assert!(pagina.len() <= 2);
        vistas.extend(pagina.iter().copied());
        if pagina.len() < 2 {
            break;
        }
        despues = pagina.last().copied();
    }
    assert_eq!(vistas, creadas);
}

#[tokio::test]
async fn otros_modulos_piden_el_nombre_de_la_empresa() {
    let s = servicio();
    let e = s.c.crear(&admin(), crear("renaser", None)).await.unwrap();
    assert_eq!(s.q.nombre(e.id).await.unwrap(), Some(e.nombre));
    assert_eq!(
        s.q.nombre(EmpresaId::desde(uuid::Uuid::nil())).await.unwrap(),
        None
    );
}

#[tokio::test]
async fn si_el_almacen_no_responde_se_dice_no_disponible() {
    let s = Sistema::sobre(EnMemoria::caido());
    assert_eq!(
        s.c.crear(&admin(), crear("renaser", None)).await,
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
        s.c.crear(&alguien, crear("renaser", None)).await,
        Err(ErrorEmpresas::SinPermiso)
    );
    let filtro = FiltroEmpresas {
        estado: None,
        despues: None,
        limite: Limite::desde(None),
    };
    assert_eq!(s.q.listar(&alguien, filtro).await, Err(ErrorEmpresas::SinPermiso));
}

// Aceptación: 003-H2-E3
// Seguridad: un miembro no edita su empresa y la ajena no existe.
#[tokio::test]
async fn un_miembro_ve_su_empresa_y_no_la_puede_editar_y_la_ajena_no_existe() {
    let s = servicio();
    let a = s.c.crear(&admin(), crear("empresa-a", None)).await.unwrap();
    let b = s.c.crear(&admin(), crear("empresa-b", None)).await.unwrap();
    let de_a = miembro_de(a.id, ROL_ADMINISTRADOR);
    assert!(s.q.ver(&de_a, a.id).await.is_ok());
    assert_eq!(s.q.ver(&de_a, b.id).await, Err(ErrorEmpresas::NoExiste));
    let cambio = EditarEmpresa {
        version: Version(1),
        nombre: Some("Otro".into()),
        ruc: None,
        zona_horaria: None,
    };
    assert_eq!(
        s.c.editar(&de_a, a.id, cambio.clone()).await,
        Err(ErrorEmpresas::SinPermiso)
    );
    assert_eq!(
        s.c.editar(&de_a, b.id, cambio).await,
        Err(ErrorEmpresas::NoExiste)
    );
    assert_eq!(s.c.suspender(&de_a, a.id).await, Err(ErrorEmpresas::SinPermiso));
}

// Seguridad: a la gente de una empresa suspendida se le oculta todo.
#[tokio::test]
async fn una_empresa_suspendida_se_le_oculta_a_su_gente() {
    let s = servicio();
    let a = s.c.crear(&admin(), crear("empresa-a", None)).await.unwrap();
    s.c.suspender(&admin(), a.id).await.unwrap();
    assert_eq!(
        s.q.ver(&miembro_de(a.id, "Gerencia"), a.id).await,
        Err(ErrorEmpresas::NoExiste)
    );
    assert!(s.q.ver(&admin(), a.id).await.is_ok());
}

/// Un admin-plataforma que además es una persona del CRM, para ver quién queda como autor de lo anotado.
fn admin_persona() -> Actor {
    Actor {
        usuario: Some(UsuarioId::desde(uuid::Uuid::from_u128(77))),
        ..admin()
    }
}

fn cambio_de_nombre(version: i32) -> EditarEmpresa {
    EditarEmpresa {
        version: Version(version),
        nombre: Some("Renaser SAC".into()),
        ruc: None,
        zona_horaria: None,
    }
}

// Aceptación: 013-R9
#[tokio::test]
async fn cada_comando_le_pasa_al_almacen_al_autor_del_actor() {
    let almacen = EnMemoria::default();
    let s = Sistema::sobre(almacen.clone());
    let actor = admin_persona();
    let e = s.c.crear(&actor, crear("renaser", None)).await.unwrap();
    s.c.editar(&actor, e.id, cambio_de_nombre(1)).await.unwrap();
    s.c.suspender(&actor, e.id).await.unwrap();
    s.c.activar(&actor, e.id).await.unwrap();
    let autor = Autor::equipo(&actor);
    assert_eq!(autor.usuario(), actor.usuario);
    assert_eq!(
        almacen.anotadas(),
        [
            ("crear", autor.clone()),
            ("editar", autor.clone()),
            ("suspender", autor.clone()),
            ("activar", autor)
        ]
    );
}

// Aceptación: 013-R9
#[tokio::test]
async fn lo_que_falla_o_se_niega_no_deja_nada_anotado() {
    let almacen = EnMemoria::default();
    let s = Sistema::sobre(almacen.clone());
    let e = s.c.crear(&admin_persona(), crear("renaser", None)).await.unwrap();
    let de_la_empresa = miembro_de(e.id, ROL_ADMINISTRADOR);
    // Slug repetido, versión vieja, dato inválido, sin permiso y empresa que no existe: ninguno anota.
    assert!(s.c.crear(&admin(), crear("renaser", None)).await.is_err());
    assert!(s.c.editar(&admin(), e.id, cambio_de_nombre(9)).await.is_err());
    assert!(s.c.crear(&admin(), crear("Mal Slug", None)).await.is_err());
    assert!(s.c.suspender(&de_la_empresa, e.id).await.is_err());
    assert!(
        s.c.activar(&admin(), EmpresaId::desde(uuid::Uuid::from_u128(999)))
            .await
            .is_err()
    );
    assert_eq!(almacen.anotadas().len(), 1, "solo la creación del principio");
}

// Aceptación: 013-R9
#[tokio::test]
async fn repetir_un_estado_no_anota_otra_vez_porque_no_cambio_nada() {
    let almacen = EnMemoria::default();
    let s = Sistema::sobre(almacen.clone());
    let e = s.c.crear(&admin(), crear("renaser", None)).await.unwrap();
    s.c.suspender(&admin(), e.id).await.unwrap();
    s.c.suspender(&admin(), e.id).await.unwrap();
    s.c.activar(&admin(), e.id).await.unwrap();
    let acciones: Vec<_> = almacen.anotadas().into_iter().map(|(a, _)| a).collect();
    assert_eq!(acciones, ["crear", "suspender", "activar"]);
}

// Aceptación: 013-R9
#[tokio::test]
async fn editar_pidiendo_lo_mismo_no_anota_nada_pero_editar_algo_si() {
    let almacen = EnMemoria::default();
    let s = Sistema::sobre(almacen.clone());
    let e = s.c.crear(&admin(), crear("renaser", None)).await.unwrap();
    // Mismo nombre que ya tenía: la versión sube a 2 y no hay nada que anotar.
    let mismo = EditarEmpresa {
        nombre: Some("Renaser".into()),
        ..cambio_de_nombre(1)
    };
    assert_eq!(
        s.c.editar(&admin(), e.id, mismo).await.unwrap().version,
        Version(2)
    );
    assert_eq!(almacen.anotadas().len(), 1, "solo la creación");
    s.c.editar(&admin(), e.id, cambio_de_nombre(2)).await.unwrap();
    let acciones: Vec<_> = almacen.anotadas().into_iter().map(|(a, _)| a).collect();
    assert_eq!(acciones, ["crear", "editar"]);
}
