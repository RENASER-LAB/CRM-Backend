//! La composición de los documentos de la IA (spec 025): las rutas `/v1/empresas/{e}/documentos…`, el trabajador que calcula
//! los vectores y la búsqueda por similitud (`ia_api::RecuperacionIa`). Solo arma adaptadores y los conecta; las reglas viven
//! en `ia-application`. Los vectores salen del ejecutor de IA (rutas, turnos, ejecuciones) con el proveedor de embeddings de
//! Rig y la clave de API leída de `CRM_IA_CLAVES`; nunca de la base.

use crate::{ConsultasDeEmpresas, ConsultasDeMarcas, ConsultasDeUsuarios};
use axum::Router;
use ia_api::{ImagenGenerada, PedidoImagen, PedidoTexto, RespuestaTexto};
use ia_application::{
    ConfigEmbeddings, Destino, EjecutorIa, ErrorProveedor, ProveedorImagen, ProveedorTexto,
    ServicioComandosDocumentos, ServicioConsultasDocumentos, ServicioEmbeddings, ServicioRecuperacion,
    VectoresDelEjecutor,
};
use ia_outbound::{
    ClavesApi, DocumentosPg, EmpresasPorApi, ErrorArmado, EscrituraConexionesPg, EscrituraEjecucionesPg,
    LecturaIaPg, RelojDelSistema, RigEmbeddings, RolesPorApi, TurnosEnMemoria,
};
use plataforma::config::Embeddings;
use sqlx::PgPool;
use std::sync::Arc;
use tokio::sync::watch;
use tokio::task::JoinHandle;

/// Cuántos pedidos de embeddings van a la vez al proveedor (Q11: 2).
const EMBEDDINGS_A_LA_VEZ: usize = 2;

/// El ejecutor de IA que solo vuelve vectores: ni texto ni imagen (esas rutas las usa el agente de publicaciones con su
/// propio ejecutor).
pub type EjecutorDeVectores = EjecutorIa<
    LecturaIaPg,
    EscrituraConexionesPg,
    EscrituraEjecucionesPg,
    TurnosEnMemoria,
    SinTextoNiImagen,
    SinTextoNiImagen,
    RelojDelSistema,
>;
/// Quien vuelve vectores: el ejecutor con el proveedor de embeddings.
pub type Vectores = VectoresDelEjecutor<Arc<EjecutorDeVectores>, RigEmbeddings>;
/// La búsqueda por similitud tal como la arma el servicio.
pub type Recuperacion = ServicioRecuperacion<Vectores, RolesPorApi<ConsultasDeUsuarios>, DocumentosPg>;
type Comandos = ServicioComandosDocumentos<
    DocumentosPg,
    EmpresasPorApi<ConsultasDeEmpresas, ConsultasDeMarcas>,
    RolesPorApi<ConsultasDeUsuarios>,
>;
type Consultas =
    ServicioConsultasDocumentos<DocumentosPg, EmpresasPorApi<ConsultasDeEmpresas, ConsultasDeMarcas>>;

/// Para el ejecutor de vectores, que nunca pide texto ni imágenes: si alguien lo hiciera, falla sin llamar a nadie.
pub struct SinTextoNiImagen;

impl ProveedorTexto for SinTextoNiImagen {
    /// Nunca se usa: el ejecutor de vectores solo embebe.
    async fn texto(&self, _: &Destino, _: &PedidoTexto) -> Result<RespuestaTexto, ErrorProveedor> {
        Err(ErrorProveedor::Proveedor)
    }
}

impl ProveedorImagen for SinTextoNiImagen {
    /// Nunca se usa: el ejecutor de vectores solo embebe.
    async fn imagen(&self, _: &Destino, _: &PedidoImagen) -> Result<ImagenGenerada, ErrorProveedor> {
        Err(ErrorProveedor::Proveedor)
    }
}

