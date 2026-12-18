//! Los puertos de entrada de los comandos (`GestionDe…`) sobre los servicios concretos: cada método llama al del mismo nombre del
//! servicio. Así el adaptador HTTP depende de los traits y no de los puertos de salida (ARCH-02).

use super::{
    CheckinHecho, ComandosDeEspera, ComandosDeEventos, ComandosDeInscripciones, ComandosDePuerta,
    DatosDeEvento, DatosDeInscripcion, ErrorDeEventos,
};
use crate::ports::inbound::{GestionDeEspera, GestionDeEventos, GestionDeInscripciones, GestionDePuerta};
use crate::ports::outbound::{
    CambioEvento, CargarInscripcion, CargarRecordatorio, ConsultaEmpresa, EventoCreado, GuardarEspera,
    GuardarEvento, GuardarInscripcion, InscripcionHecha, LeerCobros, LeerEventos, LeerMarcasVisibles,
    LeerProductos, OfertaHecha, Reloj, ResolverPlantillas,
};
use eventos_api::{EsperaId, FechaEventoId, InscripcionId, ProductoId};
use eventos_domain::NuevaFecha;
use kernel::{Acceso, Actor, ContactoId, EmpresaId, Permiso};

impl<E, M, R, P, PL, L, CR, G> GestionDeEventos for ComandosDeEventos<E, M, R, P, PL, L, CR, G>
where
    E: ConsultaEmpresa,
    M: LeerMarcasVisibles,
    R: Reloj,
    P: LeerProductos,
    PL: ResolverPlantillas,
    L: LeerEventos,
    CR: CargarRecordatorio,
    G: GuardarEvento,
{
    /// Llama a [`ComandosDeEventos::crear_evento`].
    async fn crear_evento(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        datos: DatosDeEvento,
    ) -> Result<EventoCreado, ErrorDeEventos> {
        ComandosDeEventos::crear_evento(self, actor, empresa, datos).await
    }
    /// Llama a [`ComandosDeEventos::editar_evento`].
    async fn editar_evento(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        producto: ProductoId,
        cambio: CambioEvento,
    ) -> Result<(), ErrorDeEventos> {
        ComandosDeEventos::editar_evento(self, actor, empresa, producto, cambio).await
    }
    /// Llama a [`ComandosDeEventos::agregar_fecha`].
    async fn agregar_fecha(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        producto: ProductoId,
        datos: NuevaFecha,
    ) -> Result<FechaEventoId, ErrorDeEventos> {
        ComandosDeEventos::agregar_fecha(self, actor, empresa, producto, datos).await
    }
    /// Comprueba con [`fecha_del_evento`] que la fecha sea del evento y llama a [`ComandosDeEventos::editar_fecha`].
    async fn editar_fecha(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        producto: ProductoId,
        fecha: FechaEventoId,
        datos: NuevaFecha,
    ) -> Result<(), ErrorDeEventos> {
        fecha_del_evento(
            actor,
            Permiso::EventosManejar,
            &self.eventos,
            empresa,
            producto,
            fecha,
        )
        .await?;
        ComandosDeEventos::editar_fecha(self, actor, empresa, fecha, datos).await
    }
}

impl<E, M, R, P, L, C, CI, GI> GestionDeInscripciones for ComandosDeInscripciones<E, M, R, P, L, C, CI, GI>
where
    E: ConsultaEmpresa,
    M: LeerMarcasVisibles,
    R: Reloj,
    P: LeerProductos,
    L: LeerEventos,
    C: LeerCobros,
    CI: CargarInscripcion,
    GI: GuardarInscripcion,
{
    /// Llama a [`ComandosDeInscripciones::inscribir`].
    async fn inscribir(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        datos: DatosDeInscripcion,
    ) -> Result<InscripcionHecha, ErrorDeEventos> {
        ComandosDeInscripciones::inscribir(self, actor, empresa, datos).await
    }
    /// Llama a [`ComandosDeInscripciones::cancelar`].
    async fn cancelar(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        id: InscripcionId,
    ) -> Result<(), ErrorDeEventos> {
        ComandosDeInscripciones::cancelar(self, actor, empresa, id).await
    }
    /// Comprueba (si el actor puede, ver [`puede`]) que la inscripción sea del evento y llama a [`ComandosDeInscripciones::marcar_en_grupo`].
    async fn marcar_en_grupo(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        producto: ProductoId,
        id: InscripcionId,
    ) -> Result<(), ErrorDeEventos> {
        if puede(actor, empresa, Permiso::InscripcionesManejar) {
            match self.cargar.por_id(empresa, id).await? {
                Some(cargada) if cargada.producto == producto => {}
                _ => return Err(ErrorDeEventos::NoExiste),
            }
        }
        ComandosDeInscripciones::marcar_en_grupo(self, actor, empresa, id).await
    }
}

