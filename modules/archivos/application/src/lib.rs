//! Casos de uso de archivos: guardar el contenido de una empresa sin duplicarlo y leerlo después. No conoce HTTP, la base
//! ni el disco (ARCH-01): pide sus puertos de salida y los conecta `apps/api`. Los dos casos de uso implementan los
//! traits públicos de `archivos-api` (`GuardarArchivo` y `LeerArchivo`), que son lo que usan los otros módulos.

pub mod ports;
pub mod use_cases;
mod vista;

pub use use_cases::{Guardado, ServicioComandosArchivos, ServicioConsultasArchivos};
pub use vista::ArchivoVista;
