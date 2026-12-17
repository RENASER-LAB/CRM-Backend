//! Puertos de salida de los comandos. Cada método recibe el [`Autor`] del cambio y deja su fila de auditoría en la MISMA
//! transacción. Lo que debe ser todo o nada (crear el evento con su producto y recordatorios, inscribir con su pedido y su
//! cupo, ofrecer un cupo) es UN método: la aplicación no conoce transacciones (ARCH-01). Las tablas de eventos no tienen
//! columna de versión: un cambio lleva el estado de antes y el adaptador lo aplica solo si la fila aún lo tiene (`UPDATE … WHERE`
//! con los valores de antes), así dos cambios a la vez no se pisan.

use super::lectura::FechaLeida;
use super::ventas::Moneda;
use eventos_api::{EsperaId, FechaEventoId, InscripcionId, LeadId, PedidoItemId, ProductoId, RecordatorioId};
use eventos_domain::{
    Acompanantes, CodigoEntrada, FechaEvento, Inscripcion, Oferta, PrefijoCodigo, Recordatorio,
};
use kernel::{Autor, ContactoId, EmpresaId, ErrorAlmacen, MarcaId, MensajeId, PlantillaId, UsuarioId};
use std::future::Future;
use time::OffsetDateTime;

/// Por qué no se pudo guardar.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ErrorGuardar {
    /// Lo que se quería cambiar no existe en la empresa.
    #[error("no existe")]
    NoExiste,
    /// La fecha no tiene cupos libres para esas personas.
    #[error("no hay cupos libres")]
    SinCupo,
    /// El contacto ya está inscrito a esa fecha (la clave única de la base).
    #[error("el contacto ya está inscrito en esa fecha")]
    YaInscrito,
    /// El contacto ya está en la lista de espera de esa fecha.
    #[error("el contacto ya está en la lista de espera")]
    YaEnEspera,
    /// Otro cambio llegó antes: la fila ya no está como se leyó.
    #[error("cambió desde que se leyó")]
    Conflicto,
    /// Ventas rechazó un dato (por ejemplo, un precio por encima de su máximo): `campo: motivo`.
    #[error("{0}")]
    DatoInvalido(String),
    #[error(transparent)]
    Almacen(#[from] ErrorAlmacen),
}

/// El producto de ventas que nace con el evento. Ventas valida el precio y la moneda.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NuevoProducto {
    pub marca: MarcaId,
    pub responsable: Option<UsuarioId>,
    pub nombre: String,
    pub precio_centavos: i64,
    pub moneda: Moneda,
}

/// Un recordatorio con su plantilla (si la empresa ya tiene una para ese momento), listo para guardar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecordatorioAProgramar {
    pub plantilla: Option<PlantillaId>,
    pub recordatorio: Recordatorio,
}

/// Todo lo que nace al crear un evento: producto, evento, primera fecha y sus 3 recordatorios.
#[derive(Debug, Clone)]
pub struct NuevoEvento {
    pub producto: NuevoProducto,
    pub dirige: Option<String>,
    pub porcentaje_separacion: u8,
    pub enlace_grupo: Option<String>,
    pub fecha: FechaEvento,
    pub recordatorios: Vec<RecordatorioAProgramar>,
}

/// Los ids de lo que se creó.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EventoCreado {
    pub producto: ProductoId,
    pub fecha: FechaEventoId,
}

/// Lo que se cambia de un evento; `None` deja el campo como está y `Some(None)` lo vacía. Nombre y precio son del producto.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CambioEvento {
    pub nombre: Option<String>,
    pub precio_centavos: Option<i64>,
    pub dirige: Option<Option<String>>,
    pub porcentaje_separacion: Option<u8>,
    pub enlace_grupo: Option<Option<String>>,
}

/// Cómo está un evento antes de editarlo: el adaptador solo cambia la fila si aún tiene estos valores (nada de «gana el último»).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EventoAntes {
    pub nombre: String,
    pub precio_centavos: i64,
    pub dirige: Option<String>,
    pub porcentaje_separacion: u8,
    pub enlace_grupo: Option<String>,
}

/// Un recordatorio que cambia de hora al editar su fecha: cómo estaba y cómo queda.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RecordatorioReprogramado {
    pub id: RecordatorioId,
    pub antes: Recordatorio,
    pub despues: Recordatorio,
}

