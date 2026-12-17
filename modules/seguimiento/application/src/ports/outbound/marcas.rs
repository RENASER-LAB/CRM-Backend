//! Puerto de salida hacia el módulo de usuarios, sin depender de él (DIP y ARCH-04): qué marcas de la empresa ve una persona
//! (spec 019 y 028, ABAC). Lo implementa un adaptador sobre `usuarios-api`; lo usan las consultas y los comandos para ocultar
//! (404) las oportunidades de una marca que la persona no ve.

use kernel::{EmpresaId, ErrorAlmacen, MarcasVisibles, UsuarioId};
use std::future::Future;

/// Saber qué marcas de una empresa ve una persona.
pub trait LeerMarcasVisibles: Send + Sync {
    /// Las marcas que ve esa persona: todas, o solo las que le asignaron y siguen activas. Quien no es de la empresa no ve ninguna.
    fn marcas_visibles(
        &self,
        empresa: EmpresaId,
        usuario: UsuarioId,
    ) -> impl Future<Output = Result<MarcasVisibles, ErrorAlmacen>> + Send;
}
