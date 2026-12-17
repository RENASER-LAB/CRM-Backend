//! Dominio de eventos: el código de entrada, la inscripción con su check-in, los cupos libres, la lista de espera con su
//! oferta de 12 horas, la fecha del evento y los 3 recordatorios con que nace. No conoce HTTP, base de datos ni runtime
//! (ARCH-01), no lee la hora (la recibe, ARCH-05) y no conoce a `ventas`: si la persona debe algo llega como [`Deuda`].

mod codigo;
mod cupos;
mod error;
mod espera;
mod fecha;
#[cfg(test)]
mod hora_de_prueba;
mod inscripcion;
mod recordatorios;
mod textos;

pub use codigo::{CodigoEntrada, PREFIJO_SIN_LETRAS, PrefijoCodigo};
pub use cupos::{Cupos, alcanza_para, cupos_libres, cupos_libres_de_cifras};
pub use error::ErrorEventos;
pub use espera::{
    DURACION_OFERTA, EsperaDeCupo, Oferta, ofertas_vencidas, ofrecer_cupo, orden_de_cola, siguiente_a_ofrecer,
};
pub use fecha::{FechaEvento, Modalidad, NuevaFecha};
pub use inscripcion::{
    Acompanantes, Deuda, EstadoInscripcion, Inscripcion, InscripcionGuardada, NuevaInscripcion,
    ResultadoCheckin,
};
pub use recordatorios::{
    EstadoRecordatorio, HORAS_ANTES_CON_QR, HORAS_ANTES_RECORDATORIO, MomentoRecordatorio, Recordatorio,
    recordatorios_iniciales,
};
pub use textos::{MAX_TEXTO, enlace_web, texto_corto};

#[cfg(test)]
mod pruebas_espera;
#[cfg(test)]
mod pruebas_inscripcion;
#[cfg(test)]
mod pruebas_recordatorios;
