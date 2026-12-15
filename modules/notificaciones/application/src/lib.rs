//! Casos de uso de notificaciones: encolar un aviso (redactarlo y guardarlo) y procesar la cola (tomar un lote, mandar
//! cada correo y registrar el resultado). No conoce HTTP, la base ni el servidor de correo (ARCH-01): pide sus puertos de
//! salida y los conecta `apps/api`.

pub mod ports;
pub mod use_cases;

pub use ports::inbound::{ProcesarCola, ResumenLote};
pub use use_cases::{
    ConfigCola, ErrorConfigCola, MARGEN_DEL_ARRIENDO, ServicioCola, ServicioComandosNotificaciones,
};