/// Comandos del evento y sus fechas.
pub trait GuardarEvento: Send + Sync {
    /// Crea producto, evento, primera fecha y recordatorios, todo o nada.
    fn crear_evento(
        &self,
        empresa: EmpresaId,
        autor: &Autor,
        nuevo: &NuevoEvento,
    ) -> impl Future<Output = Result<EventoCreado, ErrorGuardar>> + Send;

    /// Cambia lo propio del evento (y el nombre y el precio de su producto).
    fn editar_evento(
        &self,
        empresa: EmpresaId,
        autor: &Autor,
        producto: ProductoId,
        antes: &EventoAntes,
        cambio: &CambioEvento,
    ) -> impl Future<Output = Result<(), ErrorGuardar>> + Send;

    /// Agrega una fecha al evento con sus recordatorios, todo o nada.
    fn agregar_fecha(
        &self,
        empresa: EmpresaId,
        autor: &Autor,
        producto: ProductoId,
        fecha: &FechaEvento,
        recordatorios: &[RecordatorioAProgramar],
    ) -> impl Future<Output = Result<FechaEventoId, ErrorGuardar>> + Send;

    /// Reemplaza los datos de una fecha existente y reprograma sus recordatorios no enviados, todo o nada. Solo si la fecha y
    /// cada recordatorio siguen como `antes`; si no, `Conflicto`.
    fn editar_fecha(
        &self,
        empresa: EmpresaId,
        autor: &Autor,
        fecha: FechaEventoId,
        antes: &FechaLeida,
        nueva: &FechaEvento,
        reprogramados: &[RecordatorioReprogramado],
    ) -> impl Future<Output = Result<(), ErrorGuardar>> + Send;
}

/// Lo que pide inscribir. El adaptador, dentro de UNA transacción: bloquea la fecha, comprueba los cupos libres con
/// `eventos_domain::cupos_libres` (la oferta vigente del propio contacto no cuenta), asigna el código (siguiente número del
/// prefijo dentro de la empresa), crea el pedido de ventas si no es gratis (un ítem de cantidad `1 + acompañantes`: cada persona
/// paga, aclarado 17), arma la inscripción con `Inscripcion::registrar` y la guarda. La fila de la lista de espera no se toca: su
/// oferta queda cumplida porque el contacto ya tiene una inscripción no cancelada en esa fecha (aclarado 8 del dueño).
/// `ofrecer_siguiente`, los cupos y la cola ignoran a esas personas.
#[derive(Debug, Clone)]
pub struct NuevaInscripcionPedida {
    pub fecha: FechaEventoId,
    pub producto: ProductoId,
    pub contacto: ContactoId,
    pub lead: Option<LeadId>,
    pub prefijo: PrefijoCodigo,
    pub acompanantes: Acompanantes,
    pub limite_pago: Option<OffsetDateTime>,
    pub gratuita: bool,
    /// La moneda del producto: el pedido se crea en ella.
    pub moneda: Moneda,
    pub ahora: OffsetDateTime,
    /// Quién crea el pedido: la persona del equipo de la empresa, o nadie si quien inscribe no es miembro (un admin de
    /// plataforma); así no apunta a una membresía que no existe.
    pub creado_por: Option<UsuarioId>,
}

/// Cómo quedó la inscripción creada.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InscripcionHecha {
    pub id: InscripcionId,
    pub inscripcion: Inscripcion,
    pub pedido_item: Option<PedidoItemId>,
}

/// Una inscripción cargada para cambiarla, con lo que la liga a otros registros.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InscripcionCargada {
    pub id: InscripcionId,
    pub fecha: FechaEventoId,
    pub producto: ProductoId,
    pub contacto: ContactoId,
    pub pedido_item: Option<PedidoItemId>,
    pub inscripcion: Inscripcion,
}

/// Cargar una inscripción para cambiarla (lado de escritura).
pub trait CargarInscripcion: Send + Sync {
    /// Por su id.
    fn por_id(
        &self,
        empresa: EmpresaId,
        id: InscripcionId,
    ) -> impl Future<Output = Result<Option<InscripcionCargada>, ErrorAlmacen>> + Send;

