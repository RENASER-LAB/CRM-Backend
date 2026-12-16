//! Puerto de entrada de los comandos de marcas: lo que cambia las marcas de una empresa. Usa datos simples, no tipos del
//! dominio (ARCH-03): el caso de uso los valida.

use crate::use_cases::ErrorEmpresas;
use crate::vista::MarcaVista;
use kernel::{Actor, EmpresaId, MarcaId, Version};
use std::future::Future;

/// Datos para crear una marca, tal como llegan.
#[derive(Debug, Clone)]
pub struct CrearMarca {
    pub nombre: String,
    pub nombre_corto: String,
    pub color: String,
    pub hashtag: Option<String>,
    pub plantilla_render: Option<String>,
}

/// Datos para editar una marca; lo que no llega se deja igual.
#[derive(Debug, Clone)]
pub struct EditarMarca {
    pub version: Version,
    pub nombre: Option<String>,
    pub nombre_corto: Option<String>,
    pub color: Option<String>,
    /// `Some(None)` quita el hashtag (el `null` de la API).
    pub hashtag: Option<Option<String>>,
    /// `Some(None)` quita la plantilla de `render` (el `null` de la API).
    pub plantilla_render: Option<Option<String>>,
}

/// Todo lo que cambia marcas, siempre en nombre de un [`Actor`] cuyo permiso decide el caso de uso (ARCH-02). Lo
/// implementa [`crate::ServicioComandosMarcas`] y lo llaman los `POST` y `PATCH` del adaptador HTTP.
pub trait ComandosMarcas: Send + Sync {
    fn crear(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        datos: CrearMarca,
    ) -> impl Future<Output = Result<MarcaVista, ErrorEmpresas>> + Send;
    fn editar(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        id: MarcaId,
        datos: EditarMarca,
    ) -> impl Future<Output = Result<MarcaVista, ErrorEmpresas>> + Send;
    fn archivar(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        id: MarcaId,
    ) -> impl Future<Output = Result<MarcaVista, ErrorEmpresas>> + Send;
    fn activar(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        id: MarcaId,
    ) -> impl Future<Output = Result<MarcaVista, ErrorEmpresas>> + Send;
}
