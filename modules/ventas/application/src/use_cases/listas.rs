//! Las consultas de ventas que piden las pantallas: la lista de productos (de las marcas que se ven) y la captura de un pago. Solo
//! leen: usan puertos de lectura y el almacén de capturas, nunca uno de escritura (CQRS ligero, arquitectura §8).

use super::acceso::{decidir, marcas_del_actor, se_ven};
use super::error::ErrorServicioVentas;
use crate::ports::inbound::ConsultasVentas;
use crate::ports::outbound::{
    AlmacenDeCapturas, ConsultaEmpresa, LeerComprobantes, LeerMarcasVisibles, LeerProductos, ProductoDeLista,
};
use crate::vista::{CapturaVista, ProductoVista};
use kernel::{Actor, EmpresaId, Permiso};
use ventas_api::PagoId;
use ventas_domain::TipoProducto;

/// Las consultas de las pantallas, genéricas sobre la lectura, la consulta a empresas, las marcas que se ven y el almacén de
/// capturas (DIP).
pub struct ServicioListasVentas<L, E, V, K> {
    lectura: L,
    empresas: E,
    marcas: V,
    capturas: K,
}

impl<L, E, V, K> ServicioListasVentas<L, E, V, K> {
    /// Arma el servicio con sus puertos de salida; lo compone `apps/api` y lo llaman los `GET` por [`ConsultasVentas`].
    pub fn nuevo(lectura: L, empresas: E, marcas: V, capturas: K) -> Self {
        Self {
            lectura,
            empresas,
            marcas,
            capturas,
        }
    }
}

/// Copia la fila de lectura de un producto a su vista.
fn vista_de(p: ProductoDeLista) -> ProductoVista {
    ProductoVista {
        id: p.id,
        marca_id: p.marca,
        responsable_id: p.responsable,
        nombre: p.nombre,
        tipo: p.tipo.como_texto(),
        precio_centimos: p.precio.centimos(),
        moneda: p.precio.moneda().como_texto(),
        estado: p.estado.como_texto(),
    }
}

impl<L, E, V, K> ConsultasVentas for ServicioListasVentas<L, E, V, K>
where
    L: LeerProductos + LeerComprobantes,
    E: ConsultaEmpresa,
    V: LeerMarcasVisibles,
    K: AlmacenDeCapturas,
{
    /// Con `productos:manejar`, lee los productos de las marcas que ve la persona (todas, o solo las suyas).
    async fn listar_productos(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
    ) -> Result<Vec<ProductoVista>, ErrorServicioVentas> {
        decidir(&self.empresas, actor, empresa, Permiso::ProductosManejar, false).await?;
        let visibles = marcas_del_actor(&self.marcas, actor, empresa).await?;
        let filtro = match visibles.como_filtro() {
            None => None,
            Some(ids) => Some(ids.into_iter().map(kernel::MarcaId::desde).collect::<Vec<_>>()),
        };
        let mut lista = vec![];
        for tipo in [
            TipoProducto::Evento,
            TipoProducto::Curso,
            TipoProducto::Servicio,
            TipoProducto::ContenidoDigital,
        ] {
            lista.extend(self.lectura.por_marcas(empresa, tipo, filtro.as_deref()).await?);
        }
        Ok(lista.into_iter().map(vista_de).collect())
    }

    /// Con `pagos:validar`, devuelve la imagen de la captura del pago si su pedido es de marcas que se ven; todo lo demás (pago
    /// ajeno, sin captura, marca oculta) es «no existe».
    async fn ver_captura(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        pago: PagoId,
    ) -> Result<CapturaVista, ErrorServicioVentas> {
        decidir(&self.empresas, actor, empresa, Permiso::PagosValidar, false).await?;
        let no_existe = ErrorServicioVentas::NoExiste("la captura");
        let dato = self
            .lectura
            .del_pago(empresa, pago)
            .await?
            .ok_or(no_existe.clone())?;
        let visibles = marcas_del_actor(&self.marcas, actor, empresa).await?;
        if !se_ven(&visibles, &dato.marcas) {
            return Err(no_existe);
        }
        let archivo = dato.comprobante.ok_or(no_existe.clone())?;
        let c = self.capturas.leer(empresa, archivo).await?.ok_or(no_existe)?;
        Ok(CapturaVista {
            bytes: c.bytes,
            mime: c.tipo.como_mime(),
        })
    }
}
