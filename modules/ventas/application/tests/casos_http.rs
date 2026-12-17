//! Lo que piden las rutas HTTP de ventas, con dobles en memoria: ocultar lo de marcas que no se ven (404), registrar un pago con la
//! imagen de su captura (todo o nada), listar productos y ver la captura. El tipo real de la imagen se prueba en el dominio.
#![allow(clippy::unwrap_used, clippy::panic)]

mod comun;

use comun::*;
use kernel::{ContactoId, MarcaId, MarcasVisibles, Permiso};
use uuid::Uuid;
use ventas_api::ItemNuevo;
use ventas_application::ports::outbound::{EstadoEmpresa, SinAlmacenDeCapturas};
use ventas_application::{
    CambiosProducto, ComandosVentas, ConsultasVentas, DatosPagoConCaptura, DatosPedido, DatosReembolso,
    ErrorServicioVentas, Revision, ServicioComandosVentas, ServicioListasVentas,
};
use ventas_domain::{EstadoProducto, Moneda, Monto, Producto, TipoProducto};

type Servicio =
    ServicioComandosVentas<Memoria, EmpresaDoble, RelojFijo, SeparacionDoble, MarcasDoble, CapturasMem>;

const PNG: [u8; 12] = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 1, 2, 3, 4];

fn marca(n: u128) -> MarcaId {
    MarcaId::desde(Uuid::from_u128(n))
}

fn servicio(visibles: MarcasVisibles) -> Servicio {
    ServicioComandosVentas::nuevo(
        Memoria::default(),
        EmpresaDoble(Some(EstadoEmpresa::Activa)),
        RelojFijo,
        SeparacionDoble(Some(50)),
        MarcasDoble(visibles),
        CapturasMem::default(),
    )
}

/// Un producto a la venta de S/ 280 de la marca dada.
fn producto(s: &Servicio, de: MarcaId) -> ventas_api::ProductoId {
    let mut p = Producto::nuevo(
        "Retiro",
        TipoProducto::Evento,
        Monto::nuevo(28_000, Moneda::Pen).unwrap(),
        de,
        None,
    )
    .unwrap();
    p.pasar_a(EstadoProducto::ALaVenta).unwrap();
    s.almacen().con_producto(p)
}

async fn pedido(s: &Servicio, de: MarcaId) -> ventas_api::PedidoId {
    let producto = producto(s, de);
    let datos = DatosPedido {
        contacto_id: ContactoId::desde(Uuid::from_u128(5)),
        oportunidad_id: None,
        moneda: "PEN".into(),
        items: vec![ItemNuevo {
            producto,
            cantidad: 1,
            precio_unitario_centimos: None,
            descuento_centimos: 0,
        }],
    };
    s.crear_pedido(&actor(10, &PERMISOS_VENTAS), empresa(), datos)
        .await
        .unwrap()
        .id
}

fn captura(tipo: &str, bytes: &[u8]) -> DatosPagoConCaptura {
    DatosPagoConCaptura {
        via: "yape".into(),
        monto_centimos: 14_000,
        id_externo: Some("OP-1".into()),
        content_type: tipo.into(),
        bytes: bytes.to_vec(),
    }
}

#[tokio::test]
async fn un_pago_con_captura_guarda_la_imagen_y_el_pago_queda_por_revisar() {
    // Seguridad: la captura se valida antes de guardarse
    let s = servicio(MarcasVisibles::Todas);
    let pedido = pedido(&s, marca(7)).await;
    let g = actor(10, &PERMISOS_VENTAS);
    let pago = s
        .registrar_pago_con_captura(&g, empresa(), pedido, captura("image/png", &PNG))
        .await
        .unwrap();
    assert_eq!((pago.estado, pago.monto_centimos), ("por_revisar", 14_000));
    assert_eq!(s.capturas().guardadas.lock().unwrap().len(), 1);
    let listas = ServicioListasVentas::nuevo(
        s.almacen(),
        EmpresaDoble(Some(EstadoEmpresa::Activa)),
        MarcasDoble(MarcasVisibles::Todas),
        CapturasEnMemoria(s.capturas()),
    );
    let vista = listas.ver_captura(&g, empresa(), pago.id).await.unwrap();
    assert_eq!((vista.mime, vista.bytes), ("image/png", PNG.to_vec()));
}

#[tokio::test]
async fn una_imagen_que_no_es_lo_que_dice_o_pasa_de_lo_permitido_no_se_guarda() {
    // Seguridad: tipo real de la captura
    let s = servicio(MarcasVisibles::Todas);
    let pedido = pedido(&s, marca(7)).await;
    let g = actor(10, &PERMISOS_VENTAS);
    for (tipo, bytes) in [
        ("image/jpeg", &PNG[..]),
        ("image/png", b"<script>alert(1)</script>"),
        ("text/html", &PNG[..]),
        ("image/png", b""),
    ] {
        let r = s
            .registrar_pago_con_captura(&g, empresa(), pedido, captura(tipo, bytes))
            .await;
        assert!(matches!(r, Err(ErrorServicioVentas::Dominio(_))), "{tipo}");
    }
    assert!(
        s.capturas().guardadas.lock().unwrap().is_empty(),
        "no se guardó ningún archivo"
    );
    let mut sin_via = captura("image/png", &PNG);
    sin_via.via = "niubiz".into();
    assert!(
        s.registrar_pago_con_captura(&g, empresa(), pedido, sin_via)
            .await
            .is_err(),
        "la pasarela no sube capturas"
    );
}

