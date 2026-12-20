//! Puertos de salida de IA, partidos por intención (ISP): leer rutas (consulta), guardar conexiones, ejecuciones y
//! trabajos (comandos), buscar y marcar usos en la biblioteca, llevar la cola, tomar el turno de una conexión y leer la hora. Los implementa `ia-outbound`; en las
//! pruebas, dobles con el mismo contrato (LSP).

mod biblioteca;
mod documentos;
mod escritura;
mod lectura;
mod reloj;
mod turnos;

pub use biblioteca::{GuardarUsoFuente, LeerBiblioteca};
pub use documentos::{
    ArriendoVectores, BuscarSimilares, ColaDeEmbeddings, DocumentoVista, EmpresasDeDocumentos, EstadoActual,
    FiltroSimilitud, GuardarDocumento, GuardarRolesDocumento, LeerDocumentos, LotePendiente, ResultadoSubida,
    RolesDeDocumentos,
};
pub use escritura::{
    CambioConexion, CierreEjecucion, ColaDeTrabajos, EjecucionId, GuardarConexion, GuardarEjecucion,
    GuardarTrabajo, NuevaEjecucion, ResultadoCola, ResultadoEjecucion,
};
pub use lectura::{ConexionVista, LeerRutas, LeerTrabajos, RutaVista};
pub use reloj::Reloj;
pub use turnos::TurnosDeConexion;
