//! Pruebas de los comandos de Studios con dobles: pedir (041-R1, R2, R5), registrar material (R4), cancelar, aprobar y devolver
//! (R10), perfil (R12) y auditoría (R14). Cada una trae su camino que debe fallar.

#![allow(clippy::unwrap_used)]

mod doble;

use doble::*;
use kernel::Permiso;
use studios_application::ports::inbound::*;
use studios_application::use_cases::ServicioComandos;
use time::Duration;
use uuid::Uuid;

type Servicio = ServicioComandos<Mundo, Mundo, Mundo, Mundo, Mundo, Mundo, Mundo, Pasos, Mundo>;

/// Los comandos sobre un mundo.
fn servicio(m: &Mundo) -> Servicio {
    ServicioComandos::nuevo(
        m.clone(),
        m.clone(),
        m.clone(),
        m.clone(),
        m.clone(),
        m.clone(),
        m.clone(),
        Pasos::default(),
        m.clone(),
    )
}

/// Un pedido válido de la marca de pruebas con esa clave.
fn pedido(clave: &str) -> DatosPedido {
    DatosPedido {
        marca: marca(),
        modo: "reels".into(),
        formato: "vertical".into(),
        orden: "Un reel de bienvenida".into(),
        duracion_ms: 30_000,
        presupuesto_tokens: None,
        materiales: vec![MATERIAL],
        clave: clave.into(),
    }
}

const PEDIR: [Permiso; 1] = [Permiso::StudiosPedir];
const APROBAR: [Permiso; 2] = [Permiso::StudiosVer, Permiso::StudiosAprobar];

#[tokio::test]
async fn repetir_el_pedido_con_la_misma_clave_devuelve_la_misma_produccion() {
    // Aceptación: 041-R1
    let m = Mundo::con_material();
    let s = servicio(&m);
    let a = s.pedir(&actor(&PEDIR), empresa(), pedido("k1")).await.unwrap();
    let b = s.pedir(&actor(&PEDIR), empresa(), pedido("k1")).await.unwrap();
    assert!(a.nueva && !b.nueva);
    assert_eq!(a.id, b.id);
    assert_eq!(m.0.lock().unwrap().producciones.len(), 1);
    assert_eq!(a.estado, "pendiente");
    let c = s.pedir(&actor(&PEDIR), empresa(), pedido("k2")).await.unwrap();
    assert_ne!(a.id, c.id, "otra clave es otra producción");
}

#[tokio::test]
async fn sin_permiso_no_se_pide_y_una_marca_ajena_o_archivada_se_trata_como_corresponde() {
    // Aceptación: 041-R2
    let m = Mundo::con_material();
    let s = servicio(&m);
    assert_eq!(
        s.pedir(&actor(&[Permiso::StudiosVer]), empresa(), pedido("k"))
            .await,
        Err(ErrorStudios::SinPermiso)
    );
    m.0.lock().unwrap().marcas_visibles = Some(vec![OTRA_MARCA]);
    assert_eq!(
        s.pedir(&actor(&PEDIR), empresa(), pedido("k")).await,
        Err(ErrorStudios::NoExiste),
        "la marca que no ve"
    );
    m.0.lock().unwrap().marcas_visibles = None;
    m.0.lock().unwrap().archivadas.push(MARCA);
    assert_eq!(
        s.pedir(&actor(&PEDIR), empresa(), pedido("k")).await,
        Err(ErrorStudios::MarcaArchivada)
    );
    let de_otra = kernel::EmpresaId::desde(Uuid::from_u128(0xFF));
    assert_eq!(
        s.pedir(&actor(&PEDIR), de_otra, pedido("k")).await,
        Err(ErrorStudios::Oculto)
    );
    assert!(m.0.lock().unwrap().producciones.is_empty());
}

#[tokio::test]
async fn un_material_sin_permiso_de_uso_o_vencido_no_deja_pedir() {
    // Aceptación: 041-R5
    let m = Mundo::con_material();
    let s = servicio(&m);
    m.cambiar_permiso(MATERIAL, false, None);
    assert_eq!(
        s.pedir(&actor(&PEDIR), empresa(), pedido("k")).await,
        Err(ErrorStudios::SinPermisoDeUso(MATERIAL))
    );
    m.cambiar_permiso(MATERIAL, true, Some(hora() - Duration::days(1)));
    assert_eq!(
        s.pedir(&actor(&PEDIR), empresa(), pedido("k")).await,
        Err(ErrorStudios::SinPermisoDeUso(MATERIAL))
    );
    m.cambiar_permiso(MATERIAL, true, Some(hora() + Duration::days(1)));
    assert!(s.pedir(&actor(&PEDIR), empresa(), pedido("k")).await.is_ok());
}

