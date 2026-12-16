//! Dominio de contactos: la persona interesada, una sola vez por empresa, con sus teléfonos, correos e id de WhatsApp y
//! si aceptó o dejó de aceptar que le escriban. No conoce HTTP, base de datos ni runtime (ARCH-01).

mod aceptacion;
mod consentimiento;
mod contacto;
mod valores;

pub use aceptacion::{AceptacionValida, CANAL_DE_LANDING, FINALIDAD_DE_LANDING, FUENTE_DE_LANDING};
pub use consentimiento::{
    Canal, Consentimiento, Finalidad, NuevoConsentimiento, canal_desde_texto, finalidad_desde_texto,
};
pub use contacto::{
    CambiosContacto, Contacto, DatosCambio, DatosContacto, Identidad, IdentidadId, NuevaIdentidad,
    NuevoContacto, TipoIdentidad,
};
pub use valores::{
    Correo, Documento, ErrorDato, IdWhatsapp, NombreContacto, NumeroDocumento, Telefono, TipoDocumento,
};
