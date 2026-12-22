//! Compone eventos y lo une con ventas (spec 020, T5). Lo que cruza los dos módulos va en la MISMA transacción: crear el
//! producto de un evento, cambiarlo y crear el pedido de una inscripción ([`VentasDeEventos`]), y al revés, que un pago
//! aprobado confirme la inscripción y un pedido anulado la cancele ([`EngancheDeEventos`]). Los dos adaptadores de salida no se
//! conocen (architecture-tests lo prohíbe): solo aquí se juntan.

use crate::{ConsultasDeContactos, ConsultasDeEmpresas, PersonasConMarcas, personas_con_marcas};
use contactos_api::{ConsultaContactos, ContactoResumen, ErrorBuscarContactos, ErrorResumenes};
use empresas_application::ServicioConsultasEmpresas;
use empresas_outbound::LecturaEmpresasPg;
use eventos_application::{
    ComandosDeEspera, ComandosDeEventos, ComandosDeInscripciones, ComandosDePuerta, ConsultasDeEventos,
    Entorno, ErrorDeEventos, ErrorEventos, TrabajoDeOfertas,
};
use eventos_outbound::{
    CambioDeProducto, ContactosPorApi, EmpresasPorApi, EscrituraEventosPg, LecturaEventosPg,
    MarcasVisiblesDeUsuarios, OfertasVencidasPg, RelojDelSistema, SinPlantillasAsignadas,
    VentasEnTransaccion, VentasPorApi, cancelar_inscripciones_de_items, confirmar_inscripciones_de_items,
    limite_de_pago_de_items, separacion_de_items,
};
use kernel::{Autor, ContactoId, EmpresaId, ErrorAlmacen};
use sqlx::{PgConnection, PgPool};
use std::sync::Arc;
use uuid::Uuid;
use ventas_api::{
    EdicionDeProducto, ErrorVentasApi, ItemPedidoId, NuevoProductoDeEvento, PedidoCreado, PedidoNuevo,
    ProductoId,
};
use ventas_application::ServicioConsultasVentas;
use ventas_application::ports::outbound::{ErrorGuardar, LimiteDelPedido, SeparacionDelPedido};
use ventas_outbound::{AlCambiarPedido, CambioDePedido, LecturaVentasPg, TipoDeCambio};

/// Lo que eventos le pide a ventas dentro de su transacción, con las funciones de `ventas-outbound` que reciben esa conexión.
#[derive(Clone, Copy, Default)]
pub struct VentasDeEventos;

impl VentasEnTransaccion for VentasDeEventos {
    /// Llama a [`ventas_outbound::crear_producto_de_evento_en`].
    async fn crear_producto_de_evento(
        &self,
        transaccion: &mut PgConnection,
        empresa: EmpresaId,
        autor: &Autor,
        producto: NuevoProductoDeEvento,
    ) -> Result<ProductoId, ErrorVentasApi> {
        ventas_outbound::crear_producto_de_evento_en(transaccion, autor, empresa, &producto).await
    }

    /// Llama a [`ventas_outbound::cambiar_producto_en`] con lo que se leyó y lo nuevo de cada dato que cambia.
    async fn cambiar_producto(
        &self,
        transaccion: &mut PgConnection,
        empresa: EmpresaId,
        autor: &Autor,
        cambio: &CambioDeProducto,
    ) -> Result<(), ErrorVentasApi> {
        let edicion = EdicionDeProducto {
            nombre: cambio.nombre.clone(),
            precio_centimos: cambio.precio_centimos,
        };
        ventas_outbound::cambiar_producto_en(transaccion, autor, empresa, cambio.producto, &edicion).await
    }

    /// Llama a [`ventas_outbound::crear_pedido_en`].
    async fn crear_pedido(
        &self,
        transaccion: &mut PgConnection,
        empresa: EmpresaId,
        autor: &Autor,
        pedido: PedidoNuevo,
    ) -> Result<PedidoCreado, ErrorVentasApi> {
        ventas_outbound::crear_pedido_en(transaccion, autor, empresa, &pedido).await
    }

