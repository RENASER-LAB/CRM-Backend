//! Puerto de salida de los comandos: la plantilla de WhatsApp de cada recordatorio. `recordatorios.plantilla_id` es opcional
//! (aclarado 18 de la spec 020: el evento se crea igual y la vista dice que falta) y las plantillas son del módulo de
//! conversaciones; eventos solo pregunta cuál toca, nunca las crea.

use eventos_domain::MomentoRecordatorio;
use kernel::{EmpresaId, ErrorAlmacen, PlantillaId};
use std::future::Future;

/// Qué plantilla aprobada usa cada momento de recordatorio en una empresa.
pub trait ResolverPlantillas: Send + Sync {
    /// La plantilla del momento, o `None` si la empresa aún no tiene una para él (el recordatorio se guarda sin plantilla).
    fn de_momento(
        &self,
        empresa: EmpresaId,
        momento: MomentoRecordatorio,
    ) -> impl Future<Output = Result<Option<PlantillaId>, ErrorAlmacen>> + Send;
}
