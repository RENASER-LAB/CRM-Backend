//! La página de pago de un enlace (spec 029), que el equipo crea (`enlaces`) y la persona abre sin sesión para verla
//! (`consultas`) y subir su captura (`comandos`). Al abrirla, la empresa sale del
//! código, nunca de quien pide. Aquí está lo que comparten: abrir el enlace y decidir cómo está su página.

mod comandos;
mod consultas;
mod enlaces;

pub use comandos::ServicioCapturasDePagina;
pub use consultas::ServicioPaginaDePago;
pub use enlaces::ServicioEnlacesDePagina;

use super::acceso::estado_empresa;
use super::error::ErrorServicioVentas;
use crate::ports::outbound::{ConsultaEmpresa, EnlaceAbierto, EstadoEmpresa, LeerEnlacePorCodigo};
use time::OffsetDateTime;
use ventas_domain::{Cobro, CodigoDePago, ErrorVentas, PaginaDePago, Separacion, SituacionDelEnlace};

/// El enlace del código en una empresa activa. Mal escrito, inexistente o de una empresa suspendida es el mismo «no existe», para
/// no confirmar nada a quien prueba códigos.
async fn abrir(
    enlaces: &impl LeerEnlacePorCodigo,
    empresas: &impl ConsultaEmpresa,
    codigo: &str,
) -> Result<EnlaceAbierto, ErrorServicioVentas> {
    const NO_EXISTE: ErrorServicioVentas = ErrorServicioVentas::NoExiste("el enlace");
    let codigo = CodigoDePago::desde_texto(codigo).ok_or(NO_EXISTE)?;
    let enlace = enlaces.por_codigo(&codigo).await?.ok_or(NO_EXISTE)?;
    match estado_empresa(empresas, enlace.empresa).await {
        Ok(EstadoEmpresa::Activa) => Ok(enlace),
        Ok(EstadoEmpresa::Suspendida) | Err(ErrorServicioVentas::EmpresaNoExiste) => Err(NO_EXISTE),
        Err(otro) => Err(otro),
    }
}

/// Cómo está la página con las cifras leídas. La separación no cambia el saldo, así que aquí no hace falta preguntarla.
fn pagina_de(e: &EnlaceAbierto, ahora: OffsetDateTime) -> Result<PaginaDePago, ErrorVentas> {
    let cobro = Cobro::de_cifras(e.total, e.pagado, Separacion::nueva(100)?, e.vence_en)?;
    let situacion = SituacionDelEnlace {
        monto: e.monto,
        pagado_por_enlace: e.pagado_por_enlace,
        vence_en: e.vence_en,
        pedido: e.estado_pedido,
        por_revisar: e.por_revisar,
    };
    PaginaDePago::calcular(situacion, &cobro, ahora)
}