/// El proveedor de embeddings con las claves de `config` y, en pruebas locales, la dirección del servidor falso.
fn proveedor(config: &Embeddings) -> Result<RigEmbeddings, ErrorArmado> {
    let p = RigEmbeddings::nuevo(
        ClavesApi::nuevo(config.dir_claves.clone()),
        config.tiempo,
        EMBEDDINGS_A_LA_VEZ,
    );
    match &config.url {
        Some(url) => p.con_direccion(url.clone()),
        None => Ok(p),
    }
}

/// El ejecutor de vectores con el proveedor de embeddings sobre `pool`. Lo usan el trabajador y la búsqueda.
pub fn vectores(pool: &PgPool, config: &Embeddings) -> Result<Vectores, ErrorArmado> {
    let ejecutor = EjecutorIa::nuevo(
        LecturaIaPg::nuevo(pool.clone()),
        EscrituraConexionesPg::nuevo(pool.clone()),
        EscrituraEjecucionesPg::nuevo(pool.clone()),
        TurnosEnMemoria::default(),
        SinTextoNiImagen,
        SinTextoNiImagen,
        RelojDelSistema,
    );
    Ok(VectoresDelEjecutor::nuevo(Arc::new(ejecutor), proveedor(config)?))
}

/// Los roles de `usuarios` por su API, con su propio servicio de consultas sobre `pool`.
fn roles(pool: &PgPool, empresas: &Arc<ConsultasDeEmpresas>) -> RolesPorApi<ConsultasDeUsuarios> {
    RolesPorApi(Arc::new(crate::consultas_de_usuarios(pool, empresas)))
}

/// Las rutas de documentos con sus comandos y consultas. Empresas y marcas entran por la API de `empresas`; los roles, por
/// la de `usuarios`.
pub fn rutas(pool: &PgPool, empresas: &Arc<ConsultasDeEmpresas>, marcas: &Arc<ConsultasDeMarcas>) -> Router {
    let de_empresas = || EmpresasPorApi::nuevo(Arc::clone(empresas), Arc::clone(marcas));
    let comandos: Arc<Comandos> = Arc::new(ServicioComandosDocumentos::nuevo(
        DocumentosPg::nuevo(pool.clone()),
        de_empresas(),
        roles(pool, empresas),
    ));
    let consultas: Arc<Consultas> = Arc::new(ServicioConsultasDocumentos::nuevo(
        DocumentosPg::nuevo(pool.clone()),
        de_empresas(),
    ));
    ia_inbound::rutas(comandos, consultas)
}

/// La búsqueda por similitud (`ia_api::RecuperacionIa`) armada sobre `pool`. Hoy no tiene ruta: la usará el agente en nombre
/// de una persona; las pruebas la usan para comprobar el filtro de punta a punta.
pub fn recuperacion(
    pool: &PgPool,
    empresas: &Arc<ConsultasDeEmpresas>,
    config: &Embeddings,
) -> Result<Recuperacion, ErrorArmado> {
    Ok(ServicioRecuperacion::nuevo(
        vectores(pool, config)?,
        roles(pool, empresas),
        DocumentosPg::nuevo(pool.clone()),
    ))
}

/// Lanza el trabajador de vectores si está encendido; si no, `None`. Se apaga con `apagado` y quien lo lanza espera su
/// `JoinHandle`.
pub fn trabajador_de_vectores(
    pool: &PgPool,
    config: &Embeddings,
    apagado: watch::Receiver<bool>,
) -> Result<Option<JoinHandle<()>>, ErrorArmado> {
    if !config.encendido {
        return Ok(None);
    }
    let servicio = ServicioEmbeddings::nuevo(
        DocumentosPg::nuevo(pool.clone()),
        vectores(pool, config)?,
        RelojDelSistema,
        ConfigEmbeddings::default(),
    );
    Ok(Some(ia_inbound::trabajador::lanzar(
        Arc::new(servicio),
        ia_inbound::trabajador::ConfigTrabajador::default(),
        apagado,
    )))
}
