//! Casos de uso de ventas con dobles en memoria: permisos, reglas del dominio dentro del flujo, auditoría y el contrato de los
//! puertos. La integración con PostgreSQL (restricciones, concurrencia, RLS) está en `ventas-outbound/tests`.
#![allow(clippy::unwrap_used, clippy::panic)]

mod comun;

use comun::*;
use kernel::{ContactoId, MarcaId, Permiso};
use uuid::Uuid;
use ventas_api::{ConsultaVentas, ItemNuevo, NuevoProductoDeEvento, PreguntaDeCobro};
use ventas_api::{EstadoDeCobro, EtapaDeCobranza, ExcepcionLeida};
use ventas_application::ports::outbound::EstadoEmpresa;
use ventas_application::{
    CambiosProducto, ComandosVentas, DatosEnlace, DatosPago, DatosPedido, DatosProducto, DatosReembolso,
    ErrorServicioVentas, MontoDelEnlace, Revision, ServicioComandosVentas, ServicioConsultasVentas,
};
use ventas_domain::{ErrorVentas, EstadoProducto, Moneda, Monto, Producto, TipoProducto};

type Servicio =
    ServicioComandosVentas<Memoria, EmpresaDoble, RelojFijo, SeparacionDoble, MarcasDoble, CapturasMem>;

fn servicio(separacion: Option<u8>) -> Servicio {
    ServicioComandosVentas::nuevo(
        Memoria::default(),
        EmpresaDoble(Some(EstadoEmpresa::Activa)),
        RelojFijo,
        SeparacionDoble(separacion),
        MarcasDoble(kernel::MarcasVisibles::Todas),
        CapturasMem::default(),
    )
}

fn marca() -> MarcaId {
    MarcaId::desde(Uuid::from_u128(7))
}

fn datos_producto(nombre: &str) -> DatosProducto {
    DatosProducto {
        marca_id: marca(),
        responsable_id: None,
        nombre: nombre.into(),
        tipo: "evento".into(),
        precio_centimos: 28_000,
        moneda: "PEN".into(),
    }
}

/// Un producto a la venta de S/ 280 ya dentro del almacén.
fn producto_a_la_venta(s: &Servicio) -> ventas_api::ProductoId {
    let mut p = Producto::nuevo(
        "Retiro",
        TipoProducto::Evento,
        Monto::nuevo(28_000, Moneda::Pen).unwrap(),
        marca(),
        None,
    )
    .unwrap();
    p.pasar_a(EstadoProducto::ALaVenta).unwrap();
    s.almacen().con_producto(p)
}

fn datos_pedido(producto: ventas_api::ProductoId) -> DatosPedido {
    DatosPedido {
        contacto_id: ContactoId::desde(Uuid::from_u128(5)),
        oportunidad_id: None,
        moneda: "PEN".into(),
        items: vec![ItemNuevo {
            producto,
            cantidad: 1,
            precio_unitario_centimos: None,
            descuento_centimos: 0,
        }],
    }
}

fn yape(monto: i64, operacion: Option<&str>) -> DatosPago {
    DatosPago {
        via: "yape".into(),
        monto_centimos: monto,
        id_externo: operacion.map(Into::into),
        comprobante_id: None,
        enlace_pago_id: None,
    }
}

/// Un pedido de S/ 280 con la persona 10 (todos los permisos de ventas) y su pago de `monto` ya registrado.
async fn con_pago(s: &Servicio, monto: i64) -> (kernel::Actor, ventas_api::PedidoId, ventas_api::PagoId) {
    let gestor = actor(10, &PERMISOS_VENTAS);
    let pedido = s
        .crear_pedido(&gestor, empresa(), datos_pedido(producto_a_la_venta(s)))
        .await
        .unwrap();
    let pago = s
        .registrar_pago(&gestor, empresa(), pedido.id, yape(monto, None))
        .await
        .unwrap();
    (gestor, pedido.id, pago.id)
}

