//! Casos de uso de empresas y sus puertos, partidos en comandos (cambian datos, pasan por el dominio) y consultas
//! (solo leen y devuelven vistas). No conoce HTTP ni la base (ARCH-01): habla con el almacén por los puertos de salida
//! y lo llaman por los de entrada.

pub mod ports;
pub mod use_cases;
pub mod vista;

pub use ports::inbound::{
    ComandosEmpresas, ComandosMarcas, ConsultasEmpresas, ConsultasMarcas, CrearEmpresa, CrearMarca,
    EditarEmpresa, EditarMarca, FiltroEmpresas, FiltroMarcas,
};
pub use use_cases::{
    ErrorEmpresas, ServicioComandosEmpresas, ServicioComandosMarcas, ServicioConsultasEmpresas,
    ServicioConsultasMarcas,
};
pub use vista::{EmpresaVista, MarcaVista};
