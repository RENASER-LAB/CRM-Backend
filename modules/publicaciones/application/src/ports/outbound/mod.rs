//! Puertos de salida de publicaciones, partidos por intención (ISP): guardar y cargar por el dominio (escritura), leer
//! vistas (lectura), las reglas por red, las plantillas de `render`, los prompts y, en `salida`, aprobar y publicar (spec 023). Los implementa `publicaciones-outbound`;
//! en las pruebas del caso de uso, dobles con el mismo contrato (LSP).

mod actores;
mod archivos;
mod auditoria;
mod avisos;
mod cola;
mod entorno;
mod escritura;
mod fuentes;
mod identidad;
mod imagenes;
mod lectura;
mod marcas;
mod modelos;
mod prompts;
mod regla_red;
mod render;
mod salida;

pub use actores::{AuditarPedido, AvisarCoordinacion, MotivoAviso, ResolverActor};
pub use archivos::{ErrorGuardarImagen, GuardarImagen};
pub use auditoria::{ActorAuditoria, DatosAuditoria};
pub use avisos::AvisoDePublicacion;
pub use cola::{ColaPedidos, MotivoFallo, NuevoPedido, TrabajoPedido};
pub use entorno::{Entorno, NuevoId, Reloj};
pub use escritura::{
    ArchivoDeLamina, CargarPublicacion, DejarPorAprobar, ErrorEnviarAprobacion, ErrorGuardarLamina,
    ErrorGuardarPublicacion, GuardarArchivoDeLamina, GuardarPublicacion, PublicacionCargada,
    PublicacionNueva,
};
pub use fuentes::{BuscarFuentes, FuenteCandidata};
pub use identidad::{DestinoId, PublicacionId};
pub use imagenes::{ImagenLeida, LeerArchivoDeLamina, LeerImagen};
pub use lectura::{
    CursorPublicaciones, EstadoDePedido, LaminaVista, LeerPedidos, LeerPublicaciones, PedidoVista,
    PublicacionVista, ResumenPublicacion,
};
pub use marcas::{EstadoDeEmpresa, LeerMarca, LeerMarcasVisibles, MarcaDeTrabajo};
pub use modelos::{
    ComprobarRutas, ErrorModelo, Imagen, JuzgarImagen, Modelos, PedidoJuicio, PedidoPintura, PedidoRedaccion,
    PintarImagen, RedactarTexto, TareaDeModelo,
};
pub use prompts::{ClavePrompt, PromptVigente, Prompts};
pub use regla_red::{CargarReglaRed, ErrorGuardarReglaRed, GuardarReglaRed};
pub use render::{
    AspectoFlyer, DatoFlyer, ErrorRender, FotoAutorizada, ImagenRenderizada, LaminaFlyer, Paleta,
    PedidoFlyer, PedidoLaminas, ProblemaRender, Render, ResultadoRender,
};
pub use salida::*;
