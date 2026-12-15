//! Pruebas de los casos de uso de empresas con el almacén en memoria. Cada regla con su camino que debe fallar.

mod comun;

use comun::EnMemoria;
use empresas_api::{ConsultaEmpresas, EstadoEmpresaPublico};
use empresas_application::{
    CasosEmpresas, CrearEmpresa, EditarEmpresa, ErrorEmpresas, FiltroEmpresas, ServicioEmpresas,
};
use kernel::{EmpresaId, ErrorAlmacen, Limite, Version};

fn crear(slug: &str, ruc: Option<&str>) -> CrearEmpresa {
    CrearEmpresa {
        nombre: "Renaser".into(),
        slug: slug.into(),
        ruc: ruc.map(Into::into),
        zona_horaria: None,
    }
}

fn servicio() -> ServicioEmpresas<EnMemoria> {
    ServicioEmpresas::nuevo(EnMemoria::default())
}

#[tokio::test]
async fn crea_una_empresa_activa_en_version_1_con_zona_de_lima() {
    let e = servicio()
        .crear(crear("renaser", Some("20601234567")))
        .await
        .unwrap();
    assert_eq!(
        (e.estado, e.version, e.zona_horaria.as_str()),
        ("activa", Version(1), "America/Lima")
    );
}

#[tokio::test]
async fn rechaza_datos_invalidos_con_el_campo() {
    let r = servicio().crear(crear("Mal Slug", None)).await;
    assert!(matches!(r, Err(ErrorEmpresas::DatoInvalido(d)) if d.campo == "slug"));
}

#[tokio::test]
async fn slug_y_ruc_no_se_repiten() {
    let s = servicio();
    s.crear(crear("renaser", Some("20601234567"))).await.unwrap();
    assert_eq!(
        s.crear(crear("renaser", None)).await,
        Err(ErrorEmpresas::SlugRepetido)
    );
    assert_eq!(
        s.crear(crear("otra", Some("20601234567"))).await,
        Err(ErrorEmpresas::RucRepetido)
    );
}

#[tokio::test]
async fn editar_con_version_vieja_es_conflicto() {
    let s = servicio();
    let e = s.crear(crear("renaser", None)).await.unwrap();
    let cambio = |v| EditarEmpresa {
        version: Version(v),
        nombre: Some("Renaser SAC".into()),
        ruc: None,
        zona_horaria: None,
    };
    let editada = s.editar(e.id, cambio(1)).await.unwrap();
    assert_eq!(
        (editada.nombre.as_str(), editada.version),
        ("Renaser SAC", Version(2))
    );
    assert_eq!(
        s.editar(e.id, cambio(1)).await,
        Err(ErrorEmpresas::ConflictoVersion)
    );
}

#[tokio::test]
async fn editar_sin_cambios_es_dato_invalido() {
    let s = servicio();
    let e = s.crear(crear("renaser", None)).await.unwrap();
    let r = s
        .editar(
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
    let e = s.crear(crear("renaser", None)).await.unwrap();
    let una = s.suspender(e.id).await.unwrap();
    let dos = s.suspender(e.id).await.unwrap();
    assert_eq!((una.estado, una.version), ("suspendida", Version(2)));
    assert_eq!(dos.version, Version(2));
    assert_eq!(s.activar(e.id).await.unwrap().estado, "activa");
}

#[tokio::test]
async fn lo_que_no_existe_es_no_existe() {
    let id = EmpresaId::desde(uuid::Uuid::from_u128(999));
    assert_eq!(servicio().ver(id).await, Err(ErrorEmpresas::NoExiste));
    assert_eq!(servicio().suspender(id).await, Err(ErrorEmpresas::NoExiste));
}

#[tokio::test]
async fn lista_por_paginas_y_filtra_por_estado() {
    let s = servicio();
    for slug in ["uno-1", "dos-2", "tres-3"] {
        s.crear(crear(slug, None)).await.unwrap();
    }
    let filtro = |despues| FiltroEmpresas {
        estado: None,
        despues,
        limite: Limite::desde(Some(2)),
    };
    let p1 = s.listar(filtro(None)).await.unwrap();
    assert_eq!(p1.datos.len(), 2);
    let p2 = s.listar(filtro(p1.siguiente)).await.unwrap();
    assert_eq!((p2.datos.len(), p2.siguiente), (1, None));
    let malo = FiltroEmpresas {
        estado: Some("borrada".into()),
        despues: None,
        limite: Limite::desde(None),
    };
    assert!(matches!(
        s.listar(malo).await,
        Err(ErrorEmpresas::DatoInvalido(_))
    ));
}

#[tokio::test]
async fn otros_modulos_ven_el_estado_publico() {
    let s = servicio();
    let e = s.crear(crear("renaser", None)).await.unwrap();
    s.suspender(e.id).await.unwrap();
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
        s.crear(crear("renaser", None)).await,
        Err(ErrorEmpresas::Almacen(ErrorAlmacen::NoDisponible))
    );
}