#[tokio::test]
async fn sin_permiso_o_de_otra_empresa_o_suspendida_no_se_escribe() {
    // Aceptación: 020-V8
    let s = servicio(None);
    let lector = actor(1, &[Permiso::EventosVer]);
    let r = s.crear_producto(&lector, empresa(), datos_producto("X")).await;
    assert_eq!(r.unwrap_err(), ErrorServicioVentas::SinPermiso);
    let r = s.crear_producto(&ajeno(), empresa(), datos_producto("X")).await;
    assert_eq!(
        r.unwrap_err(),
        ErrorServicioVentas::EmpresaNoExiste,
        "lo ajeno es 404"
    );
    let suspendida = ServicioComandosVentas::nuevo(
        Memoria::default(),
        EmpresaDoble(Some(EstadoEmpresa::Suspendida)),
        RelojFijo,
        SeparacionDoble(None),
        MarcasDoble(kernel::MarcasVisibles::Todas),
        CapturasMem::default(),
    );
    let gestor = actor(1, &PERMISOS_VENTAS);
    let admin = kernel::Actor {
        usuario: None,
        admin_plataforma: true,
        membresias: vec![],
    };
    let r = suspendida
        .crear_producto(&admin, empresa(), datos_producto("X"))
        .await;
    assert_eq!(
        r.unwrap_err(),
        ErrorServicioVentas::EmpresaSuspendida,
        "se puede leer, no cambiar"
    );
    let r = suspendida
        .crear_producto(&gestor, empresa(), datos_producto("X"))
        .await;
    assert_eq!(
        r.unwrap_err(),
        ErrorServicioVentas::EmpresaNoExiste,
        "un miembro ya no la ve"
    );
    let sin_empresa = ServicioComandosVentas::nuevo(
        Memoria::default(),
        EmpresaDoble(None),
        RelojFijo,
        SeparacionDoble(None),
        MarcasDoble(kernel::MarcasVisibles::Todas),
        CapturasMem::default(),
    );
    assert_eq!(
        sin_empresa
            .crear_producto(&gestor, empresa(), datos_producto("X"))
            .await
            .unwrap_err(),
        ErrorServicioVentas::EmpresaNoExiste
    );
    assert!(
        s.almacen().auditoria().is_empty(),
        "nada se escribió ni se auditó"
    );
}

#[tokio::test]
async fn cada_comando_pide_su_permiso() {
    // Aceptación: 020-V8
    let s = servicio(None);
    let (gestor, pedido, pago) = con_pago(&s, 14_000).await;
    let solo_productos = actor(2, &[Permiso::ProductosManejar]);
    assert_eq!(
        s.anular_pedido(&solo_productos, empresa(), pedido)
            .await
            .unwrap_err(),
        ErrorServicioVentas::SinPermiso
    );
    assert_eq!(
        s.revisar_pago(&solo_productos, empresa(), pago, Revision::Aprobar)
            .await
            .unwrap_err(),
        ErrorServicioVentas::SinPermiso
    );
    let datos = DatosReembolso {
        monto_centimos: 100,
        motivo: "x".into(),
    };
    assert_eq!(
        s.registrar_reembolso(&gestor_sin(&[Permiso::ReembolsosAprobar]), empresa(), pago, datos)
            .await
            .unwrap_err(),
        ErrorServicioVentas::SinPermiso
    );
    assert_eq!(
        s.aprobar_reembolso(
            &gestor_sin(&[Permiso::ReembolsosRegistrar]),
            empresa(),
            reembolso_id(Uuid::from_u128(1))
        )
        .await
        .unwrap_err(),
        ErrorServicioVentas::SinPermiso
    );
    assert!(
        s.registrar_pago(&gestor, empresa(), pedido, yape(1, None))
            .await
            .is_ok()
    );
}

/// Una persona con solo esos permisos.
fn gestor_sin(permisos: &[Permiso]) -> kernel::Actor {
    actor(3, permisos)
}

