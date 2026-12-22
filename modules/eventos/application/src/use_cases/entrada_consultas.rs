//! El puerto de entrada de las consultas (`ConsultasEventos`) sobre el servicio concreto: cada método llama al del mismo nombre.

use super::{ConsultasDeEventos, ErrorDeEventos};
use crate::ports::inbound::ConsultasEventos;
use crate::ports::outbound::{
    ConsultaEmpresa, LeerCobros, LeerCompras, LeerContactos, LeerDevoluciones, LeerEspera, LeerEventos,
    LeerInscritos, LeerMarcasVisibles, LeerProductos, Periodo, Reloj,
};
use crate::vista::{
    CobranzaVista, DevolucionPorAprobarVista, EsperaVista, EventoVista, ExcepcionVista, InscritoVista,
    PagoDeInscripcionVista, PuertaVista, ResumenVista,
};
use eventos_api::ProductoId;
use kernel::{Actor, EmpresaId, Limite};

impl<E, M, R, P, L, LI, LE, CT, C, CP> ConsultasEventos
    for ConsultasDeEventos<E, M, R, P, L, LI, LE, CT, C, CP>
where
    E: ConsultaEmpresa,
    M: LeerMarcasVisibles,
    R: Reloj,
    P: LeerProductos,
    L: LeerEventos,
    LI: LeerInscritos,
    LE: LeerEspera,
    CT: LeerContactos,
    C: LeerCobros + LeerDevoluciones,
    CP: LeerCompras,
{
    /// Llama a [`ConsultasDeEventos::eventos`].
    async fn eventos(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        periodo: Periodo,
        limite: Limite,
    ) -> Result<Vec<EventoVista>, ErrorDeEventos> {
        ConsultasDeEventos::eventos(self, actor, empresa, periodo, limite).await
    }
    /// Llama a [`ConsultasDeEventos::evento`].
    async fn evento(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        producto: ProductoId,
    ) -> Result<EventoVista, ErrorDeEventos> {
        ConsultasDeEventos::evento(self, actor, empresa, producto).await
    }
    /// Llama a [`ConsultasDeEventos::resumen`].
    async fn resumen(&self, actor: &Actor, empresa: EmpresaId) -> Result<ResumenVista, ErrorDeEventos> {
        ConsultasDeEventos::resumen(self, actor, empresa).await
    }
    /// Llama a [`ConsultasDeEventos::inscritos`].
    async fn inscritos(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        producto: ProductoId,
        limite: Limite,
    ) -> Result<Vec<InscritoVista>, ErrorDeEventos> {
        ConsultasDeEventos::inscritos(self, actor, empresa, producto, limite).await
    }
    /// Llama a [`ConsultasDeEventos::lista_de_espera`].
    async fn lista_de_espera(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        producto: ProductoId,
        limite: Limite,
    ) -> Result<Vec<EsperaVista>, ErrorDeEventos> {
        ConsultasDeEventos::lista_de_espera(self, actor, empresa, producto, limite).await
    }
    /// Llama a [`ConsultasDeEventos::puerta`].
    async fn puerta(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        producto: ProductoId,
        texto: &str,
        limite: Limite,
    ) -> Result<PuertaVista, ErrorDeEventos> {
        ConsultasDeEventos::puerta(self, actor, empresa, producto, texto, limite).await
    }
    /// Llama a [`ConsultasDeEventos::excepciones_de_pago`].
    async fn excepciones_de_pago(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        limite: Limite,
    ) -> Result<Vec<ExcepcionVista>, ErrorDeEventos> {
        ConsultasDeEventos::excepciones_de_pago(self, actor, empresa, limite).await
    }
    /// Llama a [`ConsultasDeEventos::pagos_confirmados`].
    async fn pagos_confirmados(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        limite: Limite,
    ) -> Result<Vec<PagoDeInscripcionVista>, ErrorDeEventos> {
        ConsultasDeEventos::pagos_confirmados(self, actor, empresa, limite).await
    }
    /// Llama a [`ConsultasDeEventos::pagos_por_revisar`].
    async fn pagos_por_revisar(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        limite: Limite,
    ) -> Result<Vec<PagoDeInscripcionVista>, ErrorDeEventos> {
        ConsultasDeEventos::pagos_por_revisar(self, actor, empresa, limite).await
    }
    /// Llama a [`ConsultasDeEventos::cobranza`].
    async fn cobranza(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        etapa: Option<&str>,
        limite: Limite,
    ) -> Result<Vec<CobranzaVista>, ErrorDeEventos> {
        ConsultasDeEventos::cobranza(self, actor, empresa, etapa, limite).await
    }
    /// Llama a [`ConsultasDeEventos::devoluciones_por_aprobar`].
    async fn devoluciones_por_aprobar(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        limite: Limite,
    ) -> Result<Vec<DevolucionPorAprobarVista>, ErrorDeEventos> {
        ConsultasDeEventos::devoluciones_por_aprobar(self, actor, empresa, limite).await
    }
}
