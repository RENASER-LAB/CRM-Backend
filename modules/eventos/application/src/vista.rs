//! Las vistas que devuelven las consultas: lo que las pantallas de Eventos, Pagos por evento y Check-in muestran. Se arman con
//! lo leído de eventos más lo de contactos y ventas; nada de esto se guarda (el embudo, el cobro y la posición se calculan).

use crate::ports::outbound::Moneda;
use eventos_api::{
    EsperaId, FechaEventoId, InscripcionId, PagoId, PedidoId, ProductoId, RecordatorioId, ReembolsoId,
};
use kernel::{ContactoId, MarcaId, UsuarioId};
use time::OffsetDateTime;

/// Una fecha de un evento.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FechaVista {
    pub id: FechaEventoId,
    pub inicia_en: OffsetDateTime,
    pub termina_en: Option<OffsetDateTime>,
    pub modalidad: String,
    pub lugar: Option<String>,
    pub enlace: Option<String>,
    pub cupos: Option<i32>,
}

/// Un recordatorio y a cuántas inscripciones se les mandó.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecordatorioVista {
    pub id: RecordatorioId,
    pub fecha: FechaEventoId,
    pub momento: String,
    pub programado_para: OffsetDateTime,
    pub estado: String,
    /// `true` si falta la plantilla de WhatsApp: el aviso no podrá salir hasta que la empresa tenga una.
    pub sin_plantilla: bool,
    pub alcance: u32,
}

/// Cuántas inscripciones hay en cada paso y cuántos asistentes compraron algo después (se cuentan, no se guardan).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct EmbudoVista {
    pub registrados: u32,
    pub confirmados: u32,
    pub asistieron: u32,
    pub compraron: u32,
}

/// Un evento con su producto, fechas, embudo y recordatorios.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EventoVista {
    pub producto: ProductoId,
    pub marca: MarcaId,
    pub nombre: String,
    pub precio_centavos: i64,
    pub moneda: Moneda,
    pub estado: String,
    pub dirige: Option<String>,
    pub porcentaje_separacion: u8,
    pub enlace_grupo: Option<String>,
    pub fechas: Vec<FechaVista>,
    pub embudo: EmbudoVista,
    pub recordatorios: Vec<RecordatorioVista>,
}

/// Los totales de la pantalla de eventos.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ResumenVista {
    pub registrados_proximos: u32,
    /// Asistentes de los realizados sobre sus registrados, de 0 a 100 y redondeado.
    pub porcentaje_asistencia: u8,
    /// Asistentes de los realizados que compraron otro producto después.
    pub compraron_despues: u32,
}

/// Quién es la persona.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContactoVista {
    pub id: ContactoId,
    pub nombre: String,
    pub dni: Option<String>,
    pub telefono: Option<String>,
}

/// Lo cobrado de una inscripción, calculado por ventas.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CobroVista {
    /// El pedido de ventas de la inscripción (para sus enlaces y pagos).
    pub pedido: PedidoId,
    /// `PEN` o `USD`.
    pub moneda: &'static str,
    pub total_centavos: i64,
    pub pagado_centavos: i64,
    pub saldo_centavos: i64,
    pub estado: String,
    pub etapa: String,
    pub enlace_enviado: bool,
}

/// Una inscripción con su persona y su cobro.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InscritoVista {
    pub id: InscripcionId,
    pub fecha: FechaEventoId,
    pub codigo: String,
    pub estado: String,
    pub acompanantes: u16,
    pub limite_pago: Option<OffsetDateTime>,
    pub registrada_en: OffsetDateTime,
    pub llegada_en: Option<OffsetDateTime>,
    pub en_grupo_en: Option<OffsetDateTime>,
    pub contacto: Option<ContactoVista>,
    /// `None` si es gratis (sin pedido).
    pub cobro: Option<CobroVista>,
}

/// Alguien de la lista de espera con su lugar en la cola.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EsperaVista {
    pub id: EsperaId,
    pub fecha: FechaEventoId,
    pub contacto_id: ContactoId,
    pub contacto: Option<ContactoVista>,
    pub desde: OffsetDateTime,
    /// Su lugar en la cola (1 es el siguiente); `None` si tiene una oferta vigente y no está en la cola.
    pub posicion: Option<u32>,
    /// Hasta cuándo vale su oferta, si la tiene vigente.
    pub oferta_hasta: Option<OffsetDateTime>,
}

/// La puerta: el contador de todo el evento y lo que coincide con la búsqueda.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PuertaVista {
    pub llegaron: u32,
    pub esperados: u32,
    pub inscritos: Vec<InscritoVista>,
}

/// El evento de una fila de las vistas de pagos.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EventoResumidoVista {
    pub producto: ProductoId,
    pub nombre: String,
}

/// Una excepción de pago: de qué inscripción y de qué evento, y qué pasó.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExcepcionVista {
    /// `duplicado` o `monto`.
    pub tipo: &'static str,
    pub detalle: String,
    pub pago: Option<PagoId>,
    pub monto_centavos: Option<i64>,
    pub pagado_centavos: Option<i64>,
    pub total_centavos: Option<i64>,
    pub inscripcion: InscritoVista,
    pub evento: EventoResumidoVista,
}

/// Un pago aprobado de una inscripción.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PagoDeInscripcionVista {
    pub pago: PagoId,
    pub via: String,
    pub monto_centavos: i64,
    /// `PEN` o `USD`.
    pub moneda: &'static str,
    pub recibido_en: OffsetDateTime,
    pub inscripcion: InscritoVista,
    pub evento: EventoResumidoVista,
}

/// Una devolución que espera que alguien con permiso la apruebe o la rechace, con la persona y el evento.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DevolucionPorAprobarVista {
    pub id: ReembolsoId,
    pub pago: PagoId,
    pub monto_centavos: i64,
    /// `PEN` o `USD`.
    pub moneda: &'static str,
    pub motivo: String,
    /// Quién la pidió: no puede aprobarla ni rechazarla.
    pub solicitado_por: UsuarioId,
    pub solicitado_en: OffsetDateTime,
    pub contacto: Option<ContactoVista>,
    pub evento: EventoResumidoVista,
}

/// Una inscripción de pago con su etapa de cobranza.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CobranzaVista {
    pub inscripcion: InscritoVista,
    pub evento: EventoResumidoVista,
}
