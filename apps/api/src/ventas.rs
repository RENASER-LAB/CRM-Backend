//! Compone ventas: arma sus comandos y consultas sobre el pool, la API de empresas, la de usuarios (las marcas que se ven) y la
//! de archivos (las capturas de pago), con el enganche que confirma o cancela inscripciones en la misma transacción y la
//! separación que da el evento ([`crate::eventos`]). Sin carpeta de archivos, las rutas de captura responden 503 con un mensaje claro: el resto de
//! ventas funciona igual.

use crate::cobros::CobrosDeMarcas;
use crate::eventos::{EngancheDeEventos, SeparacionDeEventos};
use crate::{ConsultasDeEmpresas, ConsultasDeMarcas, PersonasConMarcas, personas_con_marcas};
use archivos_application::{ServicioComandosArchivos, ServicioConsultasArchivos};
use archivos_outbound::{AlmacenEnDisco, EscrituraArchivosPg, LecturaArchivosPg};
use integraciones_outbound::CobrosPg;
use sqlx::PgPool;
use std::num::NonZeroU64;
use std::path::PathBuf;
use std::sync::Arc;
use ventas_application::{
    MAX_BYTES_CAPTURA, ServicioAjustesDeCobro, ServicioCapturasDePagina, ServicioComandosVentas,
    ServicioEnlacesDePagina, ServicioListasVentas, ServicioPaginaDePago,
};
use ventas_outbound::{
    CapturasEnArchivos, CobrosDeIntegraciones, EmpresasPorApi, EscrituraVentasPg, LecturaVentasPg,
    MarcasVisiblesDeUsuarios, NombresDeMarcas, PaginasDelFrontend, RelojDelSistema,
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

/// Crear enlaces a la página de pago.
pub type EnlacesDePago = ServicioEnlacesDePagina<
    EscrituraVentasPg<EngancheDeEventos>,
    EmpresasPorApi<ConsultasDeEmpresas>,
    MarcasVisiblesDeUsuarios<PersonasConMarcas>,
    SeparacionDeEventos,
    PaginasDelFrontend,
    RelojDelSistema,
>;

/// Ver la página de pago.
pub type PaginaDePago = ServicioPaginaDePago<
    LecturaVentasPg,
    EmpresasPorApi<ConsultasDeEmpresas>,
    CobrosDeIntegraciones<CobrosPg>,
    NombresDeMarcas<ConsultasDeMarcas>,
    RelojDelSistema,
    CapturasDeVentas,
>;

/// Recibir la captura desde la página de pago.
pub type CapturasDePago = ServicioCapturasDePagina<
    EscrituraVentasPg<EngancheDeEventos>,
    EmpresasPorApi<ConsultasDeEmpresas>,
    CobrosDeIntegraciones<CobrosPg>,
    CapturasDeVentas,
    RelojDelSistema,
>;

/// Los ajustes de cobro de una marca o de toda la empresa.
pub type AjustesDeVentas = ServicioAjustesDeCobro<
    CobrosDeMarcas,
    EmpresasPorApi<ConsultasDeEmpresas>,
    MarcasVisiblesDeUsuarios<PersonasConMarcas>,
    CapturasDeVentas,
>;

/// Las piezas de la página de pago (spec 029), con los ajustes de cobro: crear el enlace (con sesión), verla y subir la captura (públicas).
pub struct PaginaDeVentas {
    pub ajustes: Arc<AjustesDeVentas>,
    pub enlaces: Arc<EnlacesDePago>,
    pub pagina: Arc<PaginaDePago>,
    pub capturas: Arc<CapturasDePago>,
}

/// Arma la página de pago sobre el pool. `url_app` es la dirección del frontend, que la dibuja en `/pagar/<código>`.
pub fn pagina_de_ventas(
    pool: &PgPool,
    empresas: &Arc<ConsultasDeEmpresas>,
    marcas: &Arc<ConsultasDeMarcas>,
    dir_archivos: Option<PathBuf>,
    url_app: &str,
) -> PaginaDeVentas {
    let almacen = || EscrituraVentasPg::con_enganche(pool.clone(), EngancheDeEventos);
    let empresas_por_api = || EmpresasPorApi(Arc::clone(empresas));
    let cobros = || CobrosDeIntegraciones(CobrosPg::nuevo(pool.clone()));
    PaginaDeVentas {
        ajustes: Arc::new(ServicioAjustesDeCobro::nuevo(
            CobrosDeMarcas(pool.clone()),
            empresas_por_api(),
            MarcasVisiblesDeUsuarios(personas_con_marcas(pool, empresas)),
            capturas(pool, dir_archivos.clone()),
        )),
        enlaces: Arc::new(ServicioEnlacesDePagina::nuevo(
            almacen(),
            empresas_por_api(),
            MarcasVisiblesDeUsuarios(personas_con_marcas(pool, empresas)),
            SeparacionDeEventos(pool.clone()),
            PaginasDelFrontend::nuevas(url_app),
            RelojDelSistema,
        )),
        pagina: Arc::new(ServicioPaginaDePago::nuevo(
            LecturaVentasPg::nuevo(pool.clone()),
            empresas_por_api(),
            cobros(),
            NombresDeMarcas(Arc::clone(marcas)),
            RelojDelSistema,
            capturas(pool, dir_archivos.clone()),
        )),
        capturas: Arc::new(ServicioCapturasDePagina::nuevo(
            almacen(),
            empresas_por_api(),
            cobros(),
            capturas(pool, dir_archivos),
            RelojDelSistema,
        )),
    }
}
