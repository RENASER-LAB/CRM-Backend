//! Puertos de salida de aprobar y publicar (spec 023), partidos por intención (ISP): lo que se sabe de otros módulos (canales y
//! zona horaria), el lado de los comandos (decidir, destinos, reglas), la cola del trabajador, la red (el contrato que cumple el
//! simulador y cumplirán los adaptadores reales) y el lado de las consultas (vistas por SQL, CQRS ligero). Los implementa
//! `publicaciones-outbound`; en las pruebas de los casos de uso, dobles con el mismo contrato.

mod canales;
mod cola;
mod escritura;
mod lectura;
mod red;

pub use canales::{CanalDeSalida, LeerCanales, ZonaDeEmpresa};
pub use cola::{ColaSalidas, DestinoPorMedir, DestinoReclamado, IntentoNuevo, PiezaParaPublicar, Registro};
pub use escritura::{
    Aprobacion, CargarSalida, ComandoRepetido, DecidirPublicacion, DestinoGuardado, DestinoPedido,
    DestinoVisto, Devolucion, ErrorDecidir, ErrorDestinos, FijarDestinos, GuardarDestinos,
    GuardarReglasAprobacion, Movimiento, PiezaParaDecidir, RevisionNueva, vistos_coinciden,
};
pub use lectura::{
    FilaCalendario, LeerSalidas, MetricaVista, ReglasGuardadas, RevisionVista, SalidaVista, VistaDestino,
};
pub use red::{
    Hallazgo, LaminaPublica, MedirEnRed, Metricas, PublicarEnRed, ResultadoPublicacion, SolicitudPublicacion,
    VerificarEnRed,
};
