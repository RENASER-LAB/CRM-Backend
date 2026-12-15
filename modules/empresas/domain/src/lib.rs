//! Dominio de empresas: qué es una empresa válida y en qué estados puede estar. No conoce HTTP, base de datos ni
//! runtime (ARCH-01); no genera ids ni lee la hora (ARCH-05): eso lo da quien lo llama.

mod empresa;
mod marca;
mod valores;

pub use empresa::{CambiosEmpresa, Empresa, EstadoEmpresa, NuevaEmpresa};
pub use marca::{
    CambiosMarca, ColorMarca, EstadoMarca, HashtagMarca, Marca, NombreCorto, NuevaMarca, PlantillaRender,
};
pub use valores::{ErrorDato, Nombre, Ruc, Slug, ZonaHoraria};
