//! Puertos de salida de las consultas: leer eventos, inscritos y lista de espera como vistas armadas por SQL directo, sin
//! entidades del dominio ni puertos de escritura (arquitectura §8). Cada lectura trae en una sola consulta lo que varias
//! filas necesitan (sin N+1) y todo sale de las 6 tablas de eventos: nada calculado se guarda, el embudo y el alcance se cuentan.

use eventos_api::{EsperaId, FechaEventoId, InscripcionId, PedidoItemId, ProductoId, RecordatorioId};
use kernel::{ContactoId, EmpresaId, ErrorAlmacen, Limite};
use std::future::Future;
use time::OffsetDateTime;

/// Qué eventos se piden: los que tienen alguna fecha por empezar, o los que ya empezaron todas.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Periodo {
    Proximos,
    Realizados,
}

/// Una fecha de un evento tal como está guardada.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FechaLeida {
    pub id: FechaEventoId,
    pub producto: ProductoId,
    pub inicia_en: OffsetDateTime,
    pub termina_en: Option<OffsetDateTime>,
    pub modalidad: String,
    pub lugar: Option<String>,
    pub enlace: Option<String>,
    /// `None` = sin límite.
    pub cupos: Option<i32>,
}

/// Cuántas inscripciones hay en cada paso (se cuentan, no se guardan): las no canceladas, las confirmadas y las que llegaron.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct EmbudoLeido {
    pub registrados: u32,
    pub confirmados: u32,
    pub asistieron: u32,
}

/// Un recordatorio con a cuántas inscripciones se les mandó (los `recordatorio_envios`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecordatorioLeido {
    pub id: RecordatorioId,
    pub fecha: FechaEventoId,
    pub momento: String,
    pub programado_para: OffsetDateTime,
    pub estado: String,
    /// `true` si el recordatorio no tiene plantilla de WhatsApp (la vista avisa que falta).
    pub sin_plantilla: bool,
    pub alcance: u32,
}

/// Un evento con sus fechas, su embudo y sus recordatorios.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EventoLeido {
    pub producto: ProductoId,
    pub dirige: Option<String>,
    pub porcentaje_separacion: u8,
    pub enlace_grupo: Option<String>,
    pub fechas: Vec<FechaLeida>,
    pub embudo: EmbudoLeido,
    pub recordatorios: Vec<RecordatorioLeido>,
}

/// Los totales de la pantalla de eventos: registrados en los próximos y, en los realizados, registrados y asistentes.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ResumenLeido {
    pub registrados_proximos: u32,
    pub registrados_realizados: u32,
    pub asistieron_realizados: u32,
}

/// Leer eventos.
pub trait LeerEventos: Send + Sync {
    /// Los eventos de esos productos del periodo, ordenados por su fecha (los próximos del más cercano; los realizados del más
    /// reciente), con embudo y recordatorios en pocas consultas.
    fn de_productos(
        &self,
        empresa: EmpresaId,
        productos: &[ProductoId],
        periodo: Periodo,
        ahora: OffsetDateTime,
        limite: Limite,
    ) -> impl Future<Output = Result<Vec<EventoLeido>, ErrorAlmacen>> + Send;

    /// Un evento por su producto.
    fn evento(
        &self,
        empresa: EmpresaId,
        producto: ProductoId,
    ) -> impl Future<Output = Result<Option<EventoLeido>, ErrorAlmacen>> + Send;

    /// Una fecha por su id (para saber de qué evento es).
    fn fecha(
        &self,
        empresa: EmpresaId,
        fecha: FechaEventoId,
    ) -> impl Future<Output = Result<Option<FechaLeida>, ErrorAlmacen>> + Send;

    /// El porcentaje de separación de cada uno de esos eventos, en un solo viaje.
    fn separaciones(
        &self,
        empresa: EmpresaId,
        productos: &[ProductoId],
    ) -> impl Future<Output = Result<Vec<(ProductoId, u8)>, ErrorAlmacen>> + Send;

    /// Los totales de esos productos.
    fn resumen(
        &self,
        empresa: EmpresaId,
        productos: &[ProductoId],
        ahora: OffsetDateTime,
    ) -> impl Future<Output = Result<ResumenLeido, ErrorAlmacen>> + Send;
}