#[tokio::test]
async fn el_producto_se_crea_en_borrador_se_edita_y_avanza_de_estado() {
    // Aceptación: 020-V8
    let s = servicio(None);
    let g = actor(1, &PERMISOS_VENTAS);
    let p = s
        .crear_producto(&g, empresa(), datos_producto("  Retiro "))
        .await
        .unwrap();
    assert_eq!(
        (p.nombre.as_str(), p.estado, p.precio_centimos),
        ("Retiro", "borrador", 28_000)
    );
    let cambios = CambiosProducto {
        nombre: Some("Retiro de verano".into()),
        precio_centimos: Some(30_000),
        responsable_id: None,
    };
    let p2 = s.editar_producto(&g, empresa(), p.id, cambios).await.unwrap();
    assert_eq!(
        (p2.nombre.as_str(), p2.precio_centimos),
        ("Retiro de verano", 30_000)
    );
    let salto = s
        .cambiar_estado_producto(&g, empresa(), p.id, "cerrado")
        .await
        .unwrap_err();
    assert_eq!(
        salto,
        ErrorServicioVentas::Dominio(ErrorVentas::TransicionInvalida {
            de: "borrador",
            a: "cerrado"
        })
    );
    assert_eq!(
        s.cambiar_estado_producto(&g, empresa(), p.id, "a_la_venta")
            .await
            .unwrap()
            .estado,
        "a_la_venta"
    );
    assert_eq!(
        s.cambiar_estado_producto(&g, empresa(), p.id, "cerrado")
            .await
            .unwrap()
            .estado,
        "cerrado"
    );
    assert!(
        s.cambiar_estado_producto(&g, empresa(), p.id, "raro")
            .await
            .is_err()
    );
    let ajeno = ventas_api::ProductoId::desde(Uuid::from_u128(404));
    assert_eq!(
        s.cambiar_estado_producto(&g, empresa(), ajeno, "a_la_venta")
            .await
            .unwrap_err(),
        ErrorServicioVentas::NoExiste("el producto")
    );
    assert_eq!(
        s.almacen().auditoria().len(),
        4,
        "crear, editar y los dos cambios de estado válidos; los rechazados no dejan fila"
    );
}

#[tokio::test]
async fn el_pedido_cobra_el_precio_de_lista_o_el_del_dia_y_exige_producto_a_la_venta() {
    // Aceptación: 020-V8
    let s = servicio(None);
    let g = actor(1, &PERMISOS_VENTAS);
    let producto = producto_a_la_venta(&s);
    let p = s
        .crear_pedido(&g, empresa(), datos_pedido(producto))
        .await
        .unwrap();
    assert_eq!(
        (p.total_centimos, p.estado, p.items.len()),
        (28_000, "abierto", 1)
    );
    let mut con_descuento = datos_pedido(producto);
    con_descuento.items[0].cantidad = 2;
    con_descuento.items[0].precio_unitario_centimos = Some(25_000);
    con_descuento.items[0].descuento_centimos = 5_000;
    assert_eq!(
        s.crear_pedido(&g, empresa(), con_descuento)
            .await
            .unwrap()
            .total_centimos,
        45_000
    );
    let mut pasado = datos_pedido(producto);
    pasado.items[0].descuento_centimos = 28_001;
    assert!(matches!(
        s.crear_pedido(&g, empresa(), pasado).await,
        Err(ErrorServicioVentas::Dominio(_))
    ));
    let borrador = s
        .crear_producto(&g, empresa(), datos_producto("Borrador"))
        .await
        .unwrap();
    assert!(
        matches!(
            s.crear_pedido(&g, empresa(), datos_pedido(borrador.id)).await,
            Err(ErrorServicioVentas::Dominio(_))
        ),
        "no está a la venta"
    );
    let ajeno = ventas_api::ProductoId::desde(Uuid::from_u128(404));
    assert_eq!(
        s.crear_pedido(&g, empresa(), datos_pedido(ajeno))
            .await
            .unwrap_err(),
        ErrorServicioVentas::NoExiste("el producto")
    );
    let mut dolares = datos_pedido(producto);
    dolares.moneda = "USD".into();
    assert!(
        s.crear_pedido(&g, empresa(), dolares).await.is_err(),
        "no mezcla monedas"
    );
    let mut euros = datos_pedido(producto);
    euros.moneda = "EUR".into();
    assert!(s.crear_pedido(&g, empresa(), euros).await.is_err());
}

