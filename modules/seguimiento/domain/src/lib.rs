//! Dominio de seguimiento: la oportunidad (el interés de un contacto en una marca), sus seis etapas, la cadencia fija de
//! tareas, el estado de atención que se calcula y las interacciones. No conoce HTTP, base de datos ni runtime (ARCH-01) y no
//! lee la hora: la recibe como dato (ARCH-05).

mod atencion;
mod cadencia;
#[cfg(test)]
mod hora_de_prueba;
mod interaccion;
mod oportunidad;
mod registro;
mod valores;

pub use atencion::{
    Atencion, DatosDeAtencion, EstadoAtencion, PLAZO_PRIMER_CONTACTO_MIN, VentanaDelDia, calcular_atencion,
    ordenar_por_urgencia,
};
pub use cadencia::{EstadoPaso, PASOS_DE_CADENCIA, PasoCadencia, TareaNueva, cadencia_de, estado_de_paso};
pub use interaccion::{AutorInteraccion, NuevaInteraccion};
pub use oportunidad::{CambioDeEtapa, NuevaOportunidad, Oportunidad};
pub use registro::{DatosDeLead, MAX_RESPUESTA, MAX_RESPUESTAS, NuevoLead, respuestas_caben};
pub use valores::{CanalTarea, ErrorDato, Etapa, MotivoPerdida, Origen, TextoInteraccion, TipoInteraccion};
