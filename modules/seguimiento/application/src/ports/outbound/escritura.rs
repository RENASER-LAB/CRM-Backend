//! Puertos de salida de los comandos: escribir oportunidades, tareas e interacciones y devolver cómo quedaron. Cada método
//! recibe el [`Autor`] del cambio y deja su fila de auditoría en la MISMA transacción: si el cambio falla no queda fila, y si
//! la fila falla no se guarda el cambio (018-R15). Los que tocan algo existente reciben el [`Alcance`] y las [`MarcasVisibles`] de quien actúa (spec 028): lo ajeno, y lo de una marca
//! que no ve, no existe.

use crate::alcance::Alcance;
use kernel::{Autor, EmpresaId, ErrorAlmacen, MarcasVisibles, OportunidadId, TareaId, UsuarioId, Version};
use seguimiento_domain::{CambioDeEtapa, CanalTarea, NuevaInteraccion, NuevaOportunidad, Oportunidad};
use std::future::Future;
use time::OffsetDateTime;

/// Por qué no se pudo guardar.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ErrorGuardar {
    /// La oportunidad o la tarea no existe en la empresa, o es de otro asesor y quien pide no ve todo.
    #[error("no existe")]
    NoExiste,
    #[error("la oportunidad cambió desde que se leyó")]
    ConflictoVersion,
    /// La tarea se canceló al cerrar su oportunidad: ya no se puede marcar.
    #[error("la tarea está cancelada")]
    TareaCancelada,
    /// El asesor no es una persona de la empresa (lo dice la clave foránea).
    #[error("el asesor no es de la empresa")]
    AsesorNoExiste,
    /// El asesor no ve la marca de la oportunidad: se le dejaría algo que recibe como 404 (028-R7).
    #[error("el asesor no ve la marca de la oportunidad")]
    AsesorNoVeLaMarca,
    /// El contacto ya tiene una oportunidad abierta en esa marca (018, D8). Lleva su id solo si cae dentro del alcance de quien
    /// pregunta (018-R19): si es de otro asesor, `None`, para no revelar que existe.
    #[error("ya hay una oportunidad abierta de ese contacto en esa marca")]
    YaHayUnaAbierta(Option<OportunidadId>),
    #[error(transparent)]
    Almacen(#[from] ErrorAlmacen),
}

/// Una tarea tal como quedó guardada.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TareaGuardada {
    pub id: TareaId,
    pub paso_cadencia: Option<u8>,
    pub canal: CanalTarea,
    pub texto: String,
    pub vence_en: OffsetDateTime,
    pub hecha_en: Option<OffsetDateTime>,
}

/// Lo que devuelve crear una oportunidad: ella y sus tareas de cadencia, por orden de día.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OportunidadGuardada {
    pub oportunidad: Oportunidad,
    pub tareas: Vec<TareaGuardada>,
}

/// Lo que devuelve marcar una tarea como hecha.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TareaHecha {
    pub tarea: TareaGuardada,
    pub oportunidad: OportunidadId,
    /// Los pasos de la cadencia hechos de esa oportunidad, con este incluido.
    pub intentos: i64,
}

/// Lo que devuelve registrar una interacción.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InteraccionGuardada {
    pub creado_en: OffsetDateTime,
    /// `true` si esta interacción marcó `atendido_en`.
    pub marco_atencion: bool,
}

/// Lo que pide mover una oportunidad de etapa: a dónde, con qué versión se leyó y a qué hora se pide (de ella cuelga la
/// cadencia nueva si se reabre).
#[derive(Debug, Clone, Copy)]
pub struct MovimientoDeEtapa<'a> {
    pub cambio: &'a CambioDeEtapa,
    pub version: Version,
    pub ahora: OffsetDateTime,
}

/// Lo que pide cambiar de asesor: el asesor nuevo (o ninguno), las marcas que ve ese asesor (`Todas` si no hay asesor: no se
/// filtra) y con qué versión se leyó la oportunidad.
#[derive(Debug, Clone)]
pub struct CambioDeAsesor {
    pub asesor: Option<UsuarioId>,
    pub marcas_del_asesor: MarcasVisibles,
    pub version: Version,
}