#[tokio::test]
async fn un_pago_de_captura_nace_por_revisar_y_la_pasarela_no_se_registra_a_mano() {
    // Aceptación: 020-V8
    let s = servicio(None);
    let (g, pedido, _) = con_pago(&s, 14_000).await;
    let p = s
        .registrar_pago(&g, empresa(), pedido, yape(5_000, Some(" OP-1 ")))
        .await
        .unwrap();
    assert_eq!(
        (p.estado, p.via, p.monto_centimos),
        ("por_revisar", "yape", 5_000)
    );
    let pasarela = DatosPago {
        via: "niubiz".into(),
        ..yape(5_000, None)
    };
    assert!(s.registrar_pago(&g, empresa(), pedido, pasarela).await.is_err());
    assert!(
        s.registrar_pago(&g, empresa(), pedido, yape(0, None))
            .await
            .is_err(),
        "monto 0"
    );
    assert!(
        s.registrar_pago(&g, empresa(), pedido, yape(5_000, Some(&"a".repeat(201))))
            .await
            .is_err()
    );
    let otra_vez = s
        .registrar_pago(&g, empresa(), pedido, yape(5_000, Some("OP-1")))
        .await;
    assert_eq!(
        otra_vez.unwrap_err(),
        ErrorServicioVentas::OperacionRepetida,
        "la misma operación no se registra dos veces"
    );
    s.anular_pedido(&g, empresa(), pedido).await.unwrap();
    assert!(
        s.registrar_pago(&g, empresa(), pedido, yape(1, None))
            .await
            .is_err(),
        "pedido anulado"
    );
}

#[tokio::test]
async fn aprobar_el_pago_que_llega_a_la_separacion_confirma_el_pedido() {
    // Aceptación: 020-V8
    let s = servicio(Some(50));
    let (g, pedido, pago) = con_pago(&s, 14_000).await;
    let v = s
        .revisar_pago(&g, empresa(), pago, Revision::Aprobar)
        .await
        .unwrap();
    assert_eq!((v.estado, v.pedido_confirmado), ("aprobado", true));
    assert_eq!(
        estado_pedido(&s.almacen().pedido(pedido)),
        ventas_domain::EstadoPedido::Confirmado
    );
    let otra_vez = s
        .revisar_pago(&g, empresa(), pago, Revision::Aprobar)
        .await
        .unwrap_err();
    assert_eq!(
        otra_vez,
        ErrorServicioVentas::Dominio(ErrorVentas::TransicionInvalida {
            de: "aprobado",
            a: "aprobado"
        })
    );
    assert!(s.almacen().auditoria().contains(&"pago:aprobar".to_string()));
}

#[tokio::test]
async fn aprobar_menos_que_la_separacion_no_confirma_y_rechazar_nunca() {
    // Aceptación: 020-V8
    let s = servicio(Some(50));
    let (g, pedido, pago) = con_pago(&s, 13_999).await;
    let v = s
        .revisar_pago(&g, empresa(), pago, Revision::Aprobar)
        .await
        .unwrap();
    assert!(!v.pedido_confirmado, "un céntimo menos que la separación");
    assert_eq!(
        estado_pedido(&s.almacen().pedido(pedido)),
        ventas_domain::EstadoPedido::Abierto
    );
    let rechazado = s
        .registrar_pago(&g, empresa(), pedido, yape(28_000, None))
        .await
        .unwrap();
    let r = s
        .revisar_pago(&g, empresa(), rechazado.id, Revision::Rechazar)
        .await
        .unwrap();
    assert_eq!((r.estado, r.pedido_confirmado), ("rechazado", false));
    assert_eq!(
        estado_pedido(&s.almacen().pedido(pedido)),
        ventas_domain::EstadoPedido::Abierto
    );
}

#[tokio::test]
async fn sin_evento_detras_el_pedido_se_confirma_solo_al_pagarse_completo() {
    // Aceptación: 020-V8
    let s = servicio(None);
    let (g, _, pago) = con_pago(&s, 14_000).await;
    assert!(
        !s.revisar_pago(&g, empresa(), pago, Revision::Aprobar)
            .await
            .unwrap()
            .pedido_confirmado
    );
    let (g2, _, pago2) = con_pago(&s, 28_000).await;
    assert!(
        s.revisar_pago(&g2, empresa(), pago2, Revision::Aprobar)
            .await
            .unwrap()
            .pedido_confirmado
    );
}

