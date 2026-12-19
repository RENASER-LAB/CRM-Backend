//! Casos de uso de captación (spec 024, B1): el receptor único de registro de las landings (plan §9). Valida en orden lo barato
//! primero (campo trampa, campaña por código, casilla, versión del consentimiento, tope de pedidos, respuestas), entrega a
//! seguimiento y, con un envío completo y calificado, intenta siempre los tres efectos idempotentes (inscripción, filas de la
//! Conversions API y confirmación por WhatsApp). Un envío completo deja antes su fila de recuperación en la cola de salida, que
//! el trabajador repite si el pedido se cae a medias (R39). Sin módulo de datos propio: todo pasa por los puertos de [`ports`].

pub mod ports;
mod registro;
mod tope;

pub use ports::{
    Campanas, Confirmaciones, ConsentimientoCampana, DatosCampana, Entregado, EnvioDeRespuestas,
    ErrorEntrega, ErrorEvaluar, Evaluado, FalloConfirmacion, FilaDeSalida, Inscripciones, Reserva,
    ResultadoEntrega, Salida, Seguimiento, TipoFila,
};
pub use registro::{
    ErrorRecepcion, EstadoRecepcion, EventIds, FinRecuperacion, OrigenPedido, PedidoRegistro,
    RecibirRegistros, RegistroValidado, ServicioRegistro,
};
pub use tope::{ConfigTope, TopeDeRegistros};
