//! Puertos de salida de las consultas: leer ya armado como vistas, sin pasar por las entidades del dominio. Todos reciben el
//! [`Alcance`] (lo propio o todo), las [`MarcasVisibles`] de quien pregunta (spec 028: solo cuentan las oportunidades de esas
//! marcas, aplicado dentro del SQL) y el [`Momento`] (la hora y la zona de la empresa, con la que la base cuenta «hoy»).

use crate::alcance::Alcance;
use crate::vista::{
    ColumnaVista, ContactoVista, LeadVista, PestanasVista, RendimientoVista, ResumenVista, TareaDeHoyVista,
};
use kernel::{
    EmpresaId, ErrorAlmacen, Limite, MarcaId, MarcasVisibles, OportunidadId, TareaId, UsuarioId, Version,
};
use seguimiento_domain::{CanalTarea, EstadoAtencion, Etapa, Origen, VentanaDelDia};
use std::future::Future;
use time::OffsetDateTime;

/// El momento de una lectura: la hora y la zona horaria de la empresa, con la que se cuenta dónde empieza y termina «hoy».
#[derive(Debug, Clone, Copy)]
pub struct Momento<'a> {
    pub ahora: OffsetDateTime,
    /// Un nombre de la base de datos de zonas (`America/Lima`), el que da `empresas-api`.
    pub zona: &'a str,
}

/// Cómo filtrar la bandeja.
#[derive(Debug, Clone, Copy)]
pub struct CriterioBandeja {
    pub marca: Option<MarcaId>,
    /// La pestaña: un estado, o `None` para «todos».
    pub estado: Option<EstadoAtencion>,
    /// Solo las que no tienen asesor.
    pub sin_asignar: bool,
    pub limite: Limite,
}

/// Cómo filtrar el kanban.
#[derive(Debug, Clone, Copy)]
pub struct CriterioKanban {
    pub marca: Option<MarcaId>,
    /// Solo las que no tienen asesor.
    pub sin_asignar: bool,
    pub limite: Limite,
}

/// Lo que lee la bandeja: las cuentas de las pestañas, las filas y si había más.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BandejaLeida {
    pub pestanas: PestanasVista,
    pub filas: Vec<LeadVista>,
    pub hay_mas: bool,
}

/// Una tarea de la ficha, tal como está en la base.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TareaLeida {
    pub id: TareaId,
    pub paso_cadencia: Option<u8>,
    pub canal: CanalTarea,
    pub texto: String,
    pub vence_en: OffsetDateTime,
    pub hecha_en: Option<OffsetDateTime>,
    /// Cuándo se canceló, si se cerró su oportunidad antes de hacerla.
    pub cancelada_en: Option<OffsetDateTime>,
}

/// Una entrada de la línea de tiempo, tal como está en la base.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EntradaLeida {
    pub fecha: OffsetDateTime,
    /// Una interacción (`llamada`, `nota` o `correo`) o un cambio de etapa (la etapa).
    pub tipo_o_etapa: &'static str,
    pub es_interaccion: bool,
    pub texto: Option<String>,
    pub autor_id: Option<UsuarioId>,
}

/// Todo lo que lee la ficha de una oportunidad.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FichaLeida {
    pub id: OportunidadId,
    pub contacto: ContactoVista,
    pub marca_id: MarcaId,
    pub asesor_id: Option<UsuarioId>,
    pub etapa: Etapa,
    pub motivo_perdida: Option<String>,
    pub origen: Option<Origen>,
    pub ingreso: OffsetDateTime,
    pub atendido_en: Option<OffsetDateTime>,
    pub version: Version,
    pub tareas: Vec<TareaLeida>,
    pub linea_de_tiempo: Vec<EntradaLeida>,
    /// Hoy, de las 00:00 a las 00:00, en la zona de la empresa: para decir si su próxima tarea es de hoy.
    pub hoy: VentanaDelDia,
}

/// Leer la bandeja de leads.
pub trait LeerBandeja: Send + Sync {
    /// Las oportunidades visibles con su estado calculado, ordenadas por estado, espera y vencimiento, hasta `limite` (y si
    /// hay más), con las cuentas de las cuatro pestañas (con el filtro de marca, sin el de estado).
    fn bandeja(
        &self,
        empresa: EmpresaId,
        alcance: Alcance,
        marcas: &MarcasVisibles,
        criterio: CriterioBandeja,
        momento: Momento<'_>,
    ) -> impl Future<Output = Result<BandejaLeida, ErrorAlmacen>> + Send;
}

/// Leer el kanban.
pub trait LeerKanban: Send + Sync {
    /// Las seis columnas, cada una con su total y sus primeras `criterio.limite` oportunidades visibles, de la más nueva a la más
    /// vieja.
    fn kanban(
        &self,
        empresa: EmpresaId,
        alcance: Alcance,
        marcas: &MarcasVisibles,
        criterio: CriterioKanban,
        momento: Momento<'_>,
    ) -> impl Future<Output = Result<Vec<ColumnaVista>, ErrorAlmacen>> + Send;
}

/// Leer la ficha de una oportunidad.
pub trait LeerFicha: Send + Sync {
    /// La ficha, o `None` si no existe o no es visible para ese alcance.
    fn ficha(
        &self,
        empresa: EmpresaId,
        alcance: Alcance,
        marcas: &MarcasVisibles,
        oportunidad: OportunidadId,
        momento: Momento<'_>,
    ) -> impl Future<Output = Result<Option<FichaLeida>, ErrorAlmacen>> + Send;
}

/// Leer las tareas de hoy.
pub trait LeerTareasDeHoy: Send + Sync {
    /// Las tareas pendientes de oportunidades abiertas que vencen hoy o ya vencieron, por hora de vencimiento.
    fn tareas_de_hoy(
        &self,
        empresa: EmpresaId,
        alcance: Alcance,
        marcas: &MarcasVisibles,
        momento: Momento<'_>,
    ) -> impl Future<Output = Result<Vec<TareaDeHoyVista>, ErrorAlmacen>> + Send;
}

/// Leer los indicadores.
pub trait LeerIndicadores: Send + Sync {
    /// Los cinco números de gerencia de lo visible.
    fn resumen(
        &self,
        empresa: EmpresaId,
        alcance: Alcance,
        marcas: &MarcasVisibles,
        momento: Momento<'_>,
    ) -> impl Future<Output = Result<ResumenVista, ErrorAlmacen>> + Send;
    /// Por asesor, lo asignado, lo contactado, lo inscrito y lo vencido de lo visible.
    fn rendimiento(
        &self,
        empresa: EmpresaId,
        alcance: Alcance,
        marcas: &MarcasVisibles,
        momento: Momento<'_>,
    ) -> impl Future<Output = Result<Vec<RendimientoVista>, ErrorAlmacen>> + Send;
}

/// Cuántos contactos distintos recibió la campaña de una marca, entre todos sus canales.
pub trait LeerAtribucion: Send + Sync {
    /// Cuenta cada contacto una vez aunque haya dejado varios leads.
    fn contactos_unicos(
        &self,
        empresa: EmpresaId,
        marca: MarcaId,
        campana: kernel::CampanaId,
    ) -> impl Future<Output = Result<i64, ErrorAlmacen>> + Send;
}