    /// Llama a [`ventas_outbound::anular_pedido_del_item_en`].
    async fn anular_pedido_del_item(
        &self,
        transaccion: &mut PgConnection,
        empresa: EmpresaId,
        autor: &Autor,
        item: ItemPedidoId,
    ) -> Result<(), ErrorVentasApi> {
        ventas_outbound::anular_pedido_del_item_en(transaccion, autor, empresa, item).await
    }
}

/// Lo que eventos hace cuando cambia un pedido de ventas, en la transacción del cambio y a nombre de quien lo hizo: un pago
/// aprobado o un pedido confirmado confirman las inscripciones de sus ítems; un pedido anulado las cancela y libera su cupo,
/// salvo que alguien ya haya ingresado (`YaIngreso`).
/// Si falla, ventas deshace también su cambio.
#[derive(Clone, Copy, Default)]
pub struct EngancheDeEventos;

impl AlCambiarPedido for EngancheDeEventos {
    /// Elige el paso según [`TipoDeCambio`] y llama a la función de `eventos-outbound` con los ítems del pedido.
    async fn al_cambiar(
        &self,
        transaccion: &mut PgConnection,
        cambio: &CambioDePedido,
    ) -> Result<(), ErrorGuardar> {
        let items: Vec<Uuid> = cambio.items.iter().map(|i| i.item.valor()).collect();
        match cambio.tipo {
            TipoDeCambio::PagoAprobado | TipoDeCambio::PedidoConfirmado => {
                confirmar_inscripciones_de_items(transaccion, cambio.empresa, &cambio.autor, &items).await?;
            }
            TipoDeCambio::PedidoAnulado => {
                cancelar_inscripciones_de_items(transaccion, cambio.empresa, &cambio.autor, &items)
                    .await
                    .map_err(|e| match e {
                        ErrorDeEventos::Regla(ErrorEventos::YaIngreso) => ErrorGuardar::YaIngreso,
                        ErrorDeEventos::Almacen(a) => a.into(),
                        otro => ErrorAlmacen::Interno(otro.to_string()).into(),
                    })?;
            }
            TipoDeCambio::PagoRechazado | TipoDeCambio::ReembolsoAprobado => {}
        }
        Ok(())
    }
}

/// La separación de un pedido, que es del evento de sus ítems: la da [`separacion_de_items`].
#[derive(Clone)]
pub struct SeparacionDeEventos(pub PgPool);

impl SeparacionDelPedido for SeparacionDeEventos {
    /// El porcentaje del evento de esos ítems, o `None` si no son de un evento.
    async fn porcentaje(
        &self,
        empresa: EmpresaId,
        items: &[ItemPedidoId],
    ) -> Result<Option<u8>, ErrorAlmacen> {
        let items: Vec<Uuid> = items.iter().map(|i| i.valor()).collect();
        separacion_de_items(&self.0, empresa, &items).await
    }
}

impl LimiteDelPedido for SeparacionDeEventos {
    /// El límite de pago de la inscripción de esos ítems: lo da [`limite_de_pago_de_items`].
    async fn limite_de_pago(
        &self,
        empresa: EmpresaId,
        items: &[ItemPedidoId],
    ) -> Result<Option<time::OffsetDateTime>, ErrorAlmacen> {
        let items: Vec<Uuid> = items.iter().map(|i| i.valor()).collect();
        limite_de_pago_de_items(&self.0, empresa, &items).await
    }
}

/// Las consultas de contactos compartidas por varios módulos, como [`ConsultaContactos`].
#[derive(Clone)]
pub struct ContactosCompartidos(pub Arc<ConsultasDeContactos>);

impl ConsultaContactos for ContactosCompartidos {
    /// Llama a [`ConsultaContactos::resumen`] del servicio compartido.
    async fn resumen(
        &self,
        empresa: EmpresaId,
        contacto: ContactoId,
    ) -> Result<Option<ContactoResumen>, ErrorAlmacen> {
        self.0.resumen(empresa, contacto).await
    }

