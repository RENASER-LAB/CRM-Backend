//! Puerto de salida de los comandos: la plantilla de WhatsApp de cada recordatorio. `recordatorios.plantilla_id` es obligatorio
//! en el diseño y las plantillas son del módulo de conversaciones; eventos solo pregunta cuál toca, nunca las crea.

use eventos_domain::MomentoRecordatorio;
use kernel::{EmpresaId, ErrorAlmacen, PlantillaId};
use std::future::Future;

/// Qué plantilla aprobada usa cada momento de recordatorio en una empresa.
pub trait ResolverPlantillas: Send + Sync {
    /// La plantilla del momento, o `None` si la empresa aún no tiene una para él (entonces no se puede crear el evento).
    fn de_momento(
        &self,
        empresa: EmpresaId,
        momento: MomentoRecordatorio,
    ) -> impl Future<Output = Result<Option<PlantillaId>, ErrorAlmacen>> + Send;
}
