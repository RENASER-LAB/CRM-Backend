//! Dobles en memoria de los puertos de ventas, con el mismo contrato que el adaptador de PostgreSQL (LSP): bloquean por
//! pedido, escriben el cambio y anotan una «auditoría» en una lista. Más los actores y las horas de las pruebas.
#![allow(dead_code)]

use kernel::{
    Actor, Autor, EmpresaId, ErrorAlmacen, Limite, MarcaId, MarcasVisibles, Membresia, Permiso, UsuarioId,
};
use std::collections::HashMap;
use std::sync::Mutex;
use time::{Date, Month, OffsetDateTime, PrimitiveDateTime, Time, UtcOffset};
use uuid::Uuid;
use ventas_api::{ItemPedidoId, PagoId, PedidoId, ProductoId, ReembolsoId, ReembolsoPorAprobar};
use ventas_application::ports::outbound::{
    ActualizarPedido, AlmacenDeCapturas, Cambio, CapturaLeida, CargarProductos, CifrasDeCobro,
    ComprobanteDePago, ConsultaEmpresa, CrearPedido, ErrorCaptura, ErrorGuardar, EstadoEmpresa,
    GuardarProducto, LeerCobros, LeerCompras, LeerComprobantes, LeerMarcasVisibles, LeerProductos,
    LeerReembolsos, Objetivo, PagoDeCifras, PedidoCargado, PedidoGuardado, PedidoPorGuardar,
    PreguntaDeCompra, ProductoCargado, ProductoDeLista, ReembolsoCargado, Reloj, ResolverPedido,
    SeparacionDelPedido,
};
use ventas_domain::{
    Captura, ErrorVentas, EstadoPago, EstadoPedido, Moneda, Monto, Pago, Pedido, Producto, TipoProducto, Via,
};

/// La hora fija de las pruebas: 2026-12-16 10:00 en Lima.
pub fn ahora() -> OffsetDateTime {
    let fecha = Date::from_calendar_date(2026, Month::December, 16).unwrap();
    PrimitiveDateTime::new(fecha, Time::from_hms(10, 0, 0).unwrap())
        .assume_offset(UtcOffset::from_hms(-5, 0, 0).unwrap())
}

pub struct RelojFijo;

impl Reloj for RelojFijo {
    /// Siempre la misma hora.
    fn ahora(&self) -> OffsetDateTime {
        ahora()
    }
}

/// La empresa de las pruebas.
pub fn empresa() -> EmpresaId {
    EmpresaId::desde(Uuid::from_u128(1))
}

/// Una persona con membresía activa en la empresa y los permisos dados.
pub fn actor(n: u128, permisos: &[Permiso]) -> Actor {
    Actor {
        usuario: Some(UsuarioId::desde(Uuid::from_u128(n))),
        admin_plataforma: false,
        membresias: vec![Membresia {
            empresa: empresa(),
            rol: "Prueba".into(),
            permisos: permisos.to_vec(),
            marcas: None,
            activa: true,
        }],
    }
}

/// Una persona que no pertenece a la empresa.
pub fn ajeno() -> Actor {
    Actor {
        usuario: Some(UsuarioId::desde(Uuid::from_u128(99))),
        admin_plataforma: false,
        membresias: vec![],
    }
}

pub struct EmpresaDoble(pub Option<EstadoEmpresa>);

impl ConsultaEmpresa for EmpresaDoble {
    /// El estado fijo de la prueba.
    async fn estado(&self, _: EmpresaId) -> Result<Option<EstadoEmpresa>, ErrorAlmacen> {
        Ok(self.0)
    }
}

pub struct SeparacionDoble(pub Option<u8>);

impl SeparacionDelPedido for SeparacionDoble {
    /// El porcentaje fijo de la prueba.
    async fn porcentaje(&self, _: EmpresaId, _: &[ItemPedidoId]) -> Result<Option<u8>, ErrorAlmacen> {
        Ok(self.0)
    }
}

/// Un pedido en memoria.
#[derive(Clone)]
pub struct PedidoMem {
    pub pedido: Pedido,
    pub pagos: Vec<Pago>,
    pub reembolsos: Vec<ReembolsoCargado>,
    pub items: Vec<ItemPedidoId>,
}

