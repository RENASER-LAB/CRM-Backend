//! Puerto de entrada de los comandos: lo que cambia oportunidades, tareas e interacciones. Datos simples; el caso de uso los
//! valida con el dominio (ARCH-03).

use crate::use_cases::ErrorSeguimiento;
use crate::vista::{InteraccionVista, OportunidadCreadaVista, OportunidadVista, TareaHechaVista};
use kernel::{Actor, EmpresaId, MarcaId, OportunidadId, TareaId, UsuarioId, Version};
use std::future::Future;

/// Abrir una oportunidad para la persona de ese teléfono en una marca.
#[derive(Debug, Clone)]
pub struct CrearOportunidad {
    pub telefono: String,
    pub marca_id: MarcaId,
    /// De dónde llegó (`landing`, `formulario_meta`, `clic_whatsapp`, `whatsapp` o `importacion`); si se dice, se guarda su lead.
    pub origen: Option<String>,
    /// Quién la atiende; si no se dice, la persona que la crea.
    pub asesor_id: Option<UsuarioId>,
}

/// Pasar una oportunidad a otra etapa; exige la versión que se leyó.
#[derive(Debug, Clone)]
pub struct MoverDeEtapa {
    pub version: Version,
    pub etapa: String,
    /// Obligatorio solo para `perdido`.
    pub motivo_perdida: Option<String>,
}

/// Cambiar quién atiende una oportunidad (o dejarla sin asesor); exige la versión que se leyó.
#[derive(Debug, Clone)]
pub struct CambiarAsesor {
    pub version: Version,
    pub asesor_id: Option<UsuarioId>,
}

/// Anotar una llamada, una nota o un correo en una oportunidad.
#[derive(Debug, Clone)]
pub struct RegistrarInteraccion {
    pub oportunidad_id: OportunidadId,
    pub tipo: String,
    pub texto: String,
}

/// Todo lo que cambia el seguimiento de una empresa, siempre en nombre de un [`Actor`] cuyo permiso decide el caso de uso
/// (ARCH-02). Lo implementa [`crate::ServicioComandosSeguimiento`] y lo llaman los `POST` y `PATCH` del adaptador HTTP.
pub trait ComandosSeguimiento: Send + Sync {
    /// Abre una oportunidad para un contacto en una marca (018-R1, R19): busca o crea el contacto y arma la cadencia.
    fn crear(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        datos: CrearOportunidad,
    ) -> impl Future<Output = Result<OportunidadCreadaVista, ErrorSeguimiento>> + Send;
    /// Pasa la oportunidad a otra etapa si la versión coincide; cerrar cancela sus tareas y reabrir arma la cadencia (018-R20).
    fn mover_de_etapa(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        oportunidad: OportunidadId,
        datos: MoverDeEtapa,
    ) -> impl Future<Output = Result<OportunidadVista, ErrorSeguimiento>> + Send;
    /// Cambia el asesor si la versión coincide; sus tareas pendientes pasan al nuevo asesor.
    fn cambiar_asesor(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        oportunidad: OportunidadId,
        datos: CambiarAsesor,
    ) -> impl Future<Output = Result<OportunidadVista, ErrorSeguimiento>> + Send;
    /// Marca una tarea pendiente como hecha; una cancelada ya no se puede marcar.
    fn marcar_tarea_hecha(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        tarea: TareaId,
    ) -> impl Future<Output = Result<TareaHechaVista, ErrorSeguimiento>> + Send;
    /// Anota una llamada, nota o correo en la oportunidad; solo las de atención marcan `atendido_en`.
    fn registrar_interaccion(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        datos: RegistrarInteraccion,
    ) -> impl Future<Output = Result<InteraccionVista, ErrorSeguimiento>> + Send;
}
