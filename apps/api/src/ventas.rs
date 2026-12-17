//! Compone ventas: arma sus comandos y consultas sobre el pool, la API de empresas, la de usuarios (las marcas que se ven) y la de
//! archivos (las capturas de pago). Sin carpeta de archivos, las rutas de captura responden 503 con un mensaje claro: el resto de
//! ventas funciona igual.

use crate::{ConsultasDeEmpresas, PersonasConMarcas, personas_con_marcas};
use archivos_application::{ServicioComandosArchivos, ServicioConsultasArchivos};
use archivos_outbound::{AlmacenEnDisco, EscrituraArchivosPg, LecturaArchivosPg};
use kernel::{EmpresaId, ErrorAlmacen};
use sqlx::PgPool;
use std::num::NonZeroU64;
use std::path::PathBuf;
use std::sync::Arc;
use ventas_api::ItemPedidoId;
use ventas_application::ports::outbound::SeparacionDelPedido;
use ventas_application::{MAX_BYTES_CAPTURA, ServicioComandosVentas, ServicioListasVentas};
use ventas_outbound::{
    CapturasEnArchivos, EmpresasPorApi, EscrituraVentasPg, LecturaVentasPg, MarcasVisiblesDeUsuarios,
    RelojDelSistema,
};

/// Dónde se guardan las capturas: el servicio de archivos, o nada si falta la carpeta.
pub type CapturasDeVentas = Option<
    CapturasEnArchivos<
        ServicioComandosArchivos<EscrituraArchivosPg, EscrituraArchivosPg, AlmacenEnDisco>,
        ServicioConsultasArchivos<LecturaArchivosPg, AlmacenEnDisco>,
    >,
>;

/// La separación de un pedido mientras eventos no la dé: ninguna, así que el pedido se confirma al pagarse completo. T5 la
/// reemplaza con la de `eventos.porcentaje_separacion` por la API de eventos.
#[derive(Clone, Copy, Default)]
pub struct SeparacionSoloCompleto;

impl SeparacionDelPedido for SeparacionSoloCompleto {
    /// Sin evento detrás: `None`.
    async fn porcentaje(&self, _: EmpresaId, _: &[ItemPedidoId]) -> Result<Option<u8>, ErrorAlmacen> {
        Ok(None)
    }
}

/// Los comandos de ventas con sus adaptadores de PostgreSQL y de otros módulos.
pub type ComandosDeVentas = ServicioComandosVentas<
    EscrituraVentasPg,
    EmpresasPorApi<ConsultasDeEmpresas>,
    RelojDelSistema,
    SeparacionSoloCompleto,
    MarcasVisiblesDeUsuarios<PersonasConMarcas>,
    CapturasDeVentas,
>;

/// Las consultas de las pantallas de ventas, con las mismas piezas.
pub type ConsultasDeVentas = ServicioListasVentas<
    LecturaVentasPg,
    EmpresasPorApi<ConsultasDeEmpresas>,
    MarcasVisiblesDeUsuarios<PersonasConMarcas>,
    CapturasDeVentas,
>;

/// El tope de bytes de una captura para el servicio de archivos: el mismo del dominio, que nunca es 0.
fn tope_de_captura() -> NonZeroU64 {
    NonZeroU64::MIN.saturating_add((MAX_BYTES_CAPTURA as u64).saturating_sub(1))
}

/// El almacén de capturas: con carpeta, el servicio de archivos (guardar y leer, con el tope de una captura); sin ella, `None`.
fn capturas(pool: &PgPool, dir_archivos: Option<PathBuf>) -> CapturasDeVentas {
    let dir = dir_archivos?;
    Some(CapturasEnArchivos {
        guardar: ServicioComandosArchivos::nuevo(
            EscrituraArchivosPg::nuevo(pool.clone()),
            EscrituraArchivosPg::nuevo(pool.clone()),
            AlmacenEnDisco::nuevo(dir.clone()),
            tope_de_captura(),
        ),
        leer: ServicioConsultasArchivos::nuevo(
            LecturaArchivosPg::nuevo(pool.clone()),
            AlmacenEnDisco::nuevo(dir),
        ),
    })
}

/// Arma los dos lados de ventas sobre el pool y la API de empresas: lo que [`crate::aplicacion_con_archivos`] monta en sus rutas.
pub fn servicios_de_ventas(
    pool: &PgPool,
    empresas: &Arc<ConsultasDeEmpresas>,
    dir_archivos: Option<PathBuf>,
) -> (Arc<ComandosDeVentas>, Arc<ConsultasDeVentas>) {
    let marcas = || MarcasVisiblesDeUsuarios(personas_con_marcas(pool, empresas));
    (
        Arc::new(ServicioComandosVentas::nuevo(
            EscrituraVentasPg::nuevo(pool.clone()),
            EmpresasPorApi(Arc::clone(empresas)),
            RelojDelSistema,
            SeparacionSoloCompleto,
            marcas(),
            capturas(pool, dir_archivos.clone()),
        )),
        Arc::new(ServicioListasVentas::nuevo(
            LecturaVentasPg::nuevo(pool.clone()),
            EmpresasPorApi(Arc::clone(empresas)),
            marcas(),
            capturas(pool, dir_archivos),
        )),
    )
}
