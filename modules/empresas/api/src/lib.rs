//! Lo único del módulo de empresas que otros módulos pueden usar (ARCH-04 y sección 3 de `arquitectura.md`).

use kernel::{EmpresaId, ErrorAlmacen, Limite, MarcaId};
use std::future::Future;

/// Estado de una empresa tal como lo ven los otros módulos.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EstadoEmpresaPublico {
    Activa,
    Suspendida,
}

/// Consulta que otros módulos hacen a empresas. La implementa el caso de uso de empresas y la conecta `apps/api`.
pub trait ConsultaEmpresas: Send + Sync {
    /// El estado de la empresa, o `None` si no existe.
    fn estado(
        &self,
        id: EmpresaId,
    ) -> impl Future<Output = Result<Option<EstadoEmpresaPublico>, ErrorAlmacen>> + Send;
    /// Hasta `limite` ids de empresas (activas y suspendidas), ordenados, de las que vienen después de `despues`. Sirve para
    /// recorrer todas las empresas por páginas, sin cargarlas de golpe: se pide la siguiente con el último id recibido y
    /// se termina cuando llegan menos de `limite`.
    fn ids(
        &self,
        despues: Option<EmpresaId>,
        limite: Limite,
    ) -> impl Future<Output = Result<Vec<EmpresaId>, ErrorAlmacen>> + Send;
    /// El nombre de la empresa, o `None` si no existe. Lo usan los avisos por correo para nombrarla.
    fn nombre(&self, id: EmpresaId) -> impl Future<Output = Result<Option<String>, ErrorAlmacen>> + Send;
    /// La zona horaria de la empresa (un nombre de la base de datos de zonas, como `America/Lima`), o `None` si la empresa no
    /// existe. Una empresa siempre tiene una (por defecto `America/Lima`). La usa seguimiento para decir cuándo empieza y
    /// termina «hoy».
    fn zona_horaria(
        &self,
        id: EmpresaId,
    ) -> impl Future<Output = Result<Option<String>, ErrorAlmacen>> + Send;
}

/// Estado de una marca tal como lo ven los otros módulos.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EstadoMarcaPublico {
    Activa,
    Archivada,
}

/// Una marca de una empresa tal como la ven los otros módulos: solo datos simples, sin su versión ni su fecha.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MarcaPublica {
    pub id: MarcaId,
    pub nombre: String,
    pub nombre_corto: String,
    /// `#rrggbb` en minúsculas.
    pub color: String,
    /// El hashtag propio de la marca con su `#` (`#EscuelaRenaser`), si tiene: va primero en sus publicaciones.
    pub hashtag: Option<String>,
    /// La clave con la que el servicio `render` identifica la marca (`escuela_renaser`); sin ella, la marca no usa
    /// plantillas y va solo con imagen de IA.
    pub plantilla_render: Option<String>,
    pub estado: EstadoMarcaPublico,
}

/// Consulta que otros módulos hacen a las marcas de una empresa (publicaciones, productos…). La implementa el caso de uso
/// de consultas de marcas y la conecta `apps/api`. Solo lee, sin comprobar permisos: quien la llama es otro módulo que ya
/// decidió el acceso de su actor. Una marca de otra empresa no aparece nunca: el almacén filtra por la empresa dada.
pub trait ConsultaMarcas: Send + Sync {
    /// La marca de esa empresa (activa o archivada), o `None` si no existe en ella.
    fn marca(
        &self,
        empresa: EmpresaId,
        id: MarcaId,
    ) -> impl Future<Output = Result<Option<MarcaPublica>, ErrorAlmacen>> + Send;
    /// Todas las marcas activas de la empresa, ordenadas por id. Las archivadas no salen.
    fn marcas_activas(
        &self,
        empresa: EmpresaId,
    ) -> impl Future<Output = Result<Vec<MarcaPublica>, ErrorAlmacen>> + Send;
}
