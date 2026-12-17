//! Puertos de salida de lo que el arnés necesita saber de otros módulos para decidir: la marca (su hashtag, su clave de
//! plantilla y si está activa), qué marcas ve una persona (spec 019) y si la empresa está activa. Los implementa `publicaciones-outbound` con las API públicas
//! de empresas; los usan `pedir_publicacion` (permiso y marca) y `producir` (hashtag y plantilla de `render`).

use kernel::{EmpresaId, ErrorAlmacen, MarcaId, MarcasVisibles, UsuarioId};
use std::future::Future;

/// La marca tal como la necesita el arnés.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MarcaDeTrabajo {
    pub id: MarcaId,
    pub nombre: String,
    pub nombre_corto: String,
    /// `#rrggbb` en minúsculas.
    pub color: String,
    /// El hashtag propio de la marca con su `#`: va primero en sus publicaciones.
    pub hashtag: Option<String>,
    /// La clave de la marca en `render`; sin ella, la marca va solo con imagen de IA.
    pub plantilla_render: Option<String>,
    pub activa: bool,
}

/// Leer una marca de una empresa.
pub trait LeerMarca: Send + Sync {
    /// La marca (activa o archivada), o `None` si no existe en esa empresa (la de otra empresa tampoco se ve).
    fn marca(
        &self,
        empresa: EmpresaId,
        id: MarcaId,
    ) -> impl Future<Output = Result<Option<MarcaDeTrabajo>, ErrorAlmacen>> + Send;
}

/// Saber si una empresa está activa (el permiso de pedir publicaciones lo exige).
pub trait EstadoDeEmpresa: Send + Sync {
    /// `Some(true)` activa, `Some(false)` suspendida, `None` si no existe.
    fn esta_activa(
        &self,
        empresa: EmpresaId,
    ) -> impl Future<Output = Result<Option<bool>, ErrorAlmacen>> + Send;
}

/// Saber qué marcas de una empresa ve una persona (spec 019, ABAC). Lo implementa un adaptador con la API de usuarios.
pub trait LeerMarcasVisibles: Send + Sync {
    /// Las marcas que ve esa persona: todas, o solo las que le asignaron. Quien no es de la empresa no ve ninguna.
    fn marcas_visibles(
        &self,
        empresa: EmpresaId,
        usuario: UsuarioId,
    ) -> impl Future<Output = Result<MarcasVisibles, ErrorAlmacen>> + Send;
}