#[derive(Default)]
pub struct Estado {
    pub productos: HashMap<ProductoId, Producto>,
    pub pedidos: HashMap<PedidoId, PedidoMem>,
    pub operaciones: Vec<(String, String)>,
    pub auditoria: Vec<String>,
    pub siguiente: u128,
}

/// El almacén en memoria: implementa todos los puertos de escritura y de lectura.
#[derive(Default)]
pub struct Memoria {
    pub estado: Mutex<Estado>,
    /// El comprobante de cada pago, anotado al registrarlo.
    pub comprobantes: Mutex<HashMap<Uuid, Uuid>>,
}

impl Memoria {
    /// Un id nuevo, como los que genera la base.
    fn id(e: &mut Estado) -> Uuid {
        e.siguiente += 1;
        Uuid::from_u128(1000 + e.siguiente)
    }

    /// Mete un producto ya armado y devuelve su id.
    pub fn con_producto(&self, producto: Producto) -> ProductoId {
        let mut e = self.estado.lock().unwrap();
        let id = ProductoId::desde(Self::id(&mut e));
        e.productos.insert(id, producto);
        id
    }

    /// Deja el pedido confirmado, como si ya hubiera pagado su separación.
    pub fn confirmar_para_prueba(&self, pedido: PedidoId) {
        let mut e = self.estado.lock().unwrap();
        e.pedidos.get_mut(&pedido).unwrap().pedido.confirmar().unwrap();
    }

    /// Entra por pasarela un pago ya aprobado al pedido.
    pub fn con_pago_aprobado(&self, pedido: PedidoId, centimos: i64) {
        let mut e = self.estado.lock().unwrap();
        let id = Self::id(&mut e);
        let p = e.pedidos.get_mut(&pedido).unwrap();
        let monto = Monto::nuevo(centimos, p.pedido.moneda()).unwrap();
        p.pagos.push(Pago::recibir(id, Via::Niubiz, monto, ahora()));
    }

    /// Las anotaciones de auditoría, en orden.
    pub fn auditoria(&self) -> Vec<String> {
        self.estado.lock().unwrap().auditoria.clone()
    }

    /// Una copia del pedido.
    pub fn pedido(&self, id: PedidoId) -> PedidoMem {
        self.estado.lock().unwrap().pedidos[&id].clone()
    }
}

impl GuardarProducto for Memoria {
    /// Guarda el producto y anota «crear».
    async fn crear(&self, _: &Autor, _: EmpresaId, p: &Producto) -> Result<ProductoId, ErrorGuardar> {
        let mut e = self.estado.lock().unwrap();
        let id = ProductoId::desde(Self::id(&mut e));
        e.productos.insert(id, p.clone());
        e.auditoria.push("producto:crear".into());
        Ok(id)
    }

    /// Aplica el cambio a una copia y, si el dominio lo acepta, la guarda.
    async fn actualizar<F>(
        &self,
        _: &Autor,
        _: EmpresaId,
        id: ProductoId,
        cambiar: F,
    ) -> Result<Producto, ErrorGuardar>
    where
        F: FnOnce(&mut Producto) -> Result<(), ErrorVentas> + Send,
    {
        let mut e = self.estado.lock().unwrap();
        let mut copia = e
            .productos
            .get(&id)
            .cloned()
            .ok_or(ErrorGuardar::NoExiste("el producto"))?;
        cambiar(&mut copia)?;
        e.productos.insert(id, copia.clone());
        e.auditoria.push("producto:actualizar".into());
        Ok(copia)
    }
}

impl CargarProductos for Memoria {
    /// Los productos pedidos que existen.
    async fn cargar(&self, _: EmpresaId, ids: &[ProductoId]) -> Result<Vec<ProductoCargado>, ErrorAlmacen> {
        let e = self.estado.lock().unwrap();
        Ok(ids
            .iter()
            .filter_map(|i| {
                e.productos.get(i).map(|p| ProductoCargado {
                    id: *i,
                    producto: p.clone(),
                })
            })
            .collect())
    }
}

