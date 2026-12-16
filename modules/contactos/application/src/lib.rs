//! Casos de uso de contactos (la persona interesada, sus identidades y su consentimiento), partidos en comandos (cambian
//! datos, pasan por el dominio) y consultas (solo leen y devuelven vistas). No conoce HTTP ni la base (ARCH-01).

pub mod busqueda;
pub mod ports;
pub mod use_cases;
pub mod vista;

pub use busqueda::BusquedaContactos;
pub use ports::inbound::{
    AgregarIdentidad, ComandosContactos, ConsultasContactos, CrearContacto, EditarContacto, FiltroContactos,
    RegistrarConsentimiento,
};
pub use use_cases::{ErrorContactos, ServicioComandosContactos, ServicioConsultasContactos};
pub use vista::{ConsentimientoVista, ContactoItem, ContactoVista, IdentidadVista, resumen_de};
