//! Compone ventas: arma sus comandos y consultas sobre el pool, la API de empresas, la de usuarios (las marcas que se ven) y la
//! de archivos (las capturas de pago), con el enganche que confirma o cancela inscripciones en la misma transacción y la
//! separación que da el evento ([`crate::eventos`]). Sin carpeta de archivos, las rutas de captura responden 503 con un mensaje claro: el resto de
//! ventas funciona igual.

use crate::eventos::{EngancheDeEventos, SeparacionDeEventos};
use crate::{ConsultasDeEmpresas, PersonasConMarcas, personas_con_marcas};
use archivos_application::{ServicioComandosArchivos, ServicioConsultasArchivos};
use archivos_outbound::{AlmacenEnDisco, EscrituraArchivosPg, LecturaArchivosPg};
use sqlx::PgPool;
use std::num::NonZeroU64;
use std::path::PathBuf;
use std::sync::Arc;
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

/// Los comandos de ventas con sus adaptadores de PostgreSQL y de otros módulos.
pub type ComandosDeVentas = ServicioComandosVentas<
    EscrituraVentasPg<EngancheDeEventos>,
    EmpresasPorApi<ConsultasDeEmpresas>,
    RelojDelSistema,
    SeparacionDeEventos,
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
            EscrituraVentasPg::con_enganche(pool.clone(), EngancheDeEventos),
            EmpresasPorApi(Arc::clone(empresas)),
            RelojDelSistema,
            SeparacionDeEventos(pool.clone()),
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
