//! Conexiones de IA de cada empresa, rutas por tarea, la cola de trabajos y los adaptadores de modelos (Rig y el puente chatgpt).
//! Casos de uso y puertos de entrada y salida.

pub mod ports;

pub use ia_domain::{DocumentoId, EstadoDocumento, K_POR_DEFECTO, MAX_BYTES_DOCUMENTO, MotivoFalloDocumento};
pub use ports::inbound::{CalcularVectores, ComandosDocumentos, ConsultasDocumentos, SubirDocumento};
pub use ports::proveedores::{
    Destino, ErrorProveedor, ProveedorEmbeddings, ProveedorImagen, ProveedorTexto, VectoresCalculados,
};

pub mod use_cases;

pub use ports::outbound::{
    ArriendoVectores, BuscarSimilares, ColaDeEmbeddings, DocumentoVista, EmpresasDeDocumentos, EstadoActual,
    FiltroSimilitud, GuardarDocumento, GuardarRolesDocumento, LeerDocumentos, LotePendiente, ResultadoSubida,
    RolesDeDocumentos,
};
pub use ports::outbound::{
    CambioConexion, CierreEjecucion, ColaDeTrabajos, ConexionVista, EjecucionId, GuardarConexion,
    GuardarEjecucion, GuardarTrabajo, GuardarUsoFuente, LeerBiblioteca, LeerRutas, LeerTrabajos,
    NuevaEjecucion, Reloj, ResultadoCola, ResultadoEjecucion, RutaVista, TurnosDeConexion,
};
pub use use_cases::{
    ConfigCola, EjecutorIa, ErrorConfigCola, MARGEN_DEL_ARRIENDO, ServicioBiblioteca, ServicioColaIa,
    ServicioConsultasTrabajos,
};
pub use use_cases::{
    ConfigEmbeddings, DatoInvalido, ErrorDocumentos, PasoEmbeddings, ServicioComandosDocumentos,
    ServicioConsultasDocumentos, ServicioEmbeddings, ServicioRecuperacion, VectoresDelEjecutor,
    VolverVectores,
};
