//! Puertos de salida de Studios. `produccion` es lo que necesita el trabajador para producir un video (los pasos lentos);
//! `escritura` y `lectura` separan comandos de consultas; `cola` es la cola del trabajador; `carpetas`, el disco; `entorno`,
//! la hora, los ids, la auditoría y lo que viene de otros módulos.

mod carpetas;
mod cola;
mod entorno;
mod escritura;
mod lectura;
mod produccion;

pub use carpetas::{Carpetas, ErrorRuta};
pub use cola::{Arriendo, ColaProducciones};
pub use entorno::{
    ActorAuditoria, DatosAuditoria, EstadoDeEmpresa, LeerMarca, LeerMarcasVisibles, NuevoId, Reloj,
};
pub use escritura::{
    BuscarProduccion, Cambio, Creada, EscribirProducciones, GuardarPerfil, Materiales, NuevaRevision,
    PlanGuardado, Planes, Registrado, Transcripciones,
};
pub use lectura::{
    CursorMateriales, CursorProducciones, LeerMateriales, LeerPerfiles, LeerProducciones, MaterialVista,
    PerfilVista, ProduccionVista, ResumenProduccion,
};
pub use produccion::{
    ControlCalidad, Encargo, ErrorPaso, MaterialParaMontar, Montador, Planificador, PropuestaPlan,
    SkillUsada, Transcriptor, VideoMontado,
};
