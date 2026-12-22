//! Las consultas de ventas: solo leen y devuelven vistas. Hoy, las que otros módulos piden por [`ConsultaVentas`]: si un
//! producto existe y el cobro de varios ítems. Usan solo puertos de lectura (CQRS ligero, arquitectura §8).

use crate::ports::outbound::{
    CifrasDeCobro, LeerCobros, LeerCompras, LeerProductos, LeerReembolsos, PagoDeCifras, ProductoDeLista,
};
use kernel::{EmpresaId, Limite, MarcaId};
use time::OffsetDateTime;
use ventas_api::{
    CobroLeido, CompraPosterior, ConsultaVentas, ErrorVentasApi, EstadoDeCobro, EtapaDeCobranza,
    ExcepcionLeida, ItemPedidoId, PagoId, PagoLeido, PreguntaDeCobro, ProductoId, ProductoLeido,
    ReembolsoPorAprobar,
};
use ventas_domain::{
    Cobro, EstadoCobro, EstadoPago, EtapaCobranza, Excepcion, PagoNeto, Separacion, TipoProducto,
    excepcion_de, excepcion_de_anulado,
};

/// Las consultas, genéricas sobre los puertos de lectura (DIP).
pub struct ServicioConsultasVentas<L> {
    lectura: L,
}

impl<L> ServicioConsultasVentas<L> {
    /// Arma el servicio con su puerto de lectura; lo compone `apps/api`.
    pub fn nuevo(lectura: L) -> Self {
        Self { lectura }
    }
}

/// Traduce el dato inválido de una regla de cobro al error de la API pública.
fn dato(e: ventas_domain::ErrorVentas) -> ErrorVentasApi {
    ErrorVentasApi::DatoInvalido {
        campo: "cobro".into(),
        motivo: e.to_string(),
    }
}

/// El estado del cobro del dominio en el vocabulario de la API.
const fn estado_api(e: EstadoCobro) -> EstadoDeCobro {
    match e {
        EstadoCobro::Pendiente => EstadoDeCobro::Pendiente,
        EstadoCobro::Parcial => EstadoDeCobro::Parcial,
        EstadoCobro::Vencido => EstadoDeCobro::Vencido,
        EstadoCobro::Pagado => EstadoDeCobro::Pagado,
    }
}

/// La etapa de cobranza del dominio en el vocabulario de la API.
const fn etapa_api(e: EtapaCobranza) -> EtapaDeCobranza {
    match e {
        EtapaCobranza::PorEnviar => EtapaDeCobranza::PorEnviar,
        EtapaCobranza::EnlaceEnviado => EtapaDeCobranza::EnlaceEnviado,
        EtapaCobranza::Parcial => EtapaDeCobranza::Parcial,
        EtapaCobranza::Vencido => EtapaDeCobranza::Vencido,
        EtapaCobranza::Cobrado => EtapaDeCobranza::Cobrado,
    }
}

/// El pago de una fila de lectura en el vocabulario de la API.
fn pago_api(p: &PagoDeCifras) -> PagoLeido {
    PagoLeido {
        id: PagoId::desde(p.id),
        via: p.via.como_texto().to_owned(),
        monto_centimos: p.monto.centimos(),
        estado: p.estado.como_texto().to_owned(),
        recibido_en: p.recibido_en,
        comprobante: p.comprobante,
        reembolsado_centimos: p.reembolsado.centimos(),
    }
}

/// La excepción del dominio en el vocabulario de la API.
fn excepcion_api(e: Excepcion) -> ExcepcionLeida {
    match e {
        Excepcion::Duplicado { pago, monto } => ExcepcionLeida::Duplicado {
            pago: PagoId::desde(pago),
            monto_centimos: monto.centimos(),
        },
        Excepcion::MontoDistinto { pagado, total } => ExcepcionLeida::MontoDistinto {
            pagado_centimos: pagado.centimos(),
            total_centimos: total.centimos(),
        },
        Excepcion::PedidoAnulado { pagado } => ExcepcionLeida::PedidoAnulado {
            pagado_centimos: pagado.centimos(),
        },
    }
}

/// El producto de una fila de lectura en el vocabulario de la API.
fn producto_api(p: ProductoDeLista) -> ProductoLeido {
    ProductoLeido {
        id: p.id,
        marca: p.marca,
        responsable: p.responsable,
        nombre: p.nombre,
        tipo: p.tipo.como_texto().to_owned(),
        precio_centimos: p.precio.centimos(),
        moneda: p.precio.moneda().como_texto().to_owned(),
        estado: p.estado.como_texto().to_owned(),
    }
}

