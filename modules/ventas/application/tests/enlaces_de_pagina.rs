//! Crear el enlace a la página de pago (029-R1): de cuánto es, hasta cuándo dura y quién puede.
#![allow(clippy::unwrap_used, clippy::panic)]

mod comun;

use comun::{EmpresaDoble, MarcasDoble, Memoria, RelojFijo, actor, ahora, ajeno, empresa};
use kernel::{Actor, Autor, ContactoId, EmpresaId, ErrorAlmacen, MarcaId, MarcasVisibles, Permiso};
use std::sync::{Arc, Mutex};
use time::{Duration, OffsetDateTime};
use uuid::Uuid;
use ventas_api::{ItemPedidoId, PagoId, PedidoId};
use ventas_application::ports::outbound::{
    ActualizarPedido, Cambio, CrearPedido, ErrorGuardar, EstadoEmpresa, LimiteDelPedido, NuevaPaginaDePago,
    Objetivo, PedidoCargado, PedidoPorGuardar, ResolverPedido,
};
use ventas_application::{
    DatosEnlaceDePagina, EnlaceVista, EnlacesDePagina, ErrorServicioVentas, ErrorVentas, MontoDelEnlace,
    ServicioEnlacesDePagina,
};
use ventas_domain::{CodigoDePago, ItemPedido, Moneda, Monto, Pedido, Producto, TipoProducto};

/// La memoria compartida, que además recuerda los enlaces guardados.
#[derive(Clone, Default)]
struct Almacen(Arc<Memoria>, Arc<Mutex<Vec<Cambio>>>);

impl ResolverPedido for Almacen {
    async fn items_de(&self, e: EmpresaId, p: PedidoId) -> Result<Vec<ItemPedidoId>, ErrorAlmacen> {
        self.0.items_de(e, p).await
    }
    async fn marcas_de(&self, e: EmpresaId, o: Objetivo) -> Result<Option<Vec<MarcaId>>, ErrorAlmacen> {
        self.0.marcas_de(e, o).await
    }
    async fn de_pago(&self, e: EmpresaId, p: PagoId) -> Result<Option<PedidoId>, ErrorAlmacen> {
        self.0.de_pago(e, p).await
    }
}

impl ActualizarPedido for Almacen {
    async fn sobre_pedido<F>(
        &self,
        autor: &Autor,
        e: EmpresaId,
        o: Objetivo,
        decidir: F,
    ) -> Result<Cambio, ErrorGuardar>
    where
        F: FnOnce(&PedidoCargado, Uuid) -> Result<Cambio, ErrorVentas> + Send,
    {
        let cambio = self.0.sobre_pedido(autor, e, o, decidir).await?;
        self.1.lock().unwrap().push(cambio.clone());
        Ok(cambio)
    }
}

struct Limite(Option<OffsetDateTime>);

impl LimiteDelPedido for Limite {
    /// El límite fijo de la prueba.
    async fn limite_de_pago(
        &self,
        _: EmpresaId,
        _: &[ItemPedidoId],
    ) -> Result<Option<OffsetDateTime>, ErrorAlmacen> {
        Ok(self.0)
    }
}

struct Paginas;

impl NuevaPaginaDePago for Paginas {
    /// Siempre el mismo código.
    fn codigo(&self) -> Result<CodigoDePago, ErrorAlmacen> {
        Ok(CodigoDePago::desde_texto(&"ab".repeat(32)).unwrap())
    }
    fn direccion(&self, c: &CodigoDePago) -> String {
        format!("https://crm.example/pagar/{}", c.como_texto())
    }
}

/// Un pedido de S/ 280 en el almacén.
async fn con_pedido() -> (Almacen, PedidoId) {
    let almacen = Almacen::default();
    let precio = Monto::nuevo(28_000, Moneda::Pen).unwrap();
    let marca = MarcaId::desde(Uuid::from_u128(7));
    let producto = Producto::nuevo("Taller", TipoProducto::Evento, precio, marca, None).unwrap();
    let producto = almacen.0.con_producto(producto);
    let item = ItemPedido::nuevo(producto.valor(), 1, precio, Monto::cero(Moneda::Pen)).unwrap();
    let pedido = Pedido::nuevo(Moneda::Pen, vec![item]).unwrap();
    let nuevo = PedidoPorGuardar {
        pedido: &pedido,
        contacto: ContactoId::desde(Uuid::from_u128(4)),
        oportunidad: None,
        creado_por: None,
    };
    let id = almacen
        .0
        .crear_pedido(&Autor::sistema(), empresa(), nuevo)
        .await
        .unwrap()
        .id;
    (almacen, id)
}