impl CrearPedido for Memoria {
    /// Guarda el pedido con ids nuevos para él y sus ítems.
    async fn crear_pedido(
        &self,
        _: &Autor,
        _: EmpresaId,
        n: PedidoPorGuardar<'_>,
    ) -> Result<PedidoGuardado, ErrorGuardar> {
        let mut e = self.estado.lock().unwrap();
        let id = PedidoId::desde(Self::id(&mut e));
        let items: Vec<ItemPedidoId> = n
            .pedido
            .items()
            .iter()
            .map(|_| ItemPedidoId::desde(Self::id(&mut e)))
            .collect();
        let mem = PedidoMem {
            pedido: n.pedido.clone(),
            pagos: vec![],
            reembolsos: vec![],
            items: items.clone(),
        };
        e.pedidos.insert(id, mem);
        e.auditoria.push("pedido:crear".into());
        Ok(PedidoGuardado { id, items })
    }
}

impl ResolverPedido for Memoria {
    /// Los ítems del pedido.
    async fn items_de(&self, _: EmpresaId, pedido: PedidoId) -> Result<Vec<ItemPedidoId>, ErrorAlmacen> {
        Ok(self
            .estado
            .lock()
            .unwrap()
            .pedidos
            .get(&pedido)
            .map(|p| p.items.clone())
            .unwrap_or_default())
    }

    /// Las marcas de los productos del pedido del objetivo, o `None` si no está.
    async fn marcas_de(
        &self,
        _: EmpresaId,
        objetivo: Objetivo,
    ) -> Result<Option<Vec<MarcaId>>, ErrorAlmacen> {
        let e = self.estado.lock().unwrap();
        let pedido = match objetivo {
            Objetivo::Pedido(p) => e.pedidos.get(&p),
            Objetivo::Pago(g) => e
                .pedidos
                .values()
                .find(|p| p.pagos.iter().any(|x| x.id() == g.valor())),
            Objetivo::Reembolso(r) => e
                .pedidos
                .values()
                .find(|p| p.reembolsos.iter().any(|x| x.id == r)),
        };
        Ok(pedido.map(|p| {
            let mut marcas: Vec<MarcaId> = p
                .pedido
                .items()
                .iter()
                .filter_map(|i| {
                    e.productos
                        .get(&ProductoId::desde(i.producto()))
                        .map(|pr| pr.marca())
                })
                .collect();
            marcas.dedup();
            marcas
        }))
    }

    /// El pedido que tiene ese pago.
    async fn de_pago(&self, _: EmpresaId, pago: PagoId) -> Result<Option<PedidoId>, ErrorAlmacen> {
        let e = self.estado.lock().unwrap();
        Ok(e.pedidos
            .iter()
            .find(|(_, p)| p.pagos.iter().any(|x| x.id() == pago.valor()))
            .map(|(i, _)| *i))
    }
}