/// Arma el cobro de un ítem con la regla del dominio: [`Cobro::de_cifras`] para el estado y la etapa, y [`excepcion_de`] con sus
/// pagos aprobados para la excepción ([`excepcion_de_anulado`] si el pedido está anulado: lo cobrado se devuelve).
fn cobro_de_cifras(
    c: &CifrasDeCobro,
    p: &PreguntaDeCobro,
    ahora: OffsetDateTime,
) -> Result<CobroLeido, ErrorVentasApi> {
    let separacion = Separacion::nueva(p.porcentaje_separacion).map_err(dato)?;
    let cobro = Cobro::de_cifras(c.total, c.pagado, separacion, p.limite_pago).map_err(dato)?;
    let netos: Vec<PagoNeto> = c
        .pagos
        .iter()
        .filter(|g| g.estado == EstadoPago::Aprobado)
        .map(|g| PagoNeto {
            id: g.id,
            monto: g.monto,
            registrado: g.reembolsado,
        })
        .collect();
    let excepcion = if c.anulado {
        excepcion_de_anulado(c.total.moneda(), &netos)
    } else {
        excepcion_de(c.total, separacion, &netos)
    }
    .map_err(dato)?;
    Ok(CobroLeido {
        item: c.item,
        pedido: c.pedido,
        moneda: c.total.moneda().como_texto().to_owned(),
        total_centimos: cobro.total().centimos(),
        pagado_centimos: cobro.pagado().centimos(),
        saldo_centimos: cobro.saldo().centimos(),
        estado: estado_api(cobro.estado(ahora)),
        etapa: etapa_api(cobro.etapa(ahora, c.enlace_enviado)),
        enlace_enviado: c.enlace_enviado,
        enlaces: c.enlaces,
        excepcion: excepcion.map(excepcion_api),
        pagos: c.pagos.iter().map(pago_api).collect(),
    })
}

impl<L: LeerCobros + LeerProductos + LeerCompras + LeerReembolsos> ConsultaVentas
    for ServicioConsultasVentas<L>
{
    /// Pregunta al puerto de lectura si el producto existe en la empresa.
    async fn existe_producto(
        &self,
        empresa: EmpresaId,
        producto: ProductoId,
    ) -> Result<bool, ErrorVentasApi> {
        Ok(self.lectura.existe(empresa, producto).await?)
    }

    /// Trae las cifras de todos los ítems en UNA consulta y arma cada cobro con [`cobro_de_cifras`], con la separación y el
    /// límite que trae cada pregunta.
    async fn cobros_de_items(
        &self,
        empresa: EmpresaId,
        preguntas: &[PreguntaDeCobro],
        ahora: OffsetDateTime,
    ) -> Result<Vec<CobroLeido>, ErrorVentasApi> {
        let items: Vec<ItemPedidoId> = preguntas.iter().map(|p| p.item).collect();
        let cifras = self.lectura.cifras_de_items(empresa, &items).await?;
        let mut cobros = Vec::with_capacity(cifras.len());
        for c in &cifras {
            if let Some(p) = preguntas.iter().find(|p| p.item == c.item) {
                cobros.push(cobro_de_cifras(c, p, ahora)?);
            }
        }
        Ok(cobros)
    }

    /// Los productos pedidos que existen, en un solo viaje.
    async fn productos_de_ids(
        &self,
        empresa: EmpresaId,
        ids: &[ProductoId],
    ) -> Result<Vec<ProductoLeido>, ErrorVentasApi> {
        Ok(self
            .lectura
            .de_ids(empresa, ids)
            .await?
            .into_iter()
            .map(producto_api)
            .collect())
    }

    /// Los productos de una clase de las marcas dadas; una clase que no existe es un dato inválido.
    async fn productos_por_marcas(
        &self,
        empresa: EmpresaId,
        tipo: &str,
        marcas: Option<&[MarcaId]>,
    ) -> Result<Vec<ProductoLeido>, ErrorVentasApi> {
        let tipo = TipoProducto::desde_texto(tipo).map_err(dato)?;
        Ok(self
            .lectura
            .por_marcas(empresa, tipo, marcas)
            .await?
            .into_iter()
            .map(producto_api)
            .collect())
    }

    /// Pasa las preguntas de compra al puerto de lectura, que las responde en un solo viaje.
    async fn compraron_despues(
        &self,
        empresa: EmpresaId,
        preguntas: &[CompraPosterior],
    ) -> Result<Vec<CompraPosterior>, ErrorVentasApi> {
        Ok(self.lectura.compraron_despues(empresa, preguntas).await?)
    }

    /// Pide al puerto de lectura las devoluciones que nadie decidió, de las marcas dadas.
    async fn reembolsos_por_aprobar(
        &self,
        empresa: EmpresaId,
        marcas: Option<&[MarcaId]>,
        limite: Limite,
    ) -> Result<Vec<ReembolsoPorAprobar>, ErrorVentasApi> {
        Ok(self.lectura.por_aprobar(empresa, marcas, limite).await?)
    }
}
