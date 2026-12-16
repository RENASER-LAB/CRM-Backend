//! Ver cómo va un pedido: el mismo permiso que ver publicaciones (cuatro roles sí, Atención al cliente no, lo ajeno se oculta)
//! y el pedido que no existe en la empresa (el de otra empresa no lo ve la lectura, por la seguridad por fila). Aceptación de los requisitos 9 y 14 de la spec 012.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod doble;

use doble::*;
use kernel::{Actor, EmpresaId, ErrorAlmacen, MarcaId, MarcasVisibles, Permiso};
use publicaciones_application::ports::inbound::{ConsultasPedidos, ErrorConsultas};
use publicaciones_application::ports::outbound::{EstadoDePedido, LeerPedidos, PedidoVista};
use publicaciones_application::use_cases::ServicioConsultasPedidos;
use std::sync::{Arc, Mutex};
use time::OffsetDateTime;
use uuid::Uuid;

const TRABAJO: Uuid = Uuid::from_u128(0xD1);

/// La lectura en memoria: un pedido de `EMPRESA` y lo que se le preguntó.
#[derive(Clone, Default)]
struct PedidosMem {
    pedido: Option<PedidoVista>,
    preguntas: Arc<Mutex<Vec<(EmpresaId, Uuid)>>>,
}

impl LeerPedidos for PedidosMem {
    async fn pedido(&self, empresa: EmpresaId, trabajo: Uuid) -> Result<Option<PedidoVista>, ErrorAlmacen> {
        self.preguntas.lock().unwrap().push((empresa, trabajo));
        // Como la base con seguridad por fila: solo ve lo de su empresa.
        Ok(self
            .pedido
            .clone()
            .filter(|p| empresa == EMPRESA && p.trabajo == trabajo))
    }
}

fn pedido() -> PedidoVista {
    PedidoVista {
        trabajo: TRABAJO,
        marca: MARCA,
        estado: EstadoDePedido::EsperaCupo,
        vuelve_en: Some(OffsetDateTime::UNIX_EPOCH + time::Duration::hours(1)),
        publicacion: None,
        motivo: None,
        creado_en: OffsetDateTime::UNIX_EPOCH,
    }
}

fn servicio(
    lectura: PedidosMem,
    empresa_activa: bool,
) -> ServicioConsultasPedidos<PedidosMem, MarcasDoble, VisiblesDoble> {
    servicio_con(lectura, empresa_activa, VisiblesDoble::default())
}

/// El servicio con las marcas que ve la persona (spec 019).
fn servicio_con(
    lectura: PedidosMem,
    empresa_activa: bool,
    visibles: VisiblesDoble,
) -> ServicioConsultasPedidos<PedidosMem, MarcasDoble, VisiblesDoble> {
    ServicioConsultasPedidos::nuevo(
        lectura,
        MarcasDoble {
            empresa_activa: Some(empresa_activa),
            ..MarcasDoble::default()
        },
        visibles,
    )
}

#[tokio::test]
async fn cuatro_roles_ven_el_pedido_y_atencion_al_cliente_no() {
    for rol in [
        "Marketing",
        "Coordinación de marketing",
        "Gerencia",
        "Administrador",
    ] {
        let s = servicio(
            PedidosMem {
                pedido: Some(pedido()),
                ..PedidosMem::default()
            },
            true,
        );
        let p = s
            .ver_pedido(&actor(rol, EMPRESA), EMPRESA, TRABAJO)
            .await
            .unwrap();
        assert_eq!(p, pedido(), "{rol}");
    }
    let lectura = PedidosMem {
        pedido: Some(pedido()),
        ..PedidosMem::default()
    };
    let preguntas = Arc::clone(&lectura.preguntas);
    let e = servicio(lectura, true)
        .ver_pedido(&actor("Atención al cliente", EMPRESA), EMPRESA, TRABAJO)
        .await
        .unwrap_err();
    assert_eq!(e, ErrorConsultas::SinPermiso);
    assert!(preguntas.lock().unwrap().is_empty(), "sin permiso no se lee nada");
}

