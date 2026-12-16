//! Puerto de entrada de las consultas: lo que solo lee el seguimiento y devuelve vistas.

use crate::use_cases::ErrorSeguimiento;
use crate::vista::{BandejaVista, ColumnaVista, FichaVista, RendimientoVista, ResumenVista, TareaDeHoyVista};
use kernel::{Actor, EmpresaId, Limite, MarcaId, OportunidadId};
use std::future::Future;

/// Cómo filtrar la bandeja: por marca y por pestaña.
#[derive(Debug, Clone)]
pub struct FiltroBandeja {
    pub marca: Option<MarcaId>,
    /// La pestaña (`sin-atender`, `vencida`, `hoy` o `al-dia`); sin valor, todas.
    pub estado: Option<String>,
    /// Solo las oportunidades sin asesor (la pestaña «sin asignar»).
    pub sin_asignar: bool,
    pub limite: Limite,
}

/// Cómo filtrar el kanban: por marca y cuántas tarjetas trae cada columna.
#[derive(Debug, Clone, Copy)]
pub struct FiltroKanban {
    pub marca: Option<MarcaId>,
    /// Solo las oportunidades sin asesor.
    pub sin_asignar: bool,
    pub limite: Limite,
}

/// Todo lo que lee del seguimiento, siempre en nombre de un [`Actor`] cuyo permiso decide el caso de uso (ARCH-02). Cada
/// persona ve lo suyo; con `seguimiento:ver_todo`, lo de toda la empresa. Lo implementa [`crate::ServicioConsultasSeguimiento`]
/// y lo llaman los `GET` del adaptador HTTP.
pub trait ConsultasSeguimiento: Send + Sync {
    fn bandeja(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        filtro: FiltroBandeja,
    ) -> impl Future<Output = Result<BandejaVista, ErrorSeguimiento>> + Send;
    fn kanban(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        filtro: FiltroKanban,
    ) -> impl Future<Output = Result<Vec<ColumnaVista>, ErrorSeguimiento>> + Send;
    fn ficha(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        oportunidad: OportunidadId,
    ) -> impl Future<Output = Result<FichaVista, ErrorSeguimiento>> + Send;
    fn tareas_de_hoy(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
    ) -> impl Future<Output = Result<Vec<TareaDeHoyVista>, ErrorSeguimiento>> + Send;
    fn resumen(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
    ) -> impl Future<Output = Result<ResumenVista, ErrorSeguimiento>> + Send;
    fn rendimiento(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
    ) -> impl Future<Output = Result<Vec<RendimientoVista>, ErrorSeguimiento>> + Send;
}