#[tokio::test]
async fn revisar_necesita_una_persona_del_equipo_y_un_pago_de_la_empresa() {
    // Aceptación: 020-V8
    let s = servicio(Some(50));
    let (_, _, pago) = con_pago(&s, 14_000).await;
    let admin = kernel::Actor {
        usuario: None,
        admin_plataforma: true,
        membresias: vec![],
    };
    assert_eq!(
        s.revisar_pago(&admin, empresa(), pago, Revision::Aprobar)
            .await
            .unwrap_err(),
        ErrorServicioVentas::SinPersona
    );
    let g = actor(10, &PERMISOS_VENTAS);
    let ninguno = ventas_api::PagoId::desde(Uuid::from_u128(404));
    assert_eq!(
        s.revisar_pago(&g, empresa(), ninguno, Revision::Aprobar)
            .await
            .unwrap_err(),
        ErrorServicioVentas::NoExiste("el pago")
    );
}

#[tokio::test]
async fn el_enlace_es_por_el_total_el_saldo_o_un_monto_a_mano() {
    // Aceptación: 020-V8
    let s = servicio(None);
    let (g, pedido, pago) = con_pago(&s, 10_000).await;
    s.revisar_pago(&g, empresa(), pago, Revision::Aprobar)
        .await
        .unwrap();
    let url = "https://pago.example/abc";
    let enlace = |monto| DatosEnlace {
        monto,
        url: url.into(),
        enviado: true,
        vence_en: None,
    };
    assert_eq!(
        s.registrar_enlace(&g, empresa(), pedido, enlace(MontoDelEnlace::Total))
            .await
            .unwrap()
            .monto_centimos,
        28_000
    );
    assert_eq!(
        s.registrar_enlace(&g, empresa(), pedido, enlace(MontoDelEnlace::Saldo))
            .await
            .unwrap()
            .monto_centimos,
        18_000
    );
    assert_eq!(
        s.registrar_enlace(&g, empresa(), pedido, enlace(MontoDelEnlace::Otro(4_000)))
            .await
            .unwrap()
            .monto_centimos,
        4_000
    );
    assert!(
        s.registrar_enlace(&g, empresa(), pedido, enlace(MontoDelEnlace::Otro(28_001)))
            .await
            .is_err()
    );
    assert!(
        s.registrar_enlace(&g, empresa(), pedido, enlace(MontoDelEnlace::Otro(0)))
            .await
            .is_err()
    );
    let mala = DatosEnlace {
        url: "javascript:alert(1)".into(),
        ..enlace(MontoDelEnlace::Total)
    };
    assert!(s.registrar_enlace(&g, empresa(), pedido, mala).await.is_err());
}

#[tokio::test]
async fn un_pedido_abierto_o_confirmado_se_anula_una_sola_vez() {
    // Aceptación: 020-V8
    let s = servicio(None);
    let g = actor(1, &PERMISOS_VENTAS);
    let p = s
        .crear_pedido(&g, empresa(), datos_pedido(producto_a_la_venta(&s)))
        .await
        .unwrap();
    assert_eq!(s.anular_pedido(&g, empresa(), p.id).await, Ok(()));
    assert!(s.anular_pedido(&g, empresa(), p.id).await.is_err());
    let no_existe = ventas_api::PedidoId::desde(Uuid::from_u128(404));
    assert_eq!(
        s.anular_pedido(&g, empresa(), no_existe).await.unwrap_err(),
        ErrorServicioVentas::NoExiste("el pedido")
    );
}

/// Dos pagos de S/ 280 aprobados (duplicado) y la persona 11, que pide devoluciones, y la 12, que las aprueba.
async fn duplicado(s: &Servicio) -> (ventas_api::PedidoId, ventas_api::PagoId) {
    let g = actor(10, &PERMISOS_VENTAS);
    let pedido = s
        .crear_pedido(&g, empresa(), datos_pedido(producto_a_la_venta(s)))
        .await
        .unwrap();
    let mut segundo = None;
    for _ in 0..2 {
        let p = s
            .registrar_pago(&g, empresa(), pedido.id, yape(28_000, None))
            .await
            .unwrap();
        s.revisar_pago(&g, empresa(), p.id, Revision::Aprobar)
            .await
            .unwrap();
        segundo = Some(p.id);
    }
    (pedido.id, segundo.unwrap())
}