#[tokio::test]
async fn el_modo_la_duracion_y_el_material_ajeno_se_validan() {
    let m = Mundo::con_material();
    let s = servicio(&m);
    let mut p = pedido("k");
    p.modo = "inventado".into();
    assert!(matches!(
        s.pedir(&actor(&PEDIR), empresa(), p).await,
        Err(ErrorStudios::Invalido { campo: "modo", .. })
    ));
    let mut p = pedido("k");
    p.duracion_ms = 10;
    assert!(matches!(
        s.pedir(&actor(&PEDIR), empresa(), p).await,
        Err(ErrorStudios::Invalido {
            campo: "duracion_ms",
            ..
        })
    ));
    let mut p = pedido("k");
    p.materiales = vec![Uuid::from_u128(0xDEAD)];
    assert_eq!(
        s.pedir(&actor(&PEDIR), empresa(), p).await,
        Err(ErrorStudios::NoExiste)
    );
}

#[tokio::test]
async fn el_mismo_archivo_no_se_registra_dos_veces_y_una_ruta_que_sale_se_rechaza() {
    // Aceptación: 041-R4
    let m = Mundo::default();
    let s = servicio(&m);
    let nuevo = |ruta: &str| DatosMaterialNuevo {
        marca: marca(),
        ruta: ruta.into(),
        con_permiso_uso: true,
        permiso_vence_en: None,
    };
    let a = s
        .registrar_material(&actor(&PEDIR), empresa(), nuevo("cursos/uno.mp4"))
        .await
        .unwrap();
    let b = s
        .registrar_material(&actor(&PEDIR), empresa(), nuevo("cursos/copia.mp4"))
        .await
        .unwrap();
    assert!(a.nuevo && !b.nuevo, "misma huella, mismo archivo");
    assert_eq!(a.id, b.id);
    for mala in [
        "../secreto.mp4",
        "/etc/passwd",
        "a/../../b.mp4",
        "enlace/fuera.mp4",
    ] {
        let r = s.registrar_material(&actor(&PEDIR), empresa(), nuevo(mala)).await;
        assert!(
            matches!(r, Err(ErrorStudios::Invalido { campo: "ruta", .. })),
            "{mala}: {r:?}"
        );
    }
    assert_eq!(m.0.lock().unwrap().materiales.len(), 1);
}

/// Deja una producción en revisión y devuelve su id.
async fn en_revision(m: &Mundo) -> Uuid {
    let id = m.producir("orden", 30_000);
    let mut g = m.produccion(id).guardada().clone();
    g.estado = studios_domain::Estado::Revision;
    g.etapa = studios_domain::Etapa::Revision;
    g.ruta_video = Some("e/p/1.mp4".into());
    m.0.lock()
        .unwrap()
        .producciones
        .iter_mut()
        .filter(|p| p.id() == id)
        .for_each(|p| *p = studios_domain::Produccion::restaurar(g.clone()));
    id
}

#[tokio::test]
async fn aprobar_y_devolver_exigen_el_permiso_la_version_y_dejan_auditoria() {
    // Aceptación: 041-R10
    let m = Mundo::con_material();
    let s = servicio(&m);
    let id = en_revision(&m).await;
    assert_eq!(
        s.aprobar(&actor(&PEDIR), empresa(), id, 1).await,
        Err(ErrorStudios::SinPermiso)
    );
    assert!(matches!(
        s.aprobar(&actor(&APROBAR), empresa(), id, 7).await,
        Err(ErrorStudios::Conflicto("version", _))
    ));
    let r = s
        .devolver(&actor(&APROBAR), empresa(), id, 1, "más corto".into())
        .await
        .unwrap();
    assert_eq!(r.estado, "pendiente");
    assert_eq!(m.produccion(id).nota(), Some("más corto"));
    assert_eq!(m.0.lock().unwrap().revisiones[0].decision, "devuelta");
    let otra = en_revision(&m).await;
    assert_eq!(
        s.aprobar(&actor(&APROBAR), empresa(), otra, 1)
            .await
            .unwrap()
            .estado,
        "lista"
    );
    assert!(
        matches!(
            s.aprobar(&actor(&APROBAR), empresa(), otra, 2).await,
            Err(ErrorStudios::Conflicto(..))
        ),
        "ya no está en revisión"
    );
    // Aceptación: 041-R14
    assert_eq!(m.auditorias("devolver_produccion"), 1);
    assert_eq!(m.auditorias("aprobar_produccion"), 1);
}