impl<E, M, R, P, C, CI, GI> GestionDePuerta for ComandosDePuerta<E, M, R, P, C, CI, GI>
where
    E: ConsultaEmpresa,
    M: LeerMarcasVisibles,
    R: Reloj,
    P: LeerProductos,
    C: LeerCobros,
    CI: CargarInscripcion,
    GI: GuardarInscripcion,
{
    /// Llama a [`ComandosDePuerta::check_in`].
    async fn check_in(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        producto: ProductoId,
        codigo: &str,
    ) -> Result<CheckinHecho, ErrorDeEventos> {
        ComandosDePuerta::check_in(self, actor, empresa, producto, codigo).await
    }
    /// Llama a [`ComandosDePuerta::marcar_llegada`].
    async fn marcar_llegada(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        id: InscripcionId,
    ) -> Result<CheckinHecho, ErrorDeEventos> {
        ComandosDePuerta::marcar_llegada(self, actor, empresa, id).await
    }
    /// Llama a [`ComandosDePuerta::deshacer_llegada`].
    async fn deshacer_llegada(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        id: InscripcionId,
    ) -> Result<(), ErrorDeEventos> {
        ComandosDePuerta::deshacer_llegada(self, actor, empresa, id).await
    }
}

impl<E, M, R, P, L, G> GestionDeEspera for ComandosDeEspera<E, M, R, P, L, G>
where
    E: ConsultaEmpresa,
    M: LeerMarcasVisibles,
    R: Reloj,
    P: LeerProductos,
    L: LeerEventos,
    G: GuardarEspera,
{
    /// Comprueba con [`fecha_del_evento`] que la fecha sea del evento y llama a [`ComandosDeEspera::anotar`].
    async fn anotar(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        producto: ProductoId,
        fecha: FechaEventoId,
        contacto: ContactoId,
    ) -> Result<EsperaId, ErrorDeEventos> {
        fecha_del_evento(
            actor,
            Permiso::InscripcionesManejar,
            &self.eventos,
            empresa,
            producto,
            fecha,
        )
        .await?;
        ComandosDeEspera::anotar(self, actor, empresa, fecha, contacto).await
    }
    /// Comprueba con [`fecha_del_evento`] que la fecha sea del evento y llama a [`ComandosDeEspera::ofrecer_siguiente`].
    async fn ofrecer_siguiente(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        producto: ProductoId,
        fecha: FechaEventoId,
    ) -> Result<Option<OfertaHecha>, ErrorDeEventos> {
        fecha_del_evento(
            actor,
            Permiso::InscripcionesManejar,
            &self.eventos,
            empresa,
            producto,
            fecha,
        )
        .await?;
        ComandosDeEspera::ofrecer_siguiente(self, actor, empresa, fecha).await
    }
}

/// ¿Puede el actor hacer el cambio? Solo entonces se mira el evento de la ruta: quien no tiene el permiso recibe el 403 (o el 404
/// de lo ajeno) que decide el caso de uso, y no un 404 por la fecha. No registra nada: la negación la registra el caso de uso.
fn puede(actor: &Actor, empresa: EmpresaId, permiso: Permiso) -> bool {
    actor.puede(empresa, permiso, true) == Acceso::Permitido
}

/// Si el actor puede hacer el cambio ([`puede`]), la fecha tiene que existir y ser del evento de la ruta; si no, «no existe» (404).
/// La usan los métodos que reciben el evento y una fecha suya.
async fn fecha_del_evento(
    actor: &Actor,
    permiso: Permiso,
    eventos: &impl LeerEventos,
    empresa: EmpresaId,
    producto: ProductoId,
    fecha: FechaEventoId,
) -> Result<(), ErrorDeEventos> {
    if !puede(actor, empresa, permiso) {
        return Ok(());
    }
    match eventos.fecha(empresa, fecha).await? {
        Some(f) if f.producto == producto => Ok(()),
        _ => Err(ErrorDeEventos::NoExiste),
    }
}