/// Una inscripción tal como se muestra, sin cobro ni nombre (eso lo suman ventas y contactos).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InscritoLeido {
    pub id: InscripcionId,
    pub fecha: FechaEventoId,
    pub contacto: ContactoId,
    pub pedido_item: Option<PedidoItemId>,
    pub codigo: String,
    pub estado: String,
    pub acompanantes: u16,
    pub limite_pago: Option<OffsetDateTime>,
    pub registrada_en: OffsetDateTime,
    pub llegada_en: Option<OffsetDateTime>,
    pub en_grupo_en: Option<OffsetDateTime>,
}

/// Cuántas personas llegaron de cuántas se esperan en un evento (cada inscripción no cancelada cuenta 1 más sus acompañantes).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ContadorLeido {
    pub llegaron: u32,
    pub esperados: u32,
}

/// Quién llegó a un evento y cuándo: con eso se cuenta quién compró después.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AsistenteLeido {
    pub producto: ProductoId,
    pub contacto: ContactoId,
    pub llegada_en: OffsetDateTime,
}

/// Una inscripción con el evento al que pertenece.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InscritoDeProducto {
    pub producto: ProductoId,
    pub inscrito: InscritoLeido,
}

/// Leer inscritos.
pub trait LeerInscritos: Send + Sync {
    /// Un lote de las inscripciones con pedido (las de pago, también las canceladas: su dinero se devuelve) de todos esos
    /// eventos, de la más nueva a la más vieja, hasta `tope`, empezando después de `despues` (la última del lote anterior, por
    /// hora de registro e id). De ahí salen las vistas de excepciones, pagos confirmados y cobranza, lote por lote.
    fn de_pago_de_eventos(
        &self,
        empresa: EmpresaId,
        productos: &[ProductoId],
        tope: u32,
        despues: Option<(OffsetDateTime, InscripcionId)>,
    ) -> impl Future<Output = Result<Vec<InscritoDeProducto>, ErrorAlmacen>> + Send;

    /// Quiénes llegaron a esos eventos, en un solo viaje (las inscripciones no canceladas con `llegada_en`).
    fn asistentes_de(
        &self,
        empresa: EmpresaId,
        productos: &[ProductoId],
    ) -> impl Future<Output = Result<Vec<AsistenteLeido>, ErrorAlmacen>> + Send;

    /// Todos los inscritos de un evento, por orden de registro.
    fn de_evento(
        &self,
        empresa: EmpresaId,
        producto: ProductoId,
        limite: Limite,
    ) -> impl Future<Output = Result<Vec<InscritoLeido>, ErrorAlmacen>> + Send;

    /// El contador de la puerta de todo el evento (no solo de lo que se buscó).
    fn contador(
        &self,
        empresa: EmpresaId,
        producto: ProductoId,
    ) -> impl Future<Output = Result<ContadorLeido, ErrorAlmacen>> + Send;

    /// Los inscritos de un evento que coinciden con la búsqueda de la puerta: por código de entrada ya normalizado (`TAL-0001`)
    /// o por alguno de esos contactos (la búsqueda por nombre, DNI o teléfono la resolvió contactos).
    fn de_puerta(
        &self,
        empresa: EmpresaId,
        producto: ProductoId,
        codigo: Option<&str>,
        contactos: &[ContactoId],
        limite: Limite,
    ) -> impl Future<Output = Result<Vec<InscritoLeido>, ErrorAlmacen>> + Send;
}

/// Alguien de la lista de espera tal como está guardado. Su posición y su oferta vigente se calculan con la hora.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EsperaLeida {
    pub id: EsperaId,
    pub fecha: FechaEventoId,
    pub contacto: ContactoId,
    pub desde: OffsetDateTime,
    pub ofrecido_en: Option<OffsetDateTime>,
    pub ofrecido_hasta: Option<OffsetDateTime>,
}

/// Leer la lista de espera.
pub trait LeerEspera: Send + Sync {
    /// Todos los que esperan en las fechas de un evento (en cualquier orden: el orden de la cola se calcula).
    fn de_evento(
        &self,
        empresa: EmpresaId,
        producto: ProductoId,
        limite: Limite,
    ) -> impl Future<Output = Result<Vec<EsperaLeida>, ErrorAlmacen>> + Send;
}