#[tokio::test]
async fn cancelar_deja_auditoria_y_no_se_cancela_lo_ajeno() {
    // Aceptación: 041-R14
    let m = Mundo::con_material();
    let s = servicio(&m);
    let id = m.producir("orden", 30_000);
    m.0.lock().unwrap().marcas_visibles = Some(vec![OTRA_MARCA]);
    assert_eq!(
        s.cancelar(&actor(&PEDIR), empresa(), id).await,
        Err(ErrorStudios::NoExiste),
        "de una marca que no ve"
    );
    m.0.lock().unwrap().marcas_visibles = None;
    assert_eq!(
        s.cancelar(&actor(&PEDIR), empresa(), id).await.unwrap().estado,
        "cancelada"
    );
    assert_eq!(m.auditorias("cancelar_produccion"), 1);
    assert!(matches!(
        s.cancelar(&actor(&PEDIR), empresa(), id).await,
        Err(ErrorStudios::Conflicto(..))
    ));
    let pedir_auditado = servicio(&m).pedir(&actor(&PEDIR), empresa(), pedido("z")).await;
    assert!(pedir_auditado.is_ok());
    assert_eq!(m.auditorias("pedir_produccion"), 1);
}

#[tokio::test]
async fn el_perfil_de_marca_se_guarda_con_su_version() {
    // Aceptación: 041-R12
    let m = Mundo::default();
    let s = servicio(&m);
    let admin = actor(&[Permiso::MarcasManejar]);
    let perfil = |version| DatosPerfil {
        publico: "Contadores".into(),
        voz: "Cercana".into(),
        paleta: String::new(),
        tipografia: String::new(),
        ofertas: String::new(),
        referencias: String::new(),
        version,
    };
    s.guardar_perfil(&admin, empresa(), marca(), perfil(0))
        .await
        .unwrap();
    assert!(matches!(
        s.guardar_perfil(&admin, empresa(), marca(), perfil(0)).await,
        Err(ErrorStudios::Conflicto("version", _))
    ));
    s.guardar_perfil(&admin, empresa(), marca(), perfil(1))
        .await
        .unwrap();
    assert_eq!(
        s.guardar_perfil(&actor(&PEDIR), empresa(), marca(), perfil(2))
            .await,
        Err(ErrorStudios::SinPermiso)
    );
}

#[tokio::test]
async fn la_misma_clave_con_otro_pedido_es_conflicto_y_repetir_responde_el_estado_real() {
    // Aceptación: 041-R1
    // Seguridad: repetir una clave con otros datos no devuelve el id de otra producción
    let m = Mundo::con_material();
    let s = servicio(&m);
    let primera = s.pedir(&actor(&PEDIR), empresa(), pedido("k")).await.unwrap();
    let mut otro = pedido("k");
    otro.orden = "Una orden completamente distinta".into();
    assert!(matches!(
        s.pedir(&actor(&PEDIR), empresa(), otro).await,
        Err(ErrorStudios::Conflicto("clave_reutilizada", _))
    ));
    let mut otra_marca = pedido("k");
    otra_marca.marca = kernel::MarcaId::desde(OTRA_MARCA);
    assert!(
        s.pedir(&actor(&PEDIR), empresa(), otra_marca).await.is_err(),
        "otra marca no recibe el id de la primera"
    );
    s.cancelar(&actor(&PEDIR), empresa(), primera.id).await.unwrap();
    let repetida = s.pedir(&actor(&PEDIR), empresa(), pedido("k")).await.unwrap();
    assert_eq!(
        (repetida.id, repetida.estado, repetida.nueva),
        (primera.id, "cancelada", false)
    );
}
