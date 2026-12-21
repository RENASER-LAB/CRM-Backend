//! Dominio de Studios: el plan de edición de un video, la producción con sus estados, el material con su permiso de uso y el
//! perfil creativo de cada marca (spec 041). Sin HTTP, base ni IA (ARCH-01).

mod material;
mod perfil;
mod plan;
mod produccion;

pub use material::{DatosMaterial, MAX_RUTA, Material, RutaRelativa};
pub use perfil::{DuenoPerfil, MAX_CAMPO_PERFIL, PerfilMarca};
pub use plan::{
    Corte, ErrorPlan, Formato, LimitesPlan, MaterialDelPlan, Modo, Palabra, PlanEdicion, TOLERANCIA_DURACION,
};
pub use produccion::{
    DURACION_MAX_MS, DURACION_MIN_MS, DatosProduccion, ErrorProduccion, Estado, Etapa, MAX_CORRECCIONES,
    MAX_MATERIALES, MAX_ORDEN, MAX_REINTENTOS, Produccion, ProduccionGuardada,
};