    /// Por el código de su entrada dentro de un evento (la puerta).
    fn por_codigo(
        &self,
        empresa: EmpresaId,
        producto: ProductoId,
        codigo: &CodigoEntrada,
    ) -> impl Future<Output = Result<Option<InscripcionCargada>, ErrorAlmacen>> + Send;
}

/// Comandos de la inscripción.
pub trait GuardarInscripcion: Send + Sync {
    /// Inscribe todo o nada; falla con `SinCupo` o `YaInscrito`.
    fn inscribir(
        &self,
        empresa: EmpresaId,
        autor: &Autor,
        pedida: &NuevaInscripcionPedida,
    ) -> impl Future<Output = Result<InscripcionHecha, ErrorGuardar>> + Send;

    /// Guarda el cambio de estado, llegada o grupo, solo si la fila sigue como `antes` (si no, `Conflicto`).
    fn guardar_cambio(
        &self,
        empresa: EmpresaId,
        autor: &Autor,
        id: InscripcionId,
        antes: &Inscripcion,
        despues: &Inscripcion,
    ) -> impl Future<Output = Result<(), ErrorGuardar>> + Send;
}

/// La oferta que se hizo a alguien de la lista de espera.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OfertaHecha {
    pub espera: EsperaId,
    pub contacto: ContactoId,
    pub oferta: Oferta,
}

/// Comandos de la lista de espera.
pub trait GuardarEspera: Send + Sync {
    /// Anota a un contacto al final de la cola de una fecha; falla con `YaEnEspera`.
    fn anotar(
        &self,
        empresa: EmpresaId,
        autor: &Autor,
        fecha: FechaEventoId,
        contacto: ContactoId,
        desde: OffsetDateTime,
    ) -> impl Future<Output = Result<EsperaId, ErrorGuardar>> + Send;

    /// Ofrece el cupo a quien toca, dentro de UNA transacción con la fecha bloqueada: calcula los cupos libres y usa
    /// `eventos_domain::ofrecer_cupo`. `None` si no hay cupo libre o nadie a quien ofrecer. Dos llamadas a la vez no ofrecen
    /// el mismo cupo.
    fn ofrecer_siguiente(
        &self,
        empresa: EmpresaId,
        autor: &Autor,
        fecha: FechaEventoId,
        ahora: OffsetDateTime,
    ) -> impl Future<Output = Result<Option<OfertaHecha>, ErrorGuardar>> + Send;
}

/// Un recordatorio cargado para cambiarlo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecordatorioCargado {
    pub id: RecordatorioId,
    pub fecha: FechaEventoId,
    pub producto: ProductoId,
    pub recordatorio: Recordatorio,
}

/// Cargar un recordatorio para cambiarlo (lado de escritura).
pub trait CargarRecordatorio: Send + Sync {
    /// Por su id.
    fn por_id(
        &self,
        empresa: EmpresaId,
        id: RecordatorioId,
    ) -> impl Future<Output = Result<Option<RecordatorioCargado>, ErrorAlmacen>> + Send;

    /// Todos los de una fecha (para reprogramarlos al cambiarla).
    fn de_fecha(
        &self,
        empresa: EmpresaId,
        fecha: FechaEventoId,
    ) -> impl Future<Output = Result<Vec<RecordatorioCargado>, ErrorAlmacen>> + Send;
}

/// Comandos de los recordatorios.
pub trait GuardarRecordatorio: Send + Sync {
    /// Anota que el recordatorio se mandó a una inscripción. Una sola vez por inscripción (la clave de la base): devuelve
    /// `true` si lo anotó y `false` si ya estaba.
    fn registrar_envio(
        &self,
        empresa: EmpresaId,
        autor: &Autor,
        recordatorio: RecordatorioId,
        inscripcion: InscripcionId,
        mensaje: Option<MensajeId>,
    ) -> impl Future<Output = Result<bool, ErrorGuardar>> + Send;

    /// Guarda el cambio de estado del recordatorio, solo si sigue como `antes`.
    fn guardar_cambio(
        &self,
        empresa: EmpresaId,
        autor: &Autor,
        id: RecordatorioId,
        antes: &Recordatorio,
        despues: &Recordatorio,
    ) -> impl Future<Output = Result<(), ErrorGuardar>> + Send;
}
