//! Los casos de uso de canales de redes con dobles en memoria (spec 026): el permiso `chats:administrar`, la empresa activa, los
//! datos válidos, la marca de la empresa, la cuenta única, la versión y que uno de WhatsApp no se edite aquí. Cada regla tiene su
//! camino que falla. Las pruebas de PostgreSQL y de HTTP están en `apps/api/tests/canales.rs`.
#![allow(clippy::unwrap_used, clippy::panic)]

mod comun;

use comun::{ANA, EMPRESA, LINEA, Mundo, OTRA_EMPRESA, actor, atiende};
use conversaciones_api::{EstadoCanal, Plataforma};
use conversaciones_application::ports::outbound::EstadoEmpresa;
use conversaciones_application::{
    AdministrarChats, CambiarCanal, CanalVista, ConsultasChats, DatosCanal, ErrorChats, FiltroDeCanales,
    ServicioAdministracionChats, ServicioConsultasChats,
};
use kernel::{Actor, CanalId, MarcaId, Permiso, Version};
use uuid::Uuid;

const MARCA: MarcaId = MarcaId::desde(Uuid::from_u128(0xA1));
const OTRA_MARCA: MarcaId = MarcaId::desde(Uuid::from_u128(0xA2));

fn administrador() -> Actor {
    actor(ANA, &[Permiso::ChatsAdministrar, Permiso::ChatsVer])
}

fn servicio(m: &Mundo) -> ServicioAdministracionChats<Mundo, Mundo, Mundo> {
    m.con(|d| {
        d.marcas.push((EMPRESA, MARCA));
        d.marcas.push((OTRA_EMPRESA, OTRA_MARCA));
    });
    ServicioAdministracionChats::nuevo(m.clone(), m.clone(), m.clone())
}

fn datos(id_externo: &str) -> DatosCanal {
    DatosCanal {
        plataforma: "facebook".into(),
        nombre: "Escuela".into(),
        id_externo: id_externo.into(),
        marca_id: Some(MARCA),
        requiere_autorizacion: false,
    }
}

fn cambios(version: i32) -> CambiarCanal {
    CambiarCanal {
        version: Version(version),
        nombre: Some("Nuevo".into()),
        marca_id: None,
        estado: None,
        requiere_autorizacion: None,
    }
}

fn campo(e: ErrorChats) -> &'static str {
    match e {
        ErrorChats::DatoInvalido(d) => d.campo,
        otro => panic!("se esperaba un dato inválido y llegó {otro:?}"),
    }
}

/// Un actor de la plataforma: ve y administra cualquier empresa.
fn admin_plataforma() -> Actor {
    Actor {
        usuario: None,
        admin_plataforma: true,
        membresias: vec![],
    }
}

#[tokio::test]
async fn una_cuenta_de_otra_empresa_no_le_cuenta_nada_al_administrador_y_si_a_admin_plataforma() {
    // Aceptación: 026-A26
    // Seguridad: lo ajeno no se cuenta al Administrador (issue #28).
    let m = Mundo::nuevo();
    let s = servicio(&m);
    // La cuenta ya es de la otra empresa.
    m.con(|d| {
        d.canales.push((
            OTRA_EMPRESA,
            CanalVista {
                id: CanalId::desde(Uuid::from_u128(0x99)),
                marca_id: None,
                plataforma: Plataforma::Facebook,
                nombre: "Ajena".into(),
                id_externo: "ajena".into(),
                estado: EstadoCanal::Conectado,
                requiere_autorizacion: false,
                integracion_id: None,
                cuenta_anuncios_id: None,
                version: Version(1),
            },
        ));
    });
    // El Administrador recibe el genérico: nada dice que existe en otra empresa.
    assert_eq!(
        s.crear_canal(&administrador(), EMPRESA, datos("ajena"))
            .await
            .unwrap_err(),
        ErrorChats::AltaNoDisponible
    );
    // Admin-plataforma sí recibe el motivo real.
    assert_eq!(
        s.crear_canal(&admin_plataforma(), EMPRESA, datos("ajena"))
            .await
            .unwrap_err(),
        ErrorChats::EnOtraEmpresa("id_externo")
    );
    // La de SU empresa sigue siendo «ya existe», para los dos.
    s.crear_canal(&administrador(), EMPRESA, datos("mia"))
        .await
        .unwrap();
    for quien in [administrador(), admin_plataforma()] {
        assert_eq!(
            s.crear_canal(&quien, EMPRESA, datos("mia")).await.unwrap_err(),
            ErrorChats::YaExiste("id_externo")
        );
    }
}

