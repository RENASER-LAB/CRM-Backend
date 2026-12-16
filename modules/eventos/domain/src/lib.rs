//! Dominio de eventos: el código de entrada, la inscripción con su check-in, los cupos libres, la lista de espera con su
//! oferta de 12 horas, la fecha del evento y los 3 recordatorios con que nace. No conoce HTTP, base de datos ni runtime
//! (ARCH-01), no lee la hora (la recibe, ARCH-05) y no conoce a `ventas`: si la persona debe algo llega como `Deuda`.

mod codigo;
mod error;
#[cfg(test)]
mod hora_de_prueba;
mod inscripcion;

pub use codigo::{CodigoEntrada, PrefijoCodigo};
pub use error::ErrorEventos;
pub use inscripcion::{
    Acompanantes, Deuda, EstadoInscripcion, Inscripcion, InscripcionGuardada, NuevaInscripcion,
    ResultadoCheckin,
};

#[cfg(test)]
mod pruebas_inscripcion;
