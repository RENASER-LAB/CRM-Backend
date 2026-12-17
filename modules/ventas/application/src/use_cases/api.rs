//! Lo que ventas ofrece a otros módulos por [`VentasParaEventos`]: crear el producto de un evento y el pedido de una
//! inscripción. Sin actor: quien llama ya decidió el permiso. Cada operación anota su auditoría con el sistema como autor.

use super::acceso::estado_empresa;
use super::error::ErrorServicioVentas;
use super::pedidos::{PedidoPorCrear, crear_pedido_validado};
use crate::ports::outbound::{CargarProductos, ConsultaEmpresa, CrearPedido, EstadoEmpresa, GuardarProducto};
use kernel::{Autor, EmpresaId};
use ventas_api::{
    ErrorVentasApi, NuevoProductoDeEvento, PedidoCreado, PedidoNuevo, ProductoId, VentasParaEventos,
};
use ventas_domain::{ErrorVentas, EstadoProducto, Moneda, Monto, Producto, TipoProducto};

/// Las operaciones para eventos, genéricas sobre el almacén y la consulta a empresas (DIP).
pub struct ServicioApiVentas<A, E> {
    almacen: A,
    empresas: E,
}

impl<A, E> ServicioApiVentas<A, E> {
    /// Arma el servicio; lo compone `apps/api` y se lo pasa a eventos como `VentasParaEventos`.
    pub fn nuevo(almacen: A, empresas: E) -> Self {
        Self { almacen, empresas }
    }
}

impl From<ErrorServicioVentas> for ErrorVentasApi {
    /// Pasa el error del caso de uso al de la API pública: las reglas del dominio son datos inválidos.
    fn from(e: ErrorServicioVentas) -> Self {
        match e {
            ErrorServicioVentas::Dominio(ErrorVentas::Dato { campo, motivo }) => Self::DatoInvalido {
                campo: campo.into(),
                motivo: motivo.into(),
            },
            ErrorServicioVentas::Dominio(d) => Self::DatoInvalido {
                campo: "ventas".into(),
                motivo: d.to_string(),
            },
            ErrorServicioVentas::EmpresaNoExiste => Self::EmpresaNoExiste,
            ErrorServicioVentas::EmpresaSuspendida => Self::EmpresaSuspendida,
            ErrorServicioVentas::NoExiste(que) | ErrorServicioVentas::ReferenciaInvalida(que) => {
                Self::NoExiste(que)
            }
            ErrorServicioVentas::Almacen(a) => Self::Almacen(a),
            otro => Self::DatoInvalido {
                campo: "ventas".into(),
                motivo: otro.to_string(),
            },
        }
    }
}

impl<A, E> ServicioApiVentas<A, E>
where
    E: ConsultaEmpresa,
{
    /// La empresa debe existir y estar activa para escribir.
    async fn exigir_activa(&self, empresa: EmpresaId) -> Result<(), ErrorServicioVentas> {
        match estado_empresa(&self.empresas, empresa).await? {
            EstadoEmpresa::Activa => Ok(()),
            EstadoEmpresa::Suspendida => Err(ErrorServicioVentas::EmpresaSuspendida),
        }
    }
}

impl<A, E> VentasParaEventos for ServicioApiVentas<A, E>
where
    A: GuardarProducto + CargarProductos + CrearPedido,
    E: ConsultaEmpresa,
{
    /// Crea el producto del evento ya a la venta (borrador → a la venta con el dominio) y lo guarda.
    async fn crear_producto_de_evento(
        &self,
        empresa: EmpresaId,
        n: NuevoProductoDeEvento,
    ) -> Result<ProductoId, ErrorVentasApi> {
        self.exigir_activa(empresa).await?;
        let precio = Monto::nuevo(
            n.precio_centimos,
            Moneda::desde_texto(&n.moneda).map_err(ErrorServicioVentas::from)?,
        )
        .map_err(ErrorServicioVentas::from)?;
        let mut producto = Producto::nuevo(&n.nombre, TipoProducto::Evento, precio, n.marca, n.responsable)
            .map_err(ErrorServicioVentas::from)?;
        producto
            .pasar_a(EstadoProducto::ALaVenta)
            .map_err(ErrorServicioVentas::from)?;
        let id = self
            .almacen
            .crear(&Autor::sistema(), empresa, &producto)
            .await
            .map_err(ErrorServicioVentas::from)?;
        Ok(id)
    }

    /// Crea el pedido de la inscripción con las mismas reglas que un pedido hecho por una persona.
    async fn crear_pedido(&self, empresa: EmpresaId, p: PedidoNuevo) -> Result<PedidoCreado, ErrorVentasApi> {
        self.exigir_activa(empresa).await?;
        let datos = PedidoPorCrear {
            contacto: p.contacto,
            oportunidad: p.oportunidad,
            creado_por: p.creado_por,
            moneda: p.moneda,
            items: p.items,
        };
        let vista = crear_pedido_validado(&self.almacen, &Autor::sistema(), empresa, datos).await?;
        Ok(PedidoCreado {
            pedido: vista.id,
            items: vista.items,
            total_centimos: vista.total_centimos,
        })
    }
}