impl ActualizarPedido for Memoria {
    /// Hace lo que el adaptador real: ubica el pedido, corre el cierre, aplica el cambio y anota la auditoría.
    async fn sobre_pedido<F>(
        &self,
        _: &Autor,
        _: EmpresaId,
        objetivo: Objetivo,
        decidir: F,
    ) -> Result<Cambio, ErrorGuardar>
    where
        F: FnOnce(&PedidoCargado, Uuid) -> Result<Cambio, ErrorVentas> + Send,
    {
        let mut e = self.estado.lock().unwrap();
        let id = match objetivo {
            Objetivo::Pedido(p) => e.pedidos.contains_key(&p).then_some(p),
            Objetivo::Pago(g) => e
                .pedidos
                .iter()
                .find(|(_, p)| p.pagos.iter().any(|x| x.id() == g.valor()))
                .map(|(i, _)| *i),
            Objetivo::Reembolso(r) => e
                .pedidos
                .iter()
                .find(|(_, p)| p.reembolsos.iter().any(|x| x.id == r))
                .map(|(i, _)| *i),
        }
        .ok_or(ErrorGuardar::NoExiste("el pedido"))?;
        let mem = e.pedidos[&id].clone();
        let cargado = PedidoCargado {
            id,
            pedido: mem.pedido.clone(),
            pagos: mem.pagos.clone(),
            reembolsos: mem.reembolsos.clone(),
        };
        let nuevo_id = Self::id(&mut e);
        let cambio = decidir(&cargado, nuevo_id)?;
        let mut m = mem;
        let nota = match &cambio {
            Cambio::Anulado => {
                m.pedido.anular()?;
                "pedido:anular"
            }
            Cambio::EnlaceRegistrado { .. } => "enlace:crear",
            Cambio::PagoRegistrado {
                pago,
                id_externo,
                comprobante,
                ..
            } => {
                if let Some(x) = id_externo {
                    let clave = (pago.via().como_texto().to_owned(), x.clone());
                    if e.operaciones.contains(&clave) {
                        return Err(ErrorGuardar::OperacionRepetida);
                    }
                    e.operaciones.push(clave);
                }
                m.pagos.push(*pago);
                if let Some(archivo) = comprobante {
                    self.comprobantes.lock().unwrap().insert(pago.id(), *archivo);
                }
                "pago:crear"
            }
            Cambio::PagoRevisado {
                pago,
                confirma_pedido,
            } => {
                let sitio = m
                    .pagos
                    .iter_mut()
                    .find(|p| p.id() == pago.id())
                    .ok_or(ErrorGuardar::NoExiste("el pago"))?;
                *sitio = *pago;
                if *confirma_pedido {
                    m.pedido.confirmar()?;
                }
                if pago.estado() == EstadoPago::Aprobado {
                    "pago:aprobar"
                } else {
                    "pago:rechazar"
                }
            }
            Cambio::ReembolsoRegistrado { id, reembolso } => {
                m.reembolsos.push(ReembolsoCargado {
                    id: *id,
                    reembolso: reembolso.clone(),
                });
                "reembolso:crear"
            }
            Cambio::ReembolsoAprobado { id, reembolso } => {
                let sitio = m
                    .reembolsos
                    .iter_mut()
                    .find(|r| r.id == *id)
                    .ok_or(ErrorGuardar::NoExiste("el reembolso"))?;
                sitio.reembolso = reembolso.clone();
                "reembolso:aprobar"
            }
            Cambio::ReembolsoRechazado { id, reembolso } => {
                let sitio = m
                    .reembolsos
                    .iter_mut()
                    .find(|r| r.id == *id)
                    .ok_or(ErrorGuardar::NoExiste("el reembolso"))?;
                sitio.reembolso = reembolso.clone();
                "reembolso:rechazar"
            }
        };
        e.pedidos.insert(id, m);
        e.auditoria.push(nota.into());
        Ok(cambio)
    }
}

impl LeerProductos for Memoria {
    /// ¿Está el producto?
    async fn existe(&self, _: EmpresaId, p: ProductoId) -> Result<bool, ErrorAlmacen> {
        Ok(self.estado.lock().unwrap().productos.contains_key(&p))
    }

    /// Los productos pedidos que están.
    async fn de_ids(&self, _: EmpresaId, ids: &[ProductoId]) -> Result<Vec<ProductoDeLista>, ErrorAlmacen> {
        let e = self.estado.lock().unwrap();
        Ok(ids
            .iter()
            .filter_map(|i| e.productos.get(i).map(|p| de_lista(*i, p)))
            .collect())
    }

    /// Los productos de una clase de esas marcas.
    async fn por_marcas(
        &self,
        _: EmpresaId,
        tipo: TipoProducto,
        marcas: Option<&[MarcaId]>,
    ) -> Result<Vec<ProductoDeLista>, ErrorAlmacen> {
        let e = self.estado.lock().unwrap();
        Ok(e.productos
            .iter()
            .filter(|(_, p)| p.tipo() == tipo && marcas.is_none_or(|m| m.contains(&p.marca())))
            .map(|(i, p)| de_lista(*i, p))
            .collect())
    }
}

/// La fila de lista de un producto.
fn de_lista(id: ProductoId, p: &Producto) -> ProductoDeLista {
    ProductoDeLista {
        id,
        marca: p.marca(),
        responsable: p.responsable(),
        nombre: p.nombre().to_owned(),
        tipo: p.tipo(),
        precio: p.precio(),
        estado: p.estado(),
    }
}

impl LeerCompras for Memoria {
    /// Nadie compró nada en el doble: las pruebas de esta pregunta están en la integración con PostgreSQL.
    async fn compraron_despues(
        &self,
        _: EmpresaId,
        _: &[PreguntaDeCompra],
    ) -> Result<Vec<PreguntaDeCompra>, ErrorAlmacen> {
        Ok(vec![])
    }
}