/// Pide el enlace con ese límite, esas marcas visibles y ese actor.
async fn pedir(
    (almacen, pedido): &(Almacen, PedidoId),
    quien: &Actor,
    ve: MarcasVisibles,
    limite: Option<OffsetDateTime>,
    monto: MontoDelEnlace,
) -> Result<EnlaceVista, ErrorServicioVentas> {
    let s = ServicioEnlacesDePagina::nuevo(
        almacen.clone(),
        EmpresaDoble(Some(EstadoEmpresa::Activa)),
        MarcasDoble(ve),
        Limite(limite),
        Paginas,
        RelojFijo,
    );
    let datos = DatosEnlaceDePagina { monto, enviado: true };
    s.crear_enlace_de_pagina(quien, empresa(), *pedido, datos).await
}

fn atencion() -> Actor {
    actor(1, &[Permiso::InscripcionesManejar])
}

#[tokio::test]
async fn el_enlace_lleva_su_codigo_y_dura_hasta_el_limite_de_la_inscripcion() {
    let c = con_pedido().await;
    let limite = Some(ahora() + Duration::days(2));
    let v = pedir(
        &c,
        &atencion(),
        MarcasVisibles::Todas,
        limite,
        MontoDelEnlace::Total,
    )
    .await
    .unwrap();
    assert_eq!(v.monto_centimos, 28_000);
    let guardados = c.0.1.lock().unwrap();
    match &guardados[0] {
        Cambio::EnlaceRegistrado {
            codigo: Some(codigo),
            vence_en,
            enviado_en,
            ..
        } => {
            assert!(v.url.ends_with(codigo.como_texto()));
            assert_eq!((*vence_en, *enviado_en), (limite, Some(ahora())));
        }
        otro => panic!("{otro:?}"),
    }
}

#[tokio::test]
async fn el_saldo_descuenta_lo_ya_pagado_y_lo_pagado_completo_no_da_enlace() {
    let c = con_pedido().await;
    let pagar = |centimos| c.0.0.con_pago_aprobado(c.1, centimos);
    pagar(14_000);
    let v = pedir(
        &c,
        &atencion(),
        MarcasVisibles::Todas,
        None,
        MontoDelEnlace::Saldo,
    )
    .await;
    assert_eq!(v.unwrap().monto_centimos, 14_000);
    pagar(14_000);
    let v = pedir(
        &c,
        &atencion(),
        MarcasVisibles::Todas,
        None,
        MontoDelEnlace::Saldo,
    )
    .await;
    assert_eq!(v, Err(ErrorVentas::dato("monto", "debe ser mayor que 0").into()));
}

#[tokio::test]
async fn no_nace_vencido_ni_de_un_pedido_anulado() {
    let c = con_pedido().await;
    let ayer = Some(ahora() - Duration::days(1));
    let v = pedir(
        &c,
        &atencion(),
        MarcasVisibles::Todas,
        ayer,
        MontoDelEnlace::Total,
    )
    .await;
    assert!(matches!(
        v,
        Err(ErrorServicioVentas::Dominio(ErrorVentas::Dato {
            campo: "enlace",
            ..
        }))
    ));
    c.0.0
        .sobre_pedido(&Autor::sistema(), empresa(), Objetivo::Pedido(c.1), |_, _| {
            Ok(Cambio::Anulado)
        })
        .await
        .unwrap();
    let v = pedir(
        &c,
        &atencion(),
        MarcasVisibles::Todas,
        None,
        MontoDelEnlace::Total,
    )
    .await;
    assert_eq!(v, Err(ErrorVentas::dato("pedido", "está anulado").into()));
    assert!(c.0.1.lock().unwrap().is_empty());
}

#[tokio::test]
async fn pide_permiso_y_ver_la_marca() {
    // Seguridad: permiso, empresa ajena y marca que no se ve
    let c = con_pedido().await;
    let total = MontoDelEnlace::Total;
    let sin = actor(1, &[Permiso::PagosValidar]);
    let todas = || MarcasVisibles::Todas;
    assert_eq!(
        pedir(&c, &sin, todas(), None, total).await,
        Err(ErrorServicioVentas::SinPermiso)
    );
    assert_eq!(
        pedir(&c, &ajeno(), todas(), None, total).await,
        Err(ErrorServicioVentas::EmpresaNoExiste)
    );
    let otra = MarcasVisibles::Solo([MarcaId::desde(Uuid::from_u128(8))].into());
    assert_eq!(
        pedir(&c, &atencion(), otra, None, total).await,
        Err(ErrorServicioVentas::NoExiste("el pedido"))
    );
}

#[tokio::test]
async fn pasado_el_limite_solo_se_crea_para_cobrar_el_saldo_de_un_pedido_confirmado() {
    // Aceptación: 029-A1 (dueño, 2026-12-21)
    let c = con_pedido().await;
    let ayer = Some(ahora() - Duration::days(1));
    c.0.0.confirmar_para_prueba(c.1);
    c.0.0.con_pago_aprobado(c.1, 14_000);
    let v = pedir(
        &c,
        &atencion(),
        MarcasVisibles::Todas,
        ayer,
        MontoDelEnlace::Saldo,
    )
    .await;
    assert_eq!(v.unwrap().monto_centimos, 14_000);
}
