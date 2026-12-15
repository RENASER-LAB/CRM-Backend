//! Puertos de salida de IA, partidos por intención (ISP): leer rutas (consulta), guardar conexiones, ejecuciones y
//! trabajos (comandos), llevar la cola, tomar el turno de una conexión y leer la hora. Los implementa `ia-outbound`; en las
//! pruebas, dobles con el mismo contrato (LSP).

mod escritura;
mod lectura;
mod reloj;
mod turnos;

pub use escritura::{
    CambioConexion, CierreEjecucion, ColaDeTrabajos, EjecucionId, GuardarConexion, GuardarEjecucion,
    GuardarTrabajo, NuevaEjecucion, ResultadoCola, ResultadoEjecucion,
};
pub use lectura::{ConexionVista, LeerRutas, RutaVista};
pub use reloj::Reloj;
pub use turnos::TurnosDeConexion;
