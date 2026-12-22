//! Puertos de entrada de eventos: lo que el adaptador HTTP puede pedirle a los casos de uso, por área. Cada trait lo implementa el
//! servicio concreto de su área (`use_cases/entrada_comandos.rs` y `entrada_consultas.rs`), así `eventos-inbound` no nombra los puertos de salida (ARCH-02). Los
//! comandos están partidos en cuatro áreas y las consultas en una (arquitectura §8).

use crate::ports::outbound::{CambioEvento, EventoCreado, InscripcionHecha, OfertaHecha, Periodo};
use crate::use_cases::{CheckinHecho, DatosDeEvento, DatosDeInscripcion, ErrorDeEventos};
use crate::vista::{
    CobranzaVista, DevolucionPorAprobarVista, EsperaVista, EventoVista, ExcepcionVista, InscritoVista,
    PagoDeInscripcionVista, PuertaVista, ResumenVista,
};
use eventos_api::{EsperaId, FechaEventoId, InscripcionId, ProductoId};
use eventos_domain::NuevaFecha;
use kernel::{Actor, ContactoId, EmpresaId, Limite};
use std::future::Future;

/// El resultado de un caso de uso de eventos.
pub type Resultado<T> = Result<T, ErrorDeEventos>;

/// Crear y editar eventos y sus fechas.
pub trait GestionDeEventos: Send + Sync {
    /// Crea el evento con su producto, su primera fecha y sus 3 recordatorios.
    fn crear_evento(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        datos: DatosDeEvento,
    ) -> impl Future<Output = Resultado<EventoCreado>> + Send;
    /// Cambia lo propio del evento y el nombre o el precio de su producto.
    fn editar_evento(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        producto: ProductoId,
        cambio: CambioEvento,
    ) -> impl Future<Output = Resultado<()>> + Send;
    /// Agrega una fecha con sus recordatorios.
    fn agregar_fecha(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        producto: ProductoId,
        datos: NuevaFecha,
    ) -> impl Future<Output = Resultado<FechaEventoId>> + Send;
    /// Reemplaza los datos de una fecha del evento `producto` y reprograma sus recordatorios no enviados. Una fecha de otro
    /// evento es «no existe».
    fn editar_fecha(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        producto: ProductoId,
        fecha: FechaEventoId,
        datos: NuevaFecha,
    ) -> impl Future<Output = Resultado<()>> + Send;
}

/// Inscribir, confirmar, cancelar y marcar el grupo de WhatsApp.
pub trait GestionDeInscripciones: Send + Sync {
    /// Inscribe a un contacto a una fecha.
    fn inscribir(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        datos: DatosDeInscripcion,
    ) -> impl Future<Output = Resultado<InscripcionHecha>> + Send;
    /// Cancela una inscripción registrada o confirmada.
    fn cancelar(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        id: InscripcionId,
    ) -> impl Future<Output = Resultado<()>> + Send;
    /// Anota que ya está en el grupo de WhatsApp (solo si pagó todo). Una inscripción de otro evento es «no existe».
    fn marcar_en_grupo(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        producto: ProductoId,
        id: InscripcionId,
    ) -> impl Future<Output = Resultado<()>> + Send;
}

/// La puerta: check-in por código y llegada por id.
pub trait GestionDePuerta: Send + Sync {
    /// Lee una entrada en la puerta de un evento.
    fn check_in(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        producto: ProductoId,
        codigo: &str,
    ) -> impl Future<Output = Resultado<CheckinHecho>> + Send;
    /// Marca la llegada de una inscripción.
    fn marcar_llegada(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        id: InscripcionId,
    ) -> impl Future<Output = Resultado<CheckinHecho>> + Send;
    /// Deshace una llegada.
    fn deshacer_llegada(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        id: InscripcionId,
    ) -> impl Future<Output = Resultado<()>> + Send;
}

/// La lista de espera.
pub trait GestionDeEspera: Send + Sync {
    /// Anota a un contacto al final de la cola de una fecha del evento `producto` (de otro evento, «no existe»).
    fn anotar(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        producto: ProductoId,
        fecha: FechaEventoId,
        contacto: ContactoId,
    ) -> impl Future<Output = Resultado<EsperaId>> + Send;
    /// Ofrece el cupo a quien toca en una fecha del evento `producto` (de otro evento, «no existe»).
    fn ofrecer_siguiente(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        producto: ProductoId,
        fecha: FechaEventoId,
    ) -> impl Future<Output = Resultado<Option<OfertaHecha>>> + Send;
}

/// Todas las consultas de eventos y de sus pantallas de pagos.
pub trait ConsultasEventos: Send + Sync {
    /// Los eventos de un periodo.
    fn eventos(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        periodo: Periodo,
        limite: Limite,
    ) -> impl Future<Output = Resultado<Vec<EventoVista>>> + Send;
    /// Un evento.
    fn evento(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        producto: ProductoId,
    ) -> impl Future<Output = Resultado<EventoVista>> + Send;
    /// Los totales.
    fn resumen(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
    ) -> impl Future<Output = Resultado<ResumenVista>> + Send;
    /// Los inscritos de un evento.
    fn inscritos(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        producto: ProductoId,
        limite: Limite,
    ) -> impl Future<Output = Resultado<Vec<InscritoVista>>> + Send;
    /// La lista de espera de un evento.
    fn lista_de_espera(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        producto: ProductoId,
        limite: Limite,
    ) -> impl Future<Output = Resultado<Vec<EsperaVista>>> + Send;
    /// La búsqueda de la puerta.
    fn puerta(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        producto: ProductoId,
        texto: &str,
        limite: Limite,
    ) -> impl Future<Output = Resultado<PuertaVista>> + Send;
    /// Las excepciones de pago.
    fn excepciones_de_pago(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        limite: Limite,
    ) -> impl Future<Output = Resultado<Vec<ExcepcionVista>>> + Send;
    /// Los pagos confirmados.
    fn pagos_confirmados(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        limite: Limite,
    ) -> impl Future<Output = Resultado<Vec<PagoDeInscripcionVista>>> + Send;
    /// Las capturas por revisar de las inscripciones, de la más nueva a la más vieja.
    fn pagos_por_revisar(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        limite: Limite,
    ) -> impl Future<Output = Resultado<Vec<PagoDeInscripcionVista>>> + Send;
    /// La cobranza, con un filtro de etapa opcional.
    fn cobranza(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        etapa: Option<&str>,
        limite: Limite,
    ) -> impl Future<Output = Resultado<Vec<CobranzaVista>>> + Send;
    /// Las devoluciones que esperan una decisión, primero la que más espera (`reembolsos:aprobar`).
    fn devoluciones_por_aprobar(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        limite: Limite,
    ) -> impl Future<Output = Resultado<Vec<DevolucionPorAprobarVista>>> + Send;
}
