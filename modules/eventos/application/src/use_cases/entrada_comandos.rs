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
use kernel::{Actor, ContactoId, EmpresaId};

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
    /// Llama a [`ComandosDeEventos::editar_fecha`].
    async fn editar_fecha(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        fecha: FechaEventoId,
        datos: NuevaFecha,
    ) -> Result<(), ErrorDeEventos> {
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
    /// Llama a [`ComandosDeInscripciones::confirmar`].
    async fn confirmar(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        id: InscripcionId,
    ) -> Result<(), ErrorDeEventos> {
        ComandosDeInscripciones::confirmar(self, actor, empresa, id).await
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
    /// Llama a [`ComandosDeInscripciones::marcar_en_grupo`].
    async fn marcar_en_grupo(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        id: InscripcionId,
    ) -> Result<(), ErrorDeEventos> {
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
    /// Llama a [`ComandosDeEspera::anotar`].
    async fn anotar(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        fecha: FechaEventoId,
        contacto: ContactoId,
    ) -> Result<EsperaId, ErrorDeEventos> {
        ComandosDeEspera::anotar(self, actor, empresa, fecha, contacto).await
    }
    /// Llama a [`ComandosDeEspera::ofrecer_siguiente`].
    async fn ofrecer_siguiente(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        fecha: FechaEventoId,
    ) -> Result<Option<OfertaHecha>, ErrorDeEventos> {
        ComandosDeEspera::ofrecer_siguiente(self, actor, empresa, fecha).await
    }
}