#[tokio::test]
async fn el_reembolso_lo_pide_una_persona_y_lo_aprueba_otra_y_no_pasa_del_pago() {
    // Aceptación: 020-V10
    let s = servicio(None);
    let (pedido, pago) = duplicado(&s).await;
    let pide = actor(11, &[Permiso::ReembolsosRegistrar, Permiso::ReembolsosAprobar]);
    let aprueba = actor(12, &[Permiso::ReembolsosAprobar]);
    let datos = |monto| DatosReembolso {
        monto_centimos: monto,
        motivo: "Pagó dos veces".into(),
    };
    assert!(
        s.registrar_reembolso(&pide, empresa(), pago, datos(28_001))
            .await
            .is_err(),
        "pasa del pago"
    );
    let r = s
        .registrar_reembolso(&pide, empresa(), pago, datos(28_000))
        .await
        .unwrap();
    assert!(!r.aprobado);
    assert!(
        s.registrar_reembolso(&pide, empresa(), pago, datos(1))
            .await
            .is_err(),
        "ya se pidió todo el pago"
    );
    let propio = s.aprobar_reembolso(&pide, empresa(), r.id).await.unwrap_err();
    assert_eq!(
        propio,
        ErrorServicioVentas::Dominio(ErrorVentas::AprobadorEsSolicitante),
        "ni con permiso de aprobar"
    );
    assert!(
        s.aprobar_reembolso(&aprueba, empresa(), r.id)
            .await
            .unwrap()
            .aprobado
    );
    let otra = s.aprobar_reembolso(&aprueba, empresa(), r.id).await.unwrap_err();
    assert_eq!(
        otra,
        ErrorServicioVentas::Dominio(ErrorVentas::ReembolsoYaAprobado)
    );
    assert_eq!(s.almacen().pedido(pedido).reembolsos.len(), 1);
}

#[tokio::test]
async fn el_reembolso_necesita_un_pago_aprobado_y_una_persona_del_equipo() {
    // Aceptación: 020-V10
    let s = servicio(None);
    let (g, _, por_revisar) = con_pago(&s, 14_000).await;
    let datos = DatosReembolso {
        monto_centimos: 100,
        motivo: "x".into(),
    };
    let r = s
        .registrar_reembolso(&g, empresa(), por_revisar, datos.clone())
        .await;
    assert_eq!(
        r.unwrap_err(),
        ErrorServicioVentas::Dominio(ErrorVentas::PagoNoAprobado)
    );
    let admin = kernel::Actor {
        usuario: None,
        admin_plataforma: true,
        membresias: vec![],
    };
    assert_eq!(
        s.registrar_reembolso(&admin, empresa(), por_revisar, datos)
            .await
            .unwrap_err(),
        ErrorServicioVentas::SinPersona
    );
    let ninguno = ventas_api::PagoId::desde(Uuid::from_u128(404));
    let datos = DatosReembolso {
        monto_centimos: 100,
        motivo: "x".into(),
    };
    assert_eq!(
        s.registrar_reembolso(&g, empresa(), ninguno, datos)
            .await
            .unwrap_err(),
        ErrorServicioVentas::NoExiste("el pago")
    );
}

#[tokio::test]
async fn el_cobro_de_varios_items_sale_de_una_sola_consulta_y_respeta_la_separacion_y_el_limite() {
    // Aceptación: 020-V8
    let s = servicio(Some(50));
    let (g, pedido, pago) = con_pago(&s, 14_000).await;
    s.revisar_pago(&g, empresa(), pago, Revision::Aprobar)
        .await
        .unwrap();
    let item = s.almacen().pedido(pedido).items[0];
    let consultas = ServicioConsultasVentas::nuevo(s.almacen());
    let pregunta = |limite| PreguntaDeCobro {
        item,
        porcentaje_separacion: 50,
        limite_pago: limite,
    };
    let cobros = consultas
        .cobros_de_items(empresa(), &[pregunta(None)], ahora())
        .await
        .unwrap();
    assert_eq!(cobros.len(), 1);
    assert_eq!(
        (
            cobros[0].total_centimos,
            cobros[0].pagado_centimos,
            cobros[0].saldo_centimos
        ),
        (28_000, 14_000, 14_000)
    );
    assert_eq!(
        (cobros[0].estado, cobros[0].etapa),
        (EstadoDeCobro::Parcial, EtapaDeCobranza::Parcial)
    );
    let vencido = consultas
        .cobros_de_items(
            empresa(),
            &[PreguntaDeCobro {
                porcentaje_separacion: 80,
                ..pregunta(Some(ahora() - time::Duration::days(1)))
            }],
            ahora(),
        )
        .await
        .unwrap();
    assert_eq!(
        vencido[0].estado,
        EstadoDeCobro::Vencido,
        "con la separación al 80 % no alcanzó y ya pasó el límite"
    );
    let ajeno = ventas_api::ItemPedidoId::desde(Uuid::from_u128(404));
    let ninguno = consultas
        .cobros_de_items(
            empresa(),
            &[PreguntaDeCobro {
                item: ajeno,
                ..pregunta(None)
            }],
            ahora(),
        )
        .await
        .unwrap();
    assert!(ninguno.is_empty());
    assert!(
        !consultas
            .existe_producto(empresa(), ventas_api::ProductoId::desde(Uuid::from_u128(404)))
            .await
            .unwrap()
    );
}

