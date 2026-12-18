//! Puertos de salida, partidos por lado y por intención (ISP). `escritura` es de los comandos, `lectura` de las consultas (una
//! consulta nunca usa uno de `escritura`); `empresa`, `reloj` y `contactos` son de los dos lados. Los implementa
//! `seguimiento-outbound`; en las pruebas, un doble en memoria con el mismo contrato (LSP).

mod asesores;
mod contactos;
mod empresa;
mod escritura;
mod lead;
mod lectura;
mod marcas;
mod reloj;

pub use asesores::{ConsultaAsesores, ConsultaEquipo, MiembroDelEquipo};
pub use contactos::{
    AceptacionParaContactos, AceptarEnContactos, ErrorAceptarContacto, ErrorContacto, LeerContactos,
    ResolverContacto,
};
pub use empresa::{ConsultaEmpresa, ConsultaMarca, EstadoEmpresa, ZONA_POR_DEFECTO};
pub use escritura::{
    CambioDeAsesor, ErrorGuardar, GuardarInteraccion, GuardarOportunidad, GuardarTarea, InteraccionGuardada,
    MovimientoDeEtapa, OportunidadGuardada, TareaGuardada, TareaHecha,
};
pub use lead::{GuardarLeadDeLanding, LeadGuardado};
pub use lectura::{
    BandejaLeida, CriterioBandeja, CriterioKanban, EntradaLeida, FichaLeida, LeerAtribucion, LeerBandeja,
    LeerFicha, LeerIndicadores, LeerKanban, LeerTareasDeHoy, Momento, TareaLeida,
};
pub use marcas::LeerMarcasVisibles;
pub use reloj::Reloj;
