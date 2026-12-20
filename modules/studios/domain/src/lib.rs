//! Dominio de Studios: el plan de edición de un video y las reglas que debe cumplir antes de montarse (spec 041).

mod plan;

pub use plan::{
    Corte, ErrorPlan, Formato, LimitesPlan, MaterialDelPlan, Modo, Palabra, PlanEdicion, TOLERANCIA_DURACION,
};
