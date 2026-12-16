//! Puerto de lectura de rutas (CQRS, `arquitectura.md` §8): devuelve vistas armadas por SQL directo, sin las entidades del
//! dominio. Lo implementa `LecturaIaPg` en `ia-outbound`.

use ia_api::{TrabajoId, VistaTrabajo};
use ia_domain::{ConexionId, EstadoConexion, Metodo, Orden, Proveedor, TareaIa};
use kernel::{EmpresaId, ErrorAlmacen, MarcaId};
use std::future::Future;
use time::OffsetDateTime;

/// La conexión de una ruta tal como está guardada.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConexionVista {
    pub id: ConexionId,
    pub proveedor: Proveedor,
    pub metodo: Metodo,
    pub estado: EstadoConexion,
    pub cupo_vuelve_en: Option<OffsetDateTime>,
    pub secreto_ref: Option<String>,
}

/// Una ruta con su conexión, tal como está guardada.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RutaVista {
    pub tarea: TareaIa,
    /// `None` = vale para toda la empresa.
    pub marca: Option<MarcaId>,
    pub orden: Orden,
    pub modelo: String,
    pub conexion: ConexionVista,
}

/// Leer las rutas de una tarea.
pub trait LeerRutas: Send + Sync {
    /// Las rutas de la empresa para `tarea` que valen para `marca` (las de esa marca) o para toda la empresa (sin marca),
    /// cada una con su conexión, en una sola consulta. Sin marca pedida, solo las de toda la empresa. No decide cuál usar:
    /// eso es de `ia_domain::elegir_ruta`.
    fn rutas(
        &self,
        empresa: EmpresaId,
        tarea: TareaIa,
        marca: Option<MarcaId>,
    ) -> impl Future<Output = Result<Vec<RutaVista>, ErrorAlmacen>> + Send;
}

/// Leer un trabajo de la cola como vista.
pub trait LeerTrabajos: Send + Sync {
    /// El trabajo de la empresa con su estado, la hora de vuelta si espera cupo y el motivo si falló; `None` si no existe o es
    /// de otra empresa. No devuelve la entrada ni el resultado.
    fn ver(
        &self,
        empresa: EmpresaId,
        trabajo: TrabajoId,
    ) -> impl Future<Output = Result<Option<VistaTrabajo>, ErrorAlmacen>> + Send;
}
