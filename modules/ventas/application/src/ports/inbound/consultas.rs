//! Puerto de entrada de las consultas de ventas: lo que los `GET` piden a los casos de uso. Solo leen.

use crate::use_cases::ErrorServicioVentas;
use crate::vista::{CapturaVista, ProductoVista};
use kernel::{Actor, EmpresaId};
use std::future::Future;
use ventas_api::PagoId;

/// Todo lo que lee ventas en nombre de una persona del equipo, con su permiso y las marcas que ve. Lo implementa
/// [`crate::ServicioListasVentas`] y lo llaman los `GET` del adaptador HTTP.
pub trait ConsultasVentas: Send + Sync {
    /// Los productos de las marcas que ve quien pregunta, del más nuevo al más viejo (`productos:manejar`).
    fn listar_productos(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
    ) -> impl Future<Output = Result<Vec<ProductoVista>, ErrorServicioVentas>> + Send;
    /// La imagen de la captura de un pago (`pagos:validar`): lo de otra empresa, de una marca que no se ve o sin captura es 404.
    fn ver_captura(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        pago: PagoId,
    ) -> impl Future<Output = Result<CapturaVista, ErrorServicioVentas>> + Send;
}
