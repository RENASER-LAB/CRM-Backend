//! Puertos de salida de Studios. `produccion` es lo que necesita el trabajador para producir un video.

mod produccion;

pub use produccion::{
    ControlCalidad, Encargo, ErrorPaso, MaterialParaMontar, Montador, Planificador, PropuestaPlan,
    SkillUsada, Transcriptor, VideoMontado,
};
