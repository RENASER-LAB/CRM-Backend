//! Puertos de salida de los dos lados: el estado de la empresa, las marcas que ve una persona y la hora.

use kernel::{EmpresaId, ErrorAlmacen, MarcasVisibles, UsuarioId};
use std::future::Future;
use time::OffsetDateTime;

/// Estado de una empresa visto desde eventos. Lo trae un adaptador que le pregunta al módulo de empresas por su API.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EstadoEmpresa {
    Activa,
    Suspendida,
}

/// Preguntar por una empresa sin depender de su módulo (DIP). Lo usan comandos y consultas.
pub trait ConsultaEmpresa: Send + Sync {
    /// Si la empresa está activa o suspendida, o `None` si no existe; los comandos exigen que esté activa.
    fn estado(
        &self,
        empresa: EmpresaId,
    ) -> impl Future<Output = Result<Option<EstadoEmpresa>, ErrorAlmacen>> + Send;
}

/// Qué marcas ve una persona (la regla de usuarios: sin marcas asignadas ve todas). Se usa solo si
/// `MarcasVisibles::de_actor` no basta (publicaciones hace igual). La marca de un evento es la de su producto.
pub trait LeerMarcasVisibles: Send + Sync {
    /// Las marcas de la persona en la empresa.
    fn marcas_visibles(
        &self,
        empresa: EmpresaId,
        usuario: UsuarioId,
    ) -> impl Future<Output = Result<MarcasVisibles, ErrorAlmacen>> + Send;
}

/// La hora actual. En producción es la del sistema; en las pruebas, una fija. El dominio no la lee (ARCH-05).
pub trait Reloj: Send + Sync {
    /// La hora de ahora; los casos de uso se la pasan al dominio como dato.
    fn ahora(&self) -> OffsetDateTime;
}
