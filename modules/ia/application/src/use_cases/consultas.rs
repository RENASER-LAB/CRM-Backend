//! Las consultas de la cola de IA: mirar un trabajo. Delegan en el puerto de lectura, que corre con la seguridad por fila de
//! la empresa, así que un trabajo de otra empresa no aparece. Implementan `ia_api::ConsultaTrabajosIa`, que es lo que ve
//! `publicaciones`. No usan puertos ni tipos de escritura (CQRS ligero, `arquitectura.md` §8).

use crate::ports::outbound::LeerTrabajos;
use ia_api::{ConsultaTrabajosIa, TrabajoId, VistaTrabajo};
use kernel::{EmpresaId, ErrorAlmacen};

/// Las consultas de trabajos sobre su puerto de lectura (DIP).
pub struct ServicioConsultasTrabajos<L> {
    lectura: L,
}

impl<L: LeerTrabajos> ServicioConsultasTrabajos<L> {
    /// Arma el servicio con el adaptador de lectura de `ia-outbound`.
    pub fn nuevo(lectura: L) -> Self {
        Self { lectura }
    }
}

impl<L: LeerTrabajos> ConsultaTrabajosIa for ServicioConsultasTrabajos<L> {
    /// El trabajo con [`LeerTrabajos::ver`]; el de otra empresa es `None`.
    async fn ver(
        &self,
        empresa: EmpresaId,
        trabajo: TrabajoId,
    ) -> Result<Option<VistaTrabajo>, ErrorAlmacen> {
        self.lectura.ver(empresa, trabajo).await
    }
}