#[tokio::test]
async fn el_armado_del_producto_de_evento_y_del_pedido_aplica_las_reglas_una_sola_vez() {
    // Aceptación: 020-V8
    let nuevo = NuevoProductoDeEvento {
        marca: marca(),
        responsable: None,
        nombre: " Retiro ".into(),
        precio_centimos: 28_000,
        moneda: "PEN".into(),
    };
    let p = ventas_application::armar_producto_de_evento(&nuevo).unwrap();
    assert_eq!(
        (p.nombre(), p.estado(), p.tipo()),
        ("Retiro", EstadoProducto::ALaVenta, TipoProducto::Evento)
    );
    let sin_nombre = NuevoProductoDeEvento {
        nombre: "  ".into(),
        ..nuevo.clone()
    };
    assert!(ventas_application::armar_producto_de_evento(&sin_nombre).is_err());
    let euros = NuevoProductoDeEvento {
        moneda: "EUR".into(),
        ..nuevo
    };
    assert!(ventas_application::armar_producto_de_evento(&euros).is_err());

    let s = servicio(None);
    let id = producto_a_la_venta(&s);
    let cargados =
        ventas_application::ports::outbound::CargarProductos::cargar(s.almacen(), empresa(), &[id])
            .await
            .unwrap();
    let items = [ItemNuevo {
        producto: id,
        cantidad: 2,
        precio_unitario_centimos: None,
        descuento_centimos: 1_000,
    }];
    let pedido = ventas_application::armar_pedido("PEN", &items, &cargados).unwrap();
    assert_eq!(pedido.total().centimos(), 55_000, "280 × 2 − 10");
    let sin_producto = ventas_application::armar_pedido("PEN", &items, &[]);
    assert_eq!(
        sin_producto.unwrap_err(),
        ErrorServicioVentas::NoExiste("el producto")
    );
}

#[tokio::test]
async fn el_cobro_trae_la_excepcion_y_los_pagos_y_registrar_la_devolucion_apaga_la_alerta() {
    // Aceptación: 020-V5
    let s = servicio(Some(50));
    let (pedido, segundo) = duplicado(&s).await;
    let item = s.almacen().pedido(pedido).items[0];
    let pregunta = PreguntaDeCobro {
        item,
        porcentaje_separacion: 50,
        limite_pago: None,
    };
    let consultas = ServicioConsultasVentas::nuevo(s.almacen());
    let antes = consultas
        .cobros_de_items(empresa(), &[pregunta], ahora())
        .await
        .unwrap();
    let cobro = &antes[0];
    assert_eq!(
        cobro.excepcion,
        Some(ExcepcionLeida::Duplicado {
            pago: segundo,
            monto_centimos: 28_000
        })
    );
    assert_eq!(
        (cobro.pagos.len(), cobro.moneda.as_str(), cobro.pagado_centimos),
        (2, "PEN", 56_000)
    );
    assert!(
        cobro
            .pagos
            .iter()
            .all(|p| p.estado == "aprobado" && p.via == "yape")
    );
    let pide = actor(11, &[Permiso::ReembolsosRegistrar]);
    let datos = DatosReembolso {
        monto_centimos: 28_000,
        motivo: "Pagó dos veces".into(),
    };
    s.registrar_reembolso(&pide, empresa(), segundo, datos)
        .await
        .unwrap();
    let despues = consultas
        .cobros_de_items(empresa(), &[pregunta], ahora())
        .await
        .unwrap();
    assert_eq!(
        despues[0].excepcion, None,
        "registrar la devolución apaga la alerta"
    );
    assert_eq!(
        despues[0].pagado_centimos, 56_000,
        "lo pagado baja recién al aprobarla"
    );
    assert_eq!(
        despues[0]
            .pagos
            .iter()
            .map(|p| p.reembolsado_centimos)
            .sum::<i64>(),
        28_000
    );
}

