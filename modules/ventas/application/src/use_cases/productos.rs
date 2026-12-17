//! Los comandos de productos: crear, editar y avanzar su estado. Cada uno exige `productos:manejar`.

use super::acceso::decidir;
use super::comandos::ServicioComandosVentas;
use super::error::ErrorServicioVentas;
use crate::ports::inbound::{CambiosProducto, DatosProducto};
use crate::ports::outbound::{
    AlmacenDeCapturas, AlmacenVentas, ConsultaEmpresa, LeerMarcasVisibles, Reloj, SeparacionDelPedido,
};
use crate::vista::ProductoVista;
use kernel::{Actor, Autor, EmpresaId, Permiso};
use ventas_api::ProductoId;
use ventas_domain::{EstadoProducto, Moneda, Monto, Producto, TipoProducto};

impl From<(ProductoId, &Producto)> for ProductoVista {
    /// Copia el producto guardado a texto plano: la respuesta de todo comando de productos.
    fn from((id, p): (ProductoId, &Producto)) -> Self {
        Self {
            id,
            marca_id: p.marca(),
            responsable_id: p.responsable(),
            nombre: p.nombre().to_owned(),
            tipo: p.tipo().como_texto(),
            precio_centimos: p.precio().centimos(),
            moneda: p.precio().moneda().como_texto(),
            estado: p.estado().como_texto(),
        }
    }
}

impl<A, E, R, S, V, K> ServicioComandosVentas<A, E, R, S, V, K>
where
    A: AlmacenVentas,
    E: ConsultaEmpresa,
    R: Reloj,
    S: SeparacionDelPedido,
    V: LeerMarcasVisibles,
    K: AlmacenDeCapturas,
{
    /// Arma un producto en borrador con el dominio y lo guarda con [`crate::ports::outbound::GuardarProducto::crear`].
    pub(super) async fn hacer_crear_producto(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        d: DatosProducto,
    ) -> Result<ProductoVista, ErrorServicioVentas> {
        decidir(&self.empresas, actor, empresa, Permiso::ProductosManejar, true).await?;
        self.exigir_marca(actor, empresa, d.marca_id).await?;
        let precio = Monto::nuevo(d.precio_centimos, Moneda::desde_texto(&d.moneda)?)?;
        let tipo = TipoProducto::desde_texto(&d.tipo)?;
        let producto = Producto::nuevo(&d.nombre, tipo, precio, d.marca_id, d.responsable_id)?;
        let id = self
            .almacen
            .crear(&Autor::equipo(actor), empresa, &producto)
            .await?;
        Ok((id, &producto).into())
    }

    /// Aplica los cambios con el dominio dentro de [`crate::ports::outbound::GuardarProducto::actualizar`], que bloquea la fila.
    pub(super) async fn hacer_editar_producto(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        id: ProductoId,
        c: CambiosProducto,
    ) -> Result<ProductoVista, ErrorServicioVentas> {
        decidir(&self.empresas, actor, empresa, Permiso::ProductosManejar, true).await?;
        self.exigir_producto(actor, empresa, id).await?;
        let producto = self
            .almacen
            .actualizar(&Autor::equipo(actor), empresa, id, move |p| {
                if let Some(nombre) = &c.nombre {
                    p.renombrar(nombre)?;
                }
                if let Some(centimos) = c.precio_centimos {
                    p.cambiar_precio(Monto::nuevo(centimos, p.precio().moneda())?)?;
                }
                if let Some(responsable) = c.responsable_id {
                    p.asignar_responsable(responsable);
                }
                Ok(())
            })
            .await?;
        Ok((id, &producto).into())
    }

    /// Avanza el estado del producto (borrador → a la venta → cerrado) bajo bloqueo.
    pub(super) async fn hacer_cambiar_estado(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        id: ProductoId,
        estado: &str,
    ) -> Result<ProductoVista, ErrorServicioVentas> {
        decidir(&self.empresas, actor, empresa, Permiso::ProductosManejar, true).await?;
        self.exigir_producto(actor, empresa, id).await?;
        let nuevo = EstadoProducto::desde_texto(estado)?;
        let producto = self
            .almacen
            .actualizar(&Autor::equipo(actor), empresa, id, move |p| p.pasar_a(nuevo))
            .await?;
        Ok((id, &producto).into())
    }
}
