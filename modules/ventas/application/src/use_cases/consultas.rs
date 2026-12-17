//! Las consultas de ventas: solo leen y devuelven vistas. Hoy, las que otros módulos piden por [`ConsultaVentas`]: si un
//! producto existe y el cobro de varios ítems. Usan solo puertos de lectura (CQRS ligero, arquitectura §8).

use crate::ports::outbound::{LeerCobros, LeerProductos};
use kernel::EmpresaId;
use time::OffsetDateTime;
use ventas_api::{
    CobroLeido, ConsultaVentas, ErrorVentasApi, EstadoDeCobro, EtapaDeCobranza, ItemPedidoId,
    PreguntaDeCobro, ProductoId,
};
use ventas_domain::{Cobro, EstadoCobro, EtapaCobranza, Separacion};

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

impl<L: LeerCobros + LeerProductos> ConsultaVentas for ServicioConsultasVentas<L> {
    /// Pregunta al puerto de lectura si el producto existe en la empresa.
    async fn existe_producto(
        &self,
        empresa: EmpresaId,
        producto: ProductoId,
    ) -> Result<bool, ErrorVentasApi> {
        Ok(self.lectura.existe(empresa, producto).await?)
    }

    /// Trae las cifras de todos los ítems en UNA consulta y calcula con [`Cobro::de_cifras`] el estado y la etapa de cada uno,
    /// con la separación y el límite que trae cada pregunta.
    async fn cobros_de_items(
        &self,
        empresa: EmpresaId,
        preguntas: &[PreguntaDeCobro],
        ahora: OffsetDateTime,
    ) -> Result<Vec<CobroLeido>, ErrorVentasApi> {
        let items: Vec<ItemPedidoId> = preguntas.iter().map(|p| p.item).collect();
        let cifras = self.lectura.cifras_de_items(empresa, &items).await?;
        let mut cobros = Vec::with_capacity(cifras.len());
        for c in cifras {
            let Some(p) = preguntas.iter().find(|p| p.item == c.item) else {
                continue;
            };
            let separacion = Separacion::nueva(p.porcentaje_separacion).map_err(dato)?;
            let cobro = Cobro::de_cifras(c.total, c.pagado, separacion, p.limite_pago).map_err(dato)?;
            cobros.push(CobroLeido {
                item: c.item,
                pedido: c.pedido,
                total_centimos: cobro.total().centimos(),
                pagado_centimos: cobro.pagado().centimos(),
                saldo_centimos: cobro.saldo().centimos(),
                estado: estado_api(cobro.estado(ahora)),
                etapa: etapa_api(cobro.etapa(ahora, c.enlace_enviado)),
            });
        }
        Ok(cobros)
    }
}