#[tokio::test]
async fn sin_permiso_o_con_pedido_ajeno_no_se_guarda_ningun_byte() {
    // Seguridad: permiso y pedido antes de guardar los bytes
    let s = servicio(MarcasVisibles::Todas);
    let pedido = pedido(&s, marca(7)).await;
    let sin_permiso = actor(2, &[Permiso::EventosVer]);
    let r = s
        .registrar_pago_con_captura(&sin_permiso, empresa(), pedido, captura("image/png", &PNG))
        .await;
    assert_eq!(r.unwrap_err(), ErrorServicioVentas::SinPermiso);
    let ninguno = ventas_api::PedidoId::desde(Uuid::from_u128(404));
    let g = actor(10, &PERMISOS_VENTAS);
    let r = s
        .registrar_pago_con_captura(&g, empresa(), ninguno, captura("image/png", &PNG))
        .await;
    assert_eq!(r.unwrap_err(), ErrorServicioVentas::NoExiste("el pedido"));
    assert!(
        s.capturas().guardadas.lock().unwrap().is_empty(),
        "ni un byte guardado"
    );
}

#[tokio::test]
async fn si_el_pago_no_se_guarda_la_captura_se_descarta() {
    // Seguridad: todo o nada
    let s = servicio(MarcasVisibles::Todas);
    let pedido = pedido(&s, marca(7)).await;
    let g = actor(10, &PERMISOS_VENTAS);
    s.registrar_pago_con_captura(&g, empresa(), pedido, captura("image/png", &PNG))
        .await
        .unwrap();
    let repetido = s
        .registrar_pago_con_captura(&g, empresa(), pedido, captura("image/png", &PNG))
        .await;
    assert_eq!(repetido.unwrap_err(), ErrorServicioVentas::OperacionRepetida);
    assert_eq!(
        s.capturas().descartadas.lock().unwrap().len(),
        1,
        "la segunda captura se descartó"
    );
}

#[tokio::test]
async fn sin_almacen_de_archivos_las_capturas_responden_no_disponible() {
    // Seguridad: sin directorio configurado
    let s = ServicioComandosVentas::nuevo(
        Memoria::default(),
        EmpresaDoble(Some(EstadoEmpresa::Activa)),
        RelojFijo,
        SeparacionDoble(Some(50)),
        MarcasDoble(MarcasVisibles::Todas),
        SinAlmacenDeCapturas,
    );
    let producto = {
        let mut p = Producto::nuevo(
            "R",
            TipoProducto::Evento,
            Monto::nuevo(100, Moneda::Pen).unwrap(),
            marca(7),
            None,
        )
        .unwrap();
        p.pasar_a(EstadoProducto::ALaVenta).unwrap();
        s.almacen().con_producto(p)
    };
    let g = actor(10, &PERMISOS_VENTAS);
    let datos = DatosPedido {
        contacto_id: ContactoId::desde(Uuid::from_u128(5)),
        oportunidad_id: None,
        moneda: "PEN".into(),
        items: vec![ItemNuevo {
            producto,
            cantidad: 1,
            precio_unitario_centimos: None,
            descuento_centimos: 0,
        }],
    };
    let pedido = s.crear_pedido(&g, empresa(), datos).await.unwrap().id;
    let r = s
        .registrar_pago_con_captura(&g, empresa(), pedido, captura("image/png", &PNG))
        .await;
    assert_eq!(r.unwrap_err(), ErrorServicioVentas::CapturasNoDisponibles);
}

#[tokio::test]
async fn lo_de_una_marca_que_no_se_ve_no_existe() {
    // Seguridad: filtro por marca
    let s = servicio(MarcasVisibles::Solo(vec![marca(1)]));
    let g = actor(10, &PERMISOS_VENTAS);
    let oculto = pedido(&s, marca(7)).await;
    let visible = pedido(&s, marca(1)).await;
    let pago = s
        .registrar_pago(&g, empresa(), visible, comun_pago(14_000))
        .await
        .unwrap()
        .id;
    assert_eq!(
        s.anular_pedido(&g, empresa(), oculto).await.unwrap_err(),
        ErrorServicioVentas::NoExiste("el pedido")
    );
    let r = s
        .registrar_pago_con_captura(&g, empresa(), oculto, captura("image/png", &PNG))
        .await;
    assert_eq!(r.unwrap_err(), ErrorServicioVentas::NoExiste("el pedido"));
    let producto_oculto = producto(&s, marca(7));
    let cambios = CambiosProducto {
        nombre: Some("x".into()),
        ..CambiosProducto::default()
    };
    let r = s.editar_producto(&g, empresa(), producto_oculto, cambios).await;
    assert_eq!(r.unwrap_err(), ErrorServicioVentas::NoExiste("el producto"));
    let r = s
        .cambiar_estado_producto(&g, empresa(), producto_oculto, "cerrado")
        .await;
    assert_eq!(r.unwrap_err(), ErrorServicioVentas::NoExiste("el producto"));
    let nuevo = ventas_application::DatosProducto {
        marca_id: marca(7),
        responsable_id: None,
        nombre: "X".into(),
        tipo: "curso".into(),
        precio_centimos: 1,
        moneda: "PEN".into(),
    };
    assert_eq!(
        s.crear_producto(&g, empresa(), nuevo).await.unwrap_err(),
        ErrorServicioVentas::NoExiste("la marca")
    );
    // Lo visible sí funciona.
    assert!(
        s.revisar_pago(&g, empresa(), pago, Revision::Aprobar)
            .await
            .is_ok()
    );
    let datos = DatosReembolso {
        monto_centimos: 100,
        motivo: "x".into(),
    };
    assert!(
        s.registrar_reembolso(&actor(11, &PERMISOS_VENTAS), empresa(), pago, datos)
            .await
            .is_ok()
    );
}