#[tokio::test]
async fn el_cobro_de_un_monto_distinto_y_los_productos_por_marca() {
    // Aceptación: 020-V5
    let s = servicio(Some(50));
    let (g, pedido, pago) = con_pago(&s, 25_000).await;
    s.revisar_pago(&g, empresa(), pago, Revision::Aprobar)
        .await
        .unwrap();
    let item = s.almacen().pedido(pedido).items[0];
    let consultas = ServicioConsultasVentas::nuevo(s.almacen());
    let pregunta = PreguntaDeCobro {
        item,
        porcentaje_separacion: 50,
        limite_pago: None,
    };
    let cobros = consultas
        .cobros_de_items(empresa(), &[pregunta], ahora())
        .await
        .unwrap();
    assert_eq!(
        cobros[0].excepcion,
        Some(ExcepcionLeida::MontoDistinto {
            pagado_centimos: 25_000,
            total_centimos: 28_000
        })
    );
    let productos = consultas
        .productos_por_marcas(empresa(), "evento", Some(&[marca()]))
        .await
        .unwrap();
    assert_eq!(
        (
            productos.len(),
            productos[0].estado.as_str(),
            productos[0].precio_centimos
        ),
        (1, "a_la_venta", 28_000)
    );
    let otra_marca = MarcaId::desde(Uuid::from_u128(8));
    assert!(
        consultas
            .productos_por_marcas(empresa(), "evento", Some(&[otra_marca]))
            .await
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        consultas
            .productos_por_marcas(empresa(), "evento", None)
            .await
            .unwrap()
            .len(),
        1
    );
    assert!(
        consultas
            .productos_por_marcas(empresa(), "raro", None)
            .await
            .is_err()
    );
    let ids = [
        productos[0].id,
        ventas_api::ProductoId::desde(Uuid::from_u128(404)),
    ];
    assert_eq!(
        consultas.productos_de_ids(empresa(), &ids).await.unwrap().len(),
        1,
        "el que no existe no viene"
    );
}

#[tokio::test]
async fn un_pedido_anulado_no_aprueba_pagos_y_lo_cobrado_sale_para_devolver() {
    // Aceptación: 020-V13
    let s = servicio(Some(50));
    let (g, pedido, aprobado) = con_pago(&s, 14_000).await;
    s.revisar_pago(&g, empresa(), aprobado, Revision::Aprobar)
        .await
        .unwrap();
    let por_revisar = s
        .registrar_pago(&g, empresa(), pedido, yape(14_000, None))
        .await
        .unwrap()
        .id;
    s.anular_pedido(&g, empresa(), pedido).await.unwrap();
    assert!(
        s.revisar_pago(&g, empresa(), por_revisar, Revision::Aprobar)
            .await
            .is_err(),
        "un pedido anulado no aprueba pagos"
    );
    let v = s
        .revisar_pago(&g, empresa(), por_revisar, Revision::Rechazar)
        .await
        .unwrap();
    assert_eq!(
        v.estado, "rechazado",
        "la captura que quedó por revisar sí se rechaza"
    );
    let item = s.almacen().pedido(pedido).items[0];
    let pregunta = PreguntaDeCobro {
        item,
        porcentaje_separacion: 50,
        limite_pago: None,
    };
    let cobros = ServicioConsultasVentas::nuevo(s.almacen())
        .cobros_de_items(empresa(), &[pregunta], ahora())
        .await
        .unwrap();
    assert_eq!(
        cobros[0].excepcion,
        Some(ExcepcionLeida::PedidoAnulado {
            pagado_centimos: 14_000
        }),
        "lo aprobado del pedido anulado se devuelve"
    );
}
