//! Puertos de salida de publicaciones, partidos por intención (ISP): guardar y cargar por el dominio (escritura), leer
//! vistas (lectura), las reglas por red, las plantillas de `render` y los prompts. Los implementa `publicaciones-outbound`;
//! en las pruebas del caso de uso, dobles con el mismo contrato (LSP).

mod auditoria;
mod escritura;
mod identidad;
mod lectura;
mod prompts;
mod regla_red;
mod render;

pub use auditoria::{ActorAuditoria, DatosAuditoria};
pub use escritura::{
    ArchivoDeLamina, CargarPublicacion, DejarPorAprobar, ErrorEnviarAprobacion, ErrorGuardarLamina,
    ErrorGuardarPublicacion, GuardarArchivoDeLamina, GuardarPublicacion, PublicacionCargada,
    PublicacionNueva,
};
pub use identidad::PublicacionId;
pub use lectura::{
    CursorPublicaciones, LaminaVista, LeerPublicaciones, PublicacionVista, ResumenPublicacion,
};
pub use prompts::{ClavePrompt, PromptVigente, Prompts};
pub use regla_red::{CargarReglaRed, ErrorGuardarReglaRed, GuardarReglaRed};
pub use render::{
    AspectoFlyer, DatoFlyer, ErrorRender, FotoAutorizada, ImagenRenderizada, LaminaFlyer, Paleta,
    PedidoFlyer, PedidoLaminas, ProblemaRender, Render, ResultadoRender,
};