    /// Llama a [`ConsultaContactos::resumenes`] del servicio compartido.
    async fn resumenes(
        &self,
        empresa: EmpresaId,
        contactos: &[ContactoId],
    ) -> Result<Vec<ContactoResumen>, ErrorResumenes> {
        self.0.resumenes(empresa, contactos).await
    }

    /// Llama a [`ConsultaContactos::buscar`] del servicio compartido.
    async fn buscar(
        &self,
        empresa: EmpresaId,
        texto: &str,
        limite: u16,
    ) -> Result<Vec<ContactoResumen>, ErrorBuscarContactos> {
        self.0.buscar(empresa, texto, limite).await
    }
}

/// El entorno de cada servicio de eventos: la empresa, las marcas que ve la persona y la hora.
type EntornoDeEventos = Entorno<
    EmpresasPorApi<ConsultasDeEmpresas>,
    MarcasVisiblesDeUsuarios<PersonasConMarcas>,
    RelojDelSistema,
>;
/// Lo que eventos lee de ventas.
type Ventas = VentasPorApi<ServicioConsultasVentas<LecturaVentasPg>>;
/// La escritura de eventos, que crea y cambia en ventas en la misma transacción.
type Escritura = EscrituraEventosPg<VentasDeEventos>;

pub type ComandosDeEventosArmados = ComandosDeEventos<
    EmpresasPorApi<ConsultasDeEmpresas>,
    MarcasVisiblesDeUsuarios<PersonasConMarcas>,
    RelojDelSistema,
    Ventas,
    SinPlantillasAsignadas,
    LecturaEventosPg,
    Escritura,
    Escritura,
>;
pub type ComandosDeInscripcionesArmados = ComandosDeInscripciones<
    EmpresasPorApi<ConsultasDeEmpresas>,
    MarcasVisiblesDeUsuarios<PersonasConMarcas>,
    RelojDelSistema,
    Ventas,
    LecturaEventosPg,
    Ventas,
    Escritura,
    Escritura,
>;
pub type ComandosDePuertaArmados = ComandosDePuerta<
    EmpresasPorApi<ConsultasDeEmpresas>,
    MarcasVisiblesDeUsuarios<PersonasConMarcas>,
    RelojDelSistema,
    Ventas,
    Ventas,
    Escritura,
    Escritura,
>;
pub type ComandosDeEsperaArmados = ComandosDeEspera<
    EmpresasPorApi<ConsultasDeEmpresas>,
    MarcasVisiblesDeUsuarios<PersonasConMarcas>,
    RelojDelSistema,
    Ventas,
    LecturaEventosPg,
    Escritura,
>;
pub type ConsultasDeEventosArmadas = ConsultasDeEventos<
    EmpresasPorApi<ConsultasDeEmpresas>,
    MarcasVisiblesDeUsuarios<PersonasConMarcas>,
    RelojDelSistema,
    Ventas,
    LecturaEventosPg,
    LecturaEventosPg,
    LecturaEventosPg,
    ContactosPorApi<ContactosCompartidos>,
    Ventas,
    Ventas,
>;

/// Todos los servicios de eventos, listos para las rutas y para el trabajo que vence ofertas.
pub struct ServiciosDeEventos {
    pub eventos: Arc<ComandosDeEventosArmados>,
    pub inscripciones: Arc<ComandosDeInscripcionesArmados>,
    pub puerta: Arc<ComandosDePuertaArmados>,
    pub espera: Arc<ComandosDeEsperaArmados>,
    pub consultas: Arc<ConsultasDeEventosArmadas>,
}

