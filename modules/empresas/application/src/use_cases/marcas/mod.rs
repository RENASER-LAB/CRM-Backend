//! Los casos de uso de marcas, partidos por lado: `comandos` valida con el dominio y guarda; `consultas` lee vistas.
//! Los dos usan el error y la regla de acceso de `use_cases` (los mismos de empresas).

mod comandos;
mod consultas;

pub use comandos::ServicioComandosMarcas;
pub use consultas::ServicioConsultasMarcas;
