//! oferta de 12 horas, la fecha del evento y los 3 recordatorios con que nace. No conoce HTTP, base de datos ni runtime
//! (ARCH-01), no lee la hora (la recibe, ARCH-05) y no conoce a `ventas`: si la persona debe algo llega como `Deuda`.

mod codigo;
mod error;
mod espera;
#[cfg(test)]
mod hora_de_prueba;
mod inscripcion;

pub use codigo::{CodigoEntrada, PrefijoCodigo};
pub use error::ErrorEventos;
pub use espera::{
    DURACION_OFERTA, EsperaDeCupo, Oferta, ofertas_vencidas, ofrecer_cupo, siguiente_a_ofrecer,
};
pub use inscripcion::{
    Acompanantes, Deuda, EstadoInscripcion, Inscripcion, InscripcionGuardada, NuevaInscripcion,
    ResultadoCheckin,
};

#[cfg(test)]
mod pruebas_espera;
#[cfg(test)]
mod pruebas_inscripcion;