#[tokio::test]
async fn crear_un_canal_valida_la_marca_la_plataforma_y_la_cuenta() {
    // Aceptación: 026-A2, 026-A4, 026-A5, 026-A6
    let m = Mundo::nuevo();
    let s = servicio(&m);
    let a = administrador();
    let c = s.crear_canal(&a, EMPRESA, datos("1")).await.unwrap();
    assert_eq!(
        (c.plataforma, c.estado, c.version),
        (Plataforma::Facebook, EstadoCanal::Conectado, Version(1))
    );
    assert_eq!(c.marca_id, Some(MARCA));
    assert_eq!(m.auditoria(), vec![("equipo", "crear")]);
    // La misma cuenta: ya existe; en otra plataforma, no.
    assert_eq!(
        s.crear_canal(&a, EMPRESA, datos("1")).await.unwrap_err(),
        ErrorChats::YaExiste("id_externo")
    );
    let mut ig = datos("1");
    ig.plataforma = "instagram".into();
    s.crear_canal(&a, EMPRESA, ig).await.unwrap();
    // WhatsApp o una red que no existe: dato inválido de `plataforma`.
    for p in ["whatsapp", "youtube"] {
        let mut d = datos("2");
        d.plataforma = p.into();
        assert_eq!(
            campo(s.crear_canal(&a, EMPRESA, d).await.unwrap_err()),
            "plataforma"
        );
    }
    // Una marca de otra empresa o inexistente: dato inválido de `marca_id`.
    for marca in [OTRA_MARCA, MarcaId::desde(Uuid::from_u128(0xFF))] {
        let mut d = datos("3");
        d.marca_id = Some(marca);
        assert_eq!(
            campo(s.crear_canal(&a, EMPRESA, d).await.unwrap_err()),
            "marca_id"
        );
    }
    assert_eq!(m.con(|d| d.canales.len()), 2, "lo rechazado no se guardó");
}

#[tokio::test]
async fn editar_un_canal_usa_la_version_y_no_toca_uno_de_whatsapp() {
    // Aceptación: 026-A7, 026-A8, 026-A9, 026-A10
    let m = Mundo::nuevo();
    let s = servicio(&m);
    let a = administrador();
    let c = s.crear_canal(&a, EMPRESA, datos("1")).await.unwrap();
    let mut todo = cambios(1);
    todo.marca_id = Some(None);
    todo.estado = Some("desconectado".into());
    todo.requiere_autorizacion = Some(true);
    let e = s.editar_canal(&a, EMPRESA, c.id, todo).await.unwrap();
    assert_eq!(
        (
            e.version,
            e.nombre.as_str(),
            e.marca_id,
            e.estado,
            e.requiere_autorizacion
        ),
        (Version(2), "Nuevo", None, EstadoCanal::Desconectado, true)
    );
    // Versión vieja: conflicto. Sin cambios o estado raro: dato inválido. Otro canal: no existe.
    assert_eq!(
        s.editar_canal(&a, EMPRESA, c.id, cambios(1)).await.unwrap_err(),
        ErrorChats::ConflictoVersion
    );
    let mut vacio = cambios(2);
    vacio.nombre = None;
    assert_eq!(
        campo(s.editar_canal(&a, EMPRESA, c.id, vacio).await.unwrap_err()),
        "cambios"
    );
    let mut raro = cambios(2);
    raro.estado = Some("roto".into());
    assert_eq!(
        campo(s.editar_canal(&a, EMPRESA, c.id, raro).await.unwrap_err()),
        "estado"
    );
    assert_eq!(
        s.editar_canal(&a, EMPRESA, CanalId::desde(Uuid::from_u128(0xDD)), cambios(1))
            .await
            .unwrap_err(),
        ErrorChats::NoExiste
    );
    // Uno de WhatsApp se edita por su línea.
    m.con(|d| {
        d.canales.push((
            EMPRESA,
            CanalVista {
                id: LINEA,
                marca_id: None,
                plataforma: Plataforma::Whatsapp,
                nombre: "Eventos".into(),
                id_externo: "+51900000930".into(),
                estado: EstadoCanal::Conectado,
                requiere_autorizacion: false,
                integracion_id: None,
                cuenta_anuncios_id: None,
                version: Version(1),
            },
        ))
    });
    assert_eq!(
        campo(s.editar_canal(&a, EMPRESA, LINEA, cambios(1)).await.unwrap_err()),
        "canal"
    );
    // Una marca ajena al editar.
    let mut ajena = cambios(2);
    ajena.marca_id = Some(Some(OTRA_MARCA));
    assert_eq!(
        campo(s.editar_canal(&a, EMPRESA, c.id, ajena).await.unwrap_err()),
        "marca_id"
    );
}