#[tokio::test]
async fn lo_ajeno_se_oculta_y_no_se_lee_nada() {
    let lectura = PedidosMem {
        pedido: Some(pedido()),
        ..PedidosMem::default()
    };
    let preguntas = Arc::clone(&lectura.preguntas);
    let s = servicio(lectura, true);
    // Una persona de otra empresa, una suspendida y una sin membresías no ven ni que existe.
    let mut suspendida = actor("Marketing", EMPRESA);
    suspendida.membresias[0].activa = false;
    let sin_membresias = Actor {
        membresias: vec![],
        ..actor("Marketing", EMPRESA)
    };
    for (nombre, quien) in [
        ("de otra empresa", actor("Gerencia", OTRA_EMPRESA)),
        ("suspendida", suspendida),
        ("sin membresías", sin_membresias),
    ] {
        let e = s.ver_pedido(&quien, EMPRESA, TRABAJO).await.unwrap_err();
        assert_eq!(e, ErrorConsultas::Oculto, "{nombre}");
    }
    assert!(preguntas.lock().unwrap().is_empty());
    // Una empresa suspendida también se oculta.
    let e = servicio(
        PedidosMem {
            pedido: Some(pedido()),
            ..PedidosMem::default()
        },
        false,
    )
    .ver_pedido(&actor("Gerencia", EMPRESA), EMPRESA, TRABAJO)
    .await
    .unwrap_err();
    assert_eq!(e, ErrorConsultas::Oculto);
}

#[tokio::test]
async fn un_pedido_que_no_existe_en_la_empresa_no_existe() {
    let s = servicio(
        PedidosMem {
            pedido: Some(pedido()),
            ..PedidosMem::default()
        },
        true,
    );
    let a = actor("Marketing", EMPRESA);
    let otro_id = Uuid::from_u128(0x99);
    assert_eq!(
        s.ver_pedido(&a, EMPRESA, otro_id).await.unwrap_err(),
        ErrorConsultas::PedidoNoExiste
    );
}

// Aceptación: 021-R2
// Seguridad: sin `publicaciones:ver` no se ve el estado de un pedido y no se lee nada.
#[tokio::test]
async fn sin_el_permiso_de_ver_no_se_ve_el_pedido_y_con_el_permiso_dado_si() {
    let lectura = PedidosMem {
        pedido: Some(pedido()),
        ..PedidosMem::default()
    };
    let preguntas = Arc::clone(&lectura.preguntas);
    let s = servicio(lectura, true);
    let sin = actor_con(
        "Marketing",
        EMPRESA,
        permisos_sin("Marketing", Permiso::PublicacionesVer),
    );
    let e = s.ver_pedido(&sin, EMPRESA, TRABAJO).await.unwrap_err();
    assert_eq!(e, ErrorConsultas::SinPermiso);
    assert!(preguntas.lock().unwrap().is_empty());
    // El Administrador le da el permiso a Atención al cliente y lo ve.
    let atencion = actor_con(
        "Atención al cliente",
        EMPRESA,
        permisos_con("Atención al cliente", Permiso::PublicacionesVer),
    );
    assert_eq!(s.ver_pedido(&atencion, EMPRESA, TRABAJO).await.unwrap(), pedido());
}

// Aceptación: 019-R2
// Seguridad: el pedido de una marca que la persona no ve «no existe» (404), igual que ver y listar publicaciones.
#[tokio::test]
async fn quien_solo_ve_la_marca_a_no_ve_el_pedido_de_la_marca_b() {
    let otra = MarcaId::desde(Uuid::from_u128(0xA2));
    let lectura = PedidosMem {
        pedido: Some(pedido()),
        ..PedidosMem::default()
    };
    let a = actor("Marketing", EMPRESA);
    // El pedido es de MARCA: quien ve solo OTRA no lo ve; quien ve MARCA, o todas, sí.
    let e = servicio_con(
        lectura.clone(),
        true,
        VisiblesDoble::con(MarcasVisibles::Solo(vec![otra])),
    )
    .ver_pedido(&a, EMPRESA, TRABAJO)
    .await
    .unwrap_err();
    assert_eq!(e, ErrorConsultas::PedidoNoExiste);
    for visibles in [MarcasVisibles::Solo(vec![MARCA, otra]), MarcasVisibles::Todas] {
        let p = servicio_con(lectura.clone(), true, VisiblesDoble::con(visibles))
            .ver_pedido(&a, EMPRESA, TRABAJO)
            .await
            .unwrap();
        assert_eq!(p, pedido());
    }
    // Sin ninguna marca visible, tampoco.
    let e = servicio_con(lectura, true, VisiblesDoble::con(MarcasVisibles::Solo(vec![])))
        .ver_pedido(&a, EMPRESA, TRABAJO)
        .await
        .unwrap_err();
    assert_eq!(e, ErrorConsultas::PedidoNoExiste);
}

// Seguridad: sin permiso, ni se lee el pedido ni se pregunta por las marcas.
#[tokio::test]
async fn sin_permiso_no_se_pregunta_por_las_marcas() {
    let visibles = VisiblesDoble::default();
    let e = servicio_con(PedidosMem::default(), true, visibles.clone())
        .ver_pedido(&actor("Atención al cliente", EMPRESA), EMPRESA, TRABAJO)
        .await
        .unwrap_err();
    assert_eq!(e, ErrorConsultas::SinPermiso);
    assert!(visibles.preguntas().is_empty());
}