/// Escribir oportunidades.
pub trait GuardarOportunidad: Send + Sync {
    /// En una transacción: el lead (si trae origen), la oportunidad en `nuevo` con su primera fila de historial, sus tareas de
    /// cadencia y la fila `crear`. Si algo falla, no queda nada. [`ErrorGuardar::AsesorNoExiste`] si el asesor no es de la
    /// empresa. Si ese contacto ya tiene una abierta en esa marca, [`ErrorGuardar::YaHayUnaAbierta`], con su id solo si cae
    /// dentro de `alcance`.
    fn crear(
        &self,
        autor: &Autor,
        empresa: EmpresaId,
        alcance: Alcance,
        nueva: &NuevaOportunidad,
    ) -> impl Future<Output = Result<OportunidadGuardada, ErrorGuardar>> + Send;
    /// Pasa la oportunidad a la etapa del cambio solo si `version` coincide. Si de verdad cambia de etapa, sube la versión y anota
    /// el historial y `cambiar_etapa`; si pide la misma que ya tiene, la devuelve como está, sin tocar nada. Si pasa de abierta a
    /// cerrada (`cliente` o `perdido`), cancela sus tareas pendientes (`cancelar_tareas`); si pasa de cerrada a abierta, arma su
    /// cadencia de nuevo desde `ahora` (`armar_cadencia`). Si ya hay otra abierta de ese contacto en esa marca,
    /// [`ErrorGuardar::YaHayUnaAbierta`], con su id solo si cae dentro de `alcance`.
    fn mover_de_etapa(
        &self,
        autor: &Autor,
        empresa: EmpresaId,
        alcance: Alcance,
        marcas: &MarcasVisibles,
        oportunidad: OportunidadId,
        movimiento: MovimientoDeEtapa<'_>,
    ) -> impl Future<Output = Result<Oportunidad, ErrorGuardar>> + Send;
    /// Cambia el asesor solo si `version` coincide y el asesor nuevo ve la marca de la oportunidad (si no,
    /// [`ErrorGuardar::AsesorNoVeLaMarca`]); pasa también las tareas pendientes al nuevo asesor y anota `cambiar_asesor`.
    /// Pedir el mismo asesor no cambia nada.
    fn cambiar_asesor(
        &self,
        autor: &Autor,
        empresa: EmpresaId,
        alcance: Alcance,
        marcas: &MarcasVisibles,
        oportunidad: OportunidadId,
        cambio: CambioDeAsesor,
    ) -> impl Future<Output = Result<Oportunidad, ErrorGuardar>> + Send;
}

/// Escribir tareas.
pub trait GuardarTarea: Send + Sync {
    /// Pone `hecha_en = ahora` si todavía no la tiene; repetirlo devuelve la misma hora y no anota nada. Si cambió, anota
    /// `hacer_tarea`.
    fn marcar_hecha(
        &self,
        autor: &Autor,
        empresa: EmpresaId,
        alcance: Alcance,
        marcas: &MarcasVisibles,
        tarea: TareaId,
        ahora: OffsetDateTime,
    ) -> impl Future<Output = Result<TareaHecha, ErrorGuardar>> + Send;
}

/// Escribir interacciones.
pub trait GuardarInteraccion: Send + Sync {
    /// Guarda la interacción; si es de una persona del equipo y la oportunidad no tenía `atendido_en`, lo pone a `ahora`
    /// (solo la primera vez, aunque lleguen dos a la vez). Anota `registrar` y, si marcó la atención, `atender`.
    fn registrar(
        &self,
        autor: &Autor,
        empresa: EmpresaId,
        alcance: Alcance,
        marcas: &MarcasVisibles,
        nueva: &NuevaInteraccion,
        ahora: OffsetDateTime,
    ) -> impl Future<Output = Result<InteraccionGuardada, ErrorGuardar>> + Send;
}