#[tokio::test]
async fn solo_chats_administrar_crea_edita_y_lista_canales() {
    // Aceptación: 026-A15
    // Seguridad: quien atiende o ve chats pero no administra recibe «sin permiso», y no se guarda nada.
    let m = Mundo::nuevo();
    let s = servicio(&m);
    let q = ServicioConsultasChats::nuevo(m.clone(), m.clone(), m.clone(), m.clone());
    let c = s
        .crear_canal(&administrador(), EMPRESA, datos("1"))
        .await
        .unwrap();
    for sin in [atiende(ANA), actor(ANA, &[Permiso::ChatsVer]), actor(ANA, &[])] {
        assert_eq!(
            s.crear_canal(&sin, EMPRESA, datos("9")).await.unwrap_err(),
            ErrorChats::SinPermiso
        );
        assert_eq!(
            s.editar_canal(&sin, EMPRESA, c.id, cambios(1)).await.unwrap_err(),
            ErrorChats::SinPermiso
        );
        assert_eq!(
            q.canales(&sin, EMPRESA, FiltroDeCanales::default())
                .await
                .unwrap_err(),
            ErrorChats::SinPermiso
        );
    }
    assert_eq!(m.con(|d| d.canales.len()), 1);
    assert_eq!(m.auditoria().len(), 1, "los negados no dejan fila de cambio");
    // Quien administra los lista, con el filtro de plataforma y de marca.
    let a = administrador();
    let todos = q.canales(&a, EMPRESA, FiltroDeCanales::default()).await.unwrap();
    assert_eq!(todos.len(), 1);
    let de_tiktok = FiltroDeCanales {
        plataforma: Some("tiktok".into()),
        marca_id: None,
    };
    assert!(q.canales(&a, EMPRESA, de_tiktok).await.unwrap().is_empty());
    let de_marca = FiltroDeCanales {
        plataforma: Some("facebook".into()),
        marca_id: Some(MARCA),
    };
    assert_eq!(q.canales(&a, EMPRESA, de_marca).await.unwrap().len(), 1);
    let rara = FiltroDeCanales {
        plataforma: Some("youtube".into()),
        marca_id: None,
    };
    assert_eq!(
        campo(q.canales(&a, EMPRESA, rara).await.unwrap_err()),
        "plataforma"
    );
}

#[tokio::test]
async fn lo_de_otra_empresa_y_una_empresa_suspendida_no_se_administran() {
    // Aceptación: 026-A12, 026-A16
    // Seguridad: quien no es de la empresa recibe «no existe»; una empresa suspendida no admite cambios.
    let m = Mundo::nuevo();
    let s = servicio(&m);
    let q = ServicioConsultasChats::nuevo(m.clone(), m.clone(), m.clone(), m.clone());
    let a = administrador();
    let c = s.crear_canal(&a, EMPRESA, datos("1")).await.unwrap();
    // El administrador de EMPRESA no ve ni toca la otra empresa: su membresía no es de ella.
    assert_eq!(
        s.crear_canal(&a, OTRA_EMPRESA, datos("5")).await.unwrap_err(),
        ErrorChats::EmpresaNoExiste
    );
    assert_eq!(
        s.editar_canal(&a, OTRA_EMPRESA, c.id, cambios(1))
            .await
            .unwrap_err(),
        ErrorChats::EmpresaNoExiste
    );
    assert_eq!(
        q.canales(&a, OTRA_EMPRESA, FiltroDeCanales::default())
            .await
            .unwrap_err(),
        ErrorChats::EmpresaNoExiste
    );
    // Un canal de una empresa no se edita con la ruta de otra de la misma persona.
    let en_las_dos = Actor {
        membresias: vec![
            a.membresias[0].clone(),
            kernel::Membresia {
                empresa: OTRA_EMPRESA,
                ..a.membresias[0].clone()
            },
        ],
        ..a.clone()
    };
    assert_eq!(
        s.editar_canal(&en_las_dos, OTRA_EMPRESA, c.id, cambios(1))
            .await
            .unwrap_err(),
        ErrorChats::NoExiste
    );
    // Suspendida: su equipo la ve como inexistente (admin-plataforma recibe el 409, lo prueba apps/api/tests/canales.rs).
    m.con(|d| d.empresas.insert(EMPRESA, EstadoEmpresa::Suspendida));
    assert_eq!(
        s.crear_canal(&a, EMPRESA, datos("7")).await.unwrap_err(),
        ErrorChats::EmpresaNoExiste
    );
}
