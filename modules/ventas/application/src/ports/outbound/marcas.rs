//! Puerto de salida: qué marcas ve una persona (ABAC, spec 019). Las rutas de ventas filtran por la marca del producto: quien no
//! ve esa marca no ve el producto, ni sus pedidos, pagos o reembolsos. Lo implementa un adaptador con la API de usuarios.

use kernel::{EmpresaId, ErrorAlmacen, MarcasVisibles, UsuarioId};
use std::future::Future;

/// Saber qué marcas de una empresa ve una persona.
pub trait LeerMarcasVisibles: Send + Sync {
    /// Las marcas que ve esa persona: todas, o solo las que le asignaron. Quien no es de la empresa no ve ninguna.
    fn marcas_visibles(
        &self,
        empresa: EmpresaId,
        usuario: UsuarioId,
    ) -> impl Future<Output = Result<MarcasVisibles, ErrorAlmacen>> + Send;
}
