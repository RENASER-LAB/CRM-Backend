//! Conexiones de IA de cada empresa, rutas por tarea, la cola de trabajos y los adaptadores de modelos (Rig y el puente chatgpt).
//! Casos de uso y puertos de entrada y salida.

pub mod ports;

pub use ports::proveedores::{Destino, ErrorProveedor, ProveedorImagen, ProveedorTexto};

pub mod use_cases;

pub use ports::outbound::{
    CambioConexion, CierreEjecucion, ColaDeTrabajos, ConexionVista, EjecucionId, GuardarConexion,
    GuardarEjecucion, GuardarTrabajo, GuardarUsoFuente, LeerBiblioteca, LeerRutas, LeerTrabajos,
    NuevaEjecucion, Reloj, ResultadoCola, ResultadoEjecucion, RutaVista, TurnosDeConexion,
};
pub use use_cases::{
    ConfigCola, EjecutorIa, ErrorConfigCola, MARGEN_DEL_ARRIENDO, ServicioBiblioteca, ServicioColaIa,
    ServicioConsultasTrabajos,
};