/// Los datos de un pago sin captura, para armar un pago aprobable.
fn comun_pago(monto: i64) -> ventas_application::DatosPago {
    ventas_application::DatosPago {
        via: "yape".into(),
        monto_centimos: monto,
        id_externo: None,
        comprobante_id: None,
        enlace_pago_id: None,
    }
}

#[tokio::test]
async fn la_lista_de_productos_solo_trae_las_marcas_que_se_ven() {
    // Seguridad: filtro por marca
    let s = servicio(MarcasVisibles::Todas);
    producto(&s, marca(1));
    producto(&s, marca(7));
    let g = actor(10, &PERMISOS_VENTAS);
    let listas = |visibles| {
        ServicioListasVentas::nuevo(
            s.almacen(),
            EmpresaDoble(Some(EstadoEmpresa::Activa)),
            MarcasDoble(visibles),
            CapturasEnMemoria(s.capturas()),
        )
    };
    assert_eq!(
        listas(MarcasVisibles::Todas)
            .listar_productos(&g, empresa())
            .await
            .unwrap()
            .len(),
        2
    );
    let solo = listas(MarcasVisibles::Solo(vec![marca(1)]))
        .listar_productos(&g, empresa())
        .await
        .unwrap();
    assert_eq!(solo.len(), 1);
    assert_eq!(solo[0].marca_id, marca(1));
    assert!(
        listas(MarcasVisibles::Solo(vec![]))
            .listar_productos(&g, empresa())
            .await
            .unwrap()
            .is_empty()
    );
    let sin_permiso = actor(2, &[Permiso::EventosVer]);
    assert_eq!(
        listas(MarcasVisibles::Todas)
            .listar_productos(&sin_permiso, empresa())
            .await
            .unwrap_err(),
        ErrorServicioVentas::SinPermiso
    );
    assert_eq!(
        listas(MarcasVisibles::Todas)
            .listar_productos(&ajeno(), empresa())
            .await
            .unwrap_err(),
        ErrorServicioVentas::EmpresaNoExiste
    );
}

#[tokio::test]
async fn ver_una_captura_exige_permiso_empresa_y_marca() {
    // Seguridad: ver la captura
    let s = servicio(MarcasVisibles::Todas);
    let pedido = pedido(&s, marca(7)).await;
    let g = actor(10, &PERMISOS_VENTAS);
    let pago = s
        .registrar_pago_con_captura(&g, empresa(), pedido, captura("image/png", &PNG))
        .await
        .unwrap()
        .id;
    let listas = |visibles| {
        ServicioListasVentas::nuevo(
            s.almacen(),
            EmpresaDoble(Some(EstadoEmpresa::Activa)),
            MarcasDoble(visibles),
            CapturasEnMemoria(s.capturas()),
        )
    };
    assert!(
        listas(MarcasVisibles::Todas)
            .ver_captura(&g, empresa(), pago)
            .await
            .is_ok()
    );
    let sin_permiso = actor(2, &[Permiso::EventosVer]);
    assert_eq!(
        listas(MarcasVisibles::Todas)
            .ver_captura(&sin_permiso, empresa(), pago)
            .await
            .unwrap_err(),
        ErrorServicioVentas::SinPermiso
    );
    assert_eq!(
        listas(MarcasVisibles::Todas)
            .ver_captura(&ajeno(), empresa(), pago)
            .await
            .unwrap_err(),
        ErrorServicioVentas::EmpresaNoExiste
    );
    let oculta = listas(MarcasVisibles::Solo(vec![marca(1)]))
        .ver_captura(&g, empresa(), pago)
        .await;
    assert_eq!(oculta.unwrap_err(), ErrorServicioVentas::NoExiste("la captura"));
    let ninguno = ventas_api::PagoId::desde(Uuid::from_u128(404));
    assert_eq!(
        listas(MarcasVisibles::Todas)
            .ver_captura(&g, empresa(), ninguno)
            .await
            .unwrap_err(),
        ErrorServicioVentas::NoExiste("la captura")
    );
}
