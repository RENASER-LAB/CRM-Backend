//! Casos de uso de anuncios (spec 024, B1): registrar y cambiar las cuentas que anuncian y registrar Pixels y textos de marca
//! (comandos), y listarlos (consultas). El permiso lo decide [`acceso`]; los puertos de salida están en [`ports`].

mod acceso;
pub mod ports;
mod use_cases;

pub use ports::{
    CambioCuenta, ConsultaEmpresa, ErrorGuardar, EstadoEmpresa, GuardarAnuncios, LeerAnuncios,
    LeerMarcasVisibles, VistaCuenta, VistaRecurso,
};
pub use use_cases::comandos::{
    ComandosAnuncios, DatosCuenta, PedidoCambioCuenta, PedidoRecurso, ServicioComandosAnuncios,
};
pub use use_cases::consultas::{ConsultasAnuncios, ServicioConsultasAnuncios};
pub use use_cases::error::ErrorAnuncios;
pub mod pixel;
pub use pixel::{ConsultasPixel, ServicioPixeles};