/// Arma los servicios de eventos sobre el pool, la API de empresas, la de contactos y la de ventas (por su API pública), con
/// la escritura que crea en ventas dentro de su transacción.
pub fn servicios_de_eventos(
    pool: &PgPool,
    empresas: &Arc<ConsultasDeEmpresas>,
    contactos: &Arc<ConsultasDeContactos>,
) -> ServiciosDeEventos {
    let entorno = || EntornoDeEventos {
        empresas: EmpresasPorApi(Arc::clone(empresas)),
        marcas: MarcasVisiblesDeUsuarios(personas_con_marcas(pool, empresas)),
        reloj: RelojDelSistema,
    };
    let ventas = || {
        VentasPorApi(ServicioConsultasVentas::nuevo(LecturaVentasPg::nuevo(
            pool.clone(),
        )))
    };
    let escritura = || EscrituraEventosPg::nuevo(pool.clone(), VentasDeEventos);
    let lectura = || LecturaEventosPg::nuevo(pool.clone());
    ServiciosDeEventos {
        eventos: Arc::new(ComandosDeEventos {
            entorno: entorno(),
            productos: ventas(),
            plantillas: SinPlantillasAsignadas,
            eventos: lectura(),
            recordatorios: escritura(),
            guardar: escritura(),
        }),
        inscripciones: Arc::new(ComandosDeInscripciones {
            entorno: entorno(),
            productos: ventas(),
            eventos: lectura(),
            cobros: ventas(),
            cargar: escritura(),
            guardar: escritura(),
        }),
        puerta: Arc::new(ComandosDePuerta {
            entorno: entorno(),
            productos: ventas(),
            cobros: ventas(),
            cargar: escritura(),
            guardar: escritura(),
        }),
        espera: Arc::new(comandos_de_espera(pool, empresas)),
        consultas: Arc::new(ConsultasDeEventos {
            entorno: entorno(),
            productos: ventas(),
            eventos: lectura(),
            inscritos: lectura(),
            espera: lectura(),
            contactos: ContactosPorApi(ContactosCompartidos(Arc::clone(contactos))),
            cobros: ventas(),
            compras: ventas(),
        }),
    }
}

/// Los comandos de la lista de espera sobre el pool y la API de empresas. Los usan las rutas ([`servicios_de_eventos`]) y el
/// trabajo que vence ofertas ([`trabajo_de_ofertas`]).
fn comandos_de_espera(pool: &PgPool, empresas: &Arc<ConsultasDeEmpresas>) -> ComandosDeEsperaArmados {
    ComandosDeEspera {
        entorno: EntornoDeEventos {
            empresas: EmpresasPorApi(Arc::clone(empresas)),
            marcas: MarcasVisiblesDeUsuarios(personas_con_marcas(pool, empresas)),
            reloj: RelojDelSistema,
        },
        productos: VentasPorApi(ServicioConsultasVentas::nuevo(LecturaVentasPg::nuevo(
            pool.clone(),
        ))),
        eventos: LecturaEventosPg::nuevo(pool.clone()),
        guardar: EscrituraEventosPg::nuevo(pool.clone(), VentasDeEventos),
    }
}

/// El trabajo que vence ofertas armado: el buscador de todas las empresas ([`OfertasVencidasPg`]) y los comandos de espera.
pub type TrabajoDeOfertasArmado = TrabajoDeOfertas<
    OfertasVencidasPg,
    EmpresasPorApi<ConsultasDeEmpresas>,
    MarcasVisiblesDeUsuarios<PersonasConMarcas>,
    RelojDelSistema,
    Ventas,
    LecturaEventosPg,
    Escritura,
>;

/// Arma el trabajo que vence ofertas sobre el pool, con su propia consulta de empresas (por su API pública). Lo mueve
/// [`crate::trabajador_de_ofertas`].
pub fn trabajo_de_ofertas(pool: &PgPool) -> TrabajoDeOfertasArmado {
    let empresas = Arc::new(ServicioConsultasEmpresas::nuevo(LecturaEmpresasPg::nuevo(
        pool.clone(),
    )));
    TrabajoDeOfertas {
        buscar: OfertasVencidasPg::nuevo(pool.clone()),
        espera: Arc::new(comandos_de_espera(pool, &empresas)),
    }
}