impl LeerReembolsos for &Memoria {
    /// Ninguna por aprobar en el doble: las pruebas de esta pregunta están en la integración con PostgreSQL.
    async fn por_aprobar(
        &self,
        _: EmpresaId,
        _: Option<&[MarcaId]>,
        _: Limite,
    ) -> Result<Vec<ReembolsoPorAprobar>, ErrorAlmacen> {
        Ok(vec![])
    }
}

impl LeerCobros for Memoria {
    /// Las cifras de cada ítem, sumadas como lo haría la base: aprobados menos reembolsos aprobados, con sus pagos.
    async fn cifras_de_items(
        &self,
        _: EmpresaId,
        items: &[ItemPedidoId],
    ) -> Result<Vec<CifrasDeCobro>, ErrorAlmacen> {
        let e = self.estado.lock().unwrap();
        let mut salida = vec![];
        for (id, p) in &e.pedidos {
            for item in p.items.iter().filter(|i| items.contains(i)) {
                let moneda: Moneda = p.pedido.moneda();
                let aprobados: i64 = p
                    .pagos
                    .iter()
                    .filter(|x| x.cuenta())
                    .map(|x| x.monto().centimos())
                    .sum();
                let suma = |solo_aprobados: bool, pago: Option<uuid::Uuid>| -> i64 {
                    p.reembolsos
                        .iter()
                        .filter(|r| pago.is_none_or(|g| r.reembolso.pago() == g))
                        .filter(|r| !solo_aprobados || r.reembolso.aprobado().is_some())
                        .map(|r| r.reembolso.monto().centimos())
                        .sum()
                };
                let pagos = p
                    .pagos
                    .iter()
                    .map(|x| PagoDeCifras {
                        id: x.id(),
                        via: x.via(),
                        monto: x.monto(),
                        estado: x.estado(),
                        recibido_en: x.recibido_en(),
                        comprobante: None,
                        reembolsado: Monto::nuevo(suma(false, Some(x.id())), moneda).unwrap(),
                    })
                    .collect();
                salida.push(CifrasDeCobro {
                    item: *item,
                    pedido: *id,
                    total: p.pedido.total(),
                    pagado: Monto::nuevo(aprobados - suma(true, None), moneda).unwrap(),
                    enlace_enviado: false,
                    enlaces: 0,
                    pagos,
                    anulado: p.pedido.estado() == ventas_domain::EstadoPedido::Anulado,
                });
            }
        }
        Ok(salida)
    }
}

/// Todos los permisos de ventas, para el actor que lo puede todo.
pub const PERMISOS_VENTAS: [Permiso; 5] = [
    Permiso::ProductosManejar,
    Permiso::InscripcionesManejar,
    Permiso::PagosValidar,
    Permiso::ReembolsosRegistrar,
    Permiso::ReembolsosAprobar,
];

pub fn estado_pedido(m: &PedidoMem) -> EstadoPedido {
    m.pedido.estado()
}

pub fn pago_id(id: Uuid) -> PagoId {
    PagoId::desde(id)
}

pub fn reembolso_id(id: Uuid) -> ReembolsoId {
    ReembolsoId::desde(id)
}

impl LeerProductos for &Memoria {
    /// Lo mismo que [`Memoria`], para pasarla prestada a las consultas.
    async fn existe(&self, e: EmpresaId, p: ProductoId) -> Result<bool, ErrorAlmacen> {
        (**self).existe(e, p).await
    }

    /// Lo mismo que [`Memoria`].
    async fn de_ids(&self, e: EmpresaId, ids: &[ProductoId]) -> Result<Vec<ProductoDeLista>, ErrorAlmacen> {
        (**self).de_ids(e, ids).await
    }

    /// Lo mismo que [`Memoria`].
    async fn por_marcas(
        &self,
        e: EmpresaId,
        t: TipoProducto,
        m: Option<&[MarcaId]>,
    ) -> Result<Vec<ProductoDeLista>, ErrorAlmacen> {
        (**self).por_marcas(e, t, m).await
    }
}

impl LeerCompras for &Memoria {
    /// Lo mismo que [`Memoria`].
    async fn compraron_despues(
        &self,
        e: EmpresaId,
        p: &[PreguntaDeCompra],
    ) -> Result<Vec<PreguntaDeCompra>, ErrorAlmacen> {
        (**self).compraron_despues(e, p).await
    }
}

