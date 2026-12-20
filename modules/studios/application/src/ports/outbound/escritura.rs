//! Puertos de escritura de Studios: producciones, materiales, transcripciones, planes y perfil de marca. Cada operación que
//! cambia algo recibe sus [`DatosAuditoria`] y el repositorio los guarda en la misma transacción (041-R14). Los implementa
//! `studios-outbound`; los usan los casos de comandos y el procesador. Las consultas NO los usan (arquitectura §8).

use super::entorno::DatosAuditoria;
use kernel::{EmpresaId, ErrorAlmacen, MarcaId};
use std::future::Future;
use studios_domain::{Corte, Material, Palabra, PerfilMarca, Produccion};
use time::OffsetDateTime;
use uuid::Uuid;

/// Resultado de crear una producción: el id y si es nueva o ya existía con esa clave.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Creada {
    pub id: Uuid,
    pub nueva: bool,
}

/// Una decisión de revisión que se guarda con el cambio de estado.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NuevaRevision {
    pub revisor: Uuid,
    /// `aprobada` o `devuelta`.
    pub decision: &'static str,
    pub nota: Option<String>,
    pub decidida_en: OffsetDateTime,
}

/// Resultado de cambiar una producción con control de versión.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cambio {
    Hecho,
    /// Otra persona la cambió antes: la versión ya no es la leída.
    Conflicto,
}

/// Guardar y cambiar producciones (lado de los comandos).
pub trait EscribirProducciones: Send + Sync {
    /// Crea la producción con sus materiales y su auditoría. Idempotente: la misma clave en la misma empresa devuelve la
    /// producción que ya existía (`nueva = false`) y no crea otra.
    fn crear(
        &self,
        produccion: &Produccion,
        auditoria: &DatosAuditoria,
    ) -> impl Future<Output = Result<Creada, ErrorAlmacen>> + Send;

    /// Guarda el nuevo estado de una producción (cancelar, aprobar, devolver) si la versión en la base sigue siendo
    /// `version_leida`; con la revisión, si la hay, y la auditoría en la misma transacción.
    fn cambiar(
        &self,
        produccion: &Produccion,
        version_leida: i32,
        revision: Option<&NuevaRevision>,
        auditoria: &DatosAuditoria,
    ) -> impl Future<Output = Result<Cambio, ErrorAlmacen>> + Send;
}

/// Buscar una producción para cambiarla (lado de los comandos: devuelve la entidad del dominio).
pub trait BuscarProduccion: Send + Sync {
    /// La producción de esa empresa, o `None` (la de otra empresa tampoco se ve).
    fn buscar(
        &self,
        empresa: EmpresaId,
        id: Uuid,
    ) -> impl Future<Output = Result<Option<Produccion>, ErrorAlmacen>> + Send;
}

/// Resultado de registrar un material: nuevo, o el que ya existía con la misma huella en la empresa (041-R4).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Registrado {
    Nuevo,
    YaExistia(Uuid),
}

/// Registrar y buscar materiales (lado de los comandos y del trabajador).
pub trait Materiales: Send + Sync {
    /// Guarda el material con su auditoría; la misma huella en la empresa no se registra dos veces.
    fn registrar(
        &self,
        material: &Material,
        auditoria: &DatosAuditoria,
    ) -> impl Future<Output = Result<Registrado, ErrorAlmacen>> + Send;

    /// Los materiales pedidos que existen en la empresa (los de otra empresa o marca no aparecen), con su permiso.
    fn por_ids(
        &self,
        empresa: EmpresaId,
        ids: &[Uuid],
    ) -> impl Future<Output = Result<Vec<Material>, ErrorAlmacen>> + Send;
}

/// La transcripción de un material: se guarda una sola vez (041-R6).
pub trait Transcripciones: Send + Sync {
    /// Las palabras ya guardadas del material, o `None` si nunca se transcribió.
    fn de_material(
        &self,
        empresa: EmpresaId,
        material: Uuid,
    ) -> impl Future<Output = Result<Option<Vec<Palabra>>, ErrorAlmacen>> + Send;

    /// Guarda las palabras si no había una transcripción; si ya la había, no la cambia.
    fn guardar(
        &self,
        empresa: EmpresaId,
        material: Uuid,
        palabras: &[Palabra],
    ) -> impl Future<Output = Result<(), ErrorAlmacen>> + Send;
}

/// Un intento de plan, para guardar y poder retomarlo o auditarlo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlanGuardado {
    pub titulo: String,
    pub cortes: Vec<Corte>,
    pub con_subtitulos: bool,
    /// `plan_invalido`, `plan_aprobado`, `control_fallido` o `control_ok`.
    pub resultado: &'static str,
    /// Los motivos de un plan o de un control que no pasó; vacío si pasó.
    pub problemas: Vec<String>,
}

/// El historial de planes de una producción (una fila por plan y por control).
pub trait Planes: Send + Sync {
    /// Agrega una fila y devuelve su número (1, 2, 3…, creciente por producción).
    fn guardar(
        &self,
        empresa: EmpresaId,
        produccion: Uuid,
        plan: &PlanGuardado,
    ) -> impl Future<Output = Result<u16, ErrorAlmacen>> + Send;

    /// La última fila con su número, para retomar en montar o controlar tras un reinicio.
    fn ultimo(
        &self,
        empresa: EmpresaId,
        produccion: Uuid,
    ) -> impl Future<Output = Result<Option<(u16, PlanGuardado)>, ErrorAlmacen>> + Send;
}

/// El perfil de marca tal como se guarda: con su versión para no pisar a otra persona.
pub trait GuardarPerfil: Send + Sync {
    /// Crea (versión 0 → 1) o cambia el perfil si la versión leída sigue vigente; `Conflicto` si no.
    fn guardar(
        &self,
        empresa: EmpresaId,
        marca: MarcaId,
        perfil: &PerfilMarca,
        version_leida: i32,
        auditoria: &DatosAuditoria,
    ) -> impl Future<Output = Result<Cambio, ErrorAlmacen>> + Send;

    /// El perfil guardado con su versión (0 si no existe), para armar el encargo del agente.
    fn leer(
        &self,
        empresa: EmpresaId,
        marca: MarcaId,
    ) -> impl Future<Output = Result<(PerfilMarca, i32), ErrorAlmacen>> + Send;
}
