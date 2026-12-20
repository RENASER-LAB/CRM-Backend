//! La hora, los ids nuevos, la auditoría y lo que Studios necesita saber de otros módulos (ARCH-05). Los implementan `apps/api`
//! y `studios-outbound`; los usan los casos de uso y el procesador. Las pruebas, con dobles fijos.

use kernel::{EmpresaId, ErrorAlmacen, MarcaId, MarcasVisibles, UsuarioId};
use std::future::Future;
use time::OffsetDateTime;
use uuid::Uuid;

/// La hora actual.
pub trait Reloj: Send + Sync {
    /// Ahora, en UTC.
    fn ahora(&self) -> OffsetDateTime;
}

/// Ids nuevos (todo id es UUID v7).
pub trait NuevoId: Send + Sync {
    /// Un id que no se ha usado.
    fn nuevo(&self) -> Uuid;
}

/// Quién actúa en la auditoría: una persona del equipo o el sistema (el trabajador).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActorAuditoria {
    Equipo,
    Sistema,
}

impl ActorAuditoria {
    /// Texto tal como se guarda en `auditoria.actor_tipo`.
    pub const fn como_texto(self) -> &'static str {
        match self {
            Self::Equipo => "equipo",
            Self::Sistema => "sistema",
        }
    }
}

/// Lo que el caso de uso sabe del evento; el repositorio lo guarda en la MISMA transacción que el cambio (041-R14).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DatosAuditoria {
    pub actor: ActorAuditoria,
    pub usuario: Option<Uuid>,
    /// `pedir_produccion`, `cancelar_produccion`, `aprobar_produccion`, `devolver_produccion`…
    pub accion: &'static str,
}

/// La marca como la necesita Studios: si existe y está activa.
pub trait LeerMarca: Send + Sync {
    /// `Some(true)` activa, `Some(false)` archivada, `None` si no existe en esa empresa.
    fn marca_activa(
        &self,
        empresa: EmpresaId,
        marca: MarcaId,
    ) -> impl Future<Output = Result<Option<bool>, ErrorAlmacen>> + Send;
}

/// Saber si una empresa está activa.
pub trait EstadoDeEmpresa: Send + Sync {
    /// `Some(true)` activa, `Some(false)` suspendida, `None` si no existe.
    fn esta_activa(
        &self,
        empresa: EmpresaId,
    ) -> impl Future<Output = Result<Option<bool>, ErrorAlmacen>> + Send;
}

/// Qué marcas de una empresa ve una persona (spec 019).
pub trait LeerMarcasVisibles: Send + Sync {
    /// Todas las marcas, o solo las asignadas y activas. Quien no es de la empresa no ve ninguna.
    fn marcas_visibles(
        &self,
        empresa: EmpresaId,
        usuario: UsuarioId,
    ) -> impl Future<Output = Result<MarcasVisibles, ErrorAlmacen>> + Send;
}