impl LeerCobros for &Memoria {
    /// Lo mismo que [`Memoria`], para pasarla prestada a las consultas.
    async fn cifras_de_items(
        &self,
        e: EmpresaId,
        items: &[ItemPedidoId],
    ) -> Result<Vec<CifrasDeCobro>, ErrorAlmacen> {
        (**self).cifras_de_items(e, items).await
    }
}

/// Las marcas que ve el actor, fijas para la prueba.
pub struct MarcasDoble(pub MarcasVisibles);

impl LeerMarcasVisibles for MarcasDoble {
    /// Lo mismo para cualquier persona.
    async fn marcas_visibles(&self, _: EmpresaId, _: UsuarioId) -> Result<MarcasVisibles, ErrorAlmacen> {
        Ok(self.0.clone())
    }
}

/// El almacén de capturas en memoria: guarda los bytes con un id nuevo y los devuelve.
#[derive(Default)]
pub struct CapturasMem {
    pub guardadas: Mutex<HashMap<Uuid, (Vec<u8>, ventas_domain::TipoCaptura)>>,
    pub descartadas: Mutex<Vec<Uuid>>,
}

impl AlmacenDeCapturas for CapturasMem {
    /// Guarda con un id nuevo, o devuelve el de los mismos bytes si ya estaban (como archivos).
    async fn guardar(&self, _: EmpresaId, c: &Captura, _: Option<UsuarioId>) -> Result<Uuid, ErrorCaptura> {
        let mut g = self.guardadas.lock().unwrap();
        if let Some((id, _)) = g.iter().find(|(_, (b, _))| b == c.bytes()) {
            return Ok(*id);
        }
        let id = Uuid::from_u128(5000 + g.len() as u128);
        g.insert(id, (c.bytes().to_vec(), c.tipo()));
        Ok(id)
    }

    /// Devuelve lo guardado.
    async fn leer(&self, _: EmpresaId, id: Uuid) -> Result<Option<CapturaLeida>, ErrorCaptura> {
        Ok(self
            .guardadas
            .lock()
            .unwrap()
            .get(&id)
            .map(|(b, t)| CapturaLeida {
                bytes: b.clone(),
                tipo: *t,
            }))
    }

    /// Quita lo guardado y lo anota.
    async fn descartar(&self, _: EmpresaId, id: Uuid) -> Result<(), ErrorCaptura> {
        self.guardadas.lock().unwrap().remove(&id);
        self.descartadas.lock().unwrap().push(id);
        Ok(())
    }
}

impl LeerComprobantes for Memoria {
    /// El comprobante del pago (el doble no los guarda: siempre `None`) y las marcas de su pedido.
    async fn del_pago(
        &self,
        e: EmpresaId,
        pago: ventas_api::PagoId,
    ) -> Result<Option<ComprobanteDePago>, ErrorAlmacen> {
        let marcas = self.marcas_de(e, Objetivo::Pago(pago)).await?;
        Ok(marcas.map(|marcas| ComprobanteDePago {
            comprobante: self.comprobantes.lock().unwrap().get(&pago.valor()).copied(),
            marcas,
        }))
    }
}

impl LeerComprobantes for &Memoria {
    /// Lo mismo que [`Memoria`].
    async fn del_pago(
        &self,
        e: EmpresaId,
        pago: ventas_api::PagoId,
    ) -> Result<Option<ComprobanteDePago>, ErrorAlmacen> {
        (**self).del_pago(e, pago).await
    }
}

/// El almacén de capturas prestado, para pasarlo a las consultas sin perder el que mira la prueba.
pub struct CapturasEnMemoria<'a>(pub &'a CapturasMem);

impl AlmacenDeCapturas for CapturasEnMemoria<'_> {
    /// Lo mismo que [`CapturasMem`].
    async fn guardar(&self, e: EmpresaId, c: &Captura, por: Option<UsuarioId>) -> Result<Uuid, ErrorCaptura> {
        self.0.guardar(e, c, por).await
    }

    /// Lo mismo que [`CapturasMem`].
    async fn leer(&self, e: EmpresaId, id: Uuid) -> Result<Option<CapturaLeida>, ErrorCaptura> {
        self.0.leer(e, id).await
    }

    /// Lo mismo que [`CapturasMem`].
    async fn descartar(&self, e: EmpresaId, id: Uuid) -> Result<(), ErrorCaptura> {
        self.0.descartar(e, id).await
    }
}
