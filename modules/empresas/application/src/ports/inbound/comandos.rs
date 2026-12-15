//! Puerto de entrada de los comandos: lo que cambia empresas. Usa datos simples, no tipos del dominio (ARCH-03): el caso
//! de uso los valida.

use crate::use_cases::ErrorEmpresas;
use crate::vista::EmpresaVista;
use kernel::{Actor, EmpresaId, Version};
use std::future::Future;

/// Datos para crear una empresa, tal como llegan.
#[derive(Debug, Clone)]
pub struct CrearEmpresa {
    pub nombre: String,
    pub slug: String,
    pub ruc: Option<String>,
    pub zona_horaria: Option<String>,
}

/// Datos para editar una empresa. `ruc: Some(None)` quita el RUC.
#[derive(Debug, Clone)]
pub struct EditarEmpresa {
    pub version: Version,
    pub nombre: Option<String>,
    pub ruc: Option<Option<String>>,
    pub zona_horaria: Option<String>,
}

/// Todo lo que cambia empresas, siempre en nombre de un [`Actor`] cuyo permiso decide el caso de uso (ARCH-02). Lo
/// implementa [`crate::ServicioComandosEmpresas`] y lo llaman los `POST` y `PATCH` del adaptador HTTP.
pub trait ComandosEmpresas: Send + Sync {
    fn crear(
        &self,
        actor: &Actor,
        datos: CrearEmpresa,
    ) -> impl Future<Output = Result<EmpresaVista, ErrorEmpresas>> + Send;
    fn editar(
        &self,
        actor: &Actor,
        id: EmpresaId,
        datos: EditarEmpresa,
    ) -> impl Future<Output = Result<EmpresaVista, ErrorEmpresas>> + Send;
    fn suspender(
        &self,
        actor: &Actor,
        id: EmpresaId,
    ) -> impl Future<Output = Result<EmpresaVista, ErrorEmpresas>> + Send;
    fn activar(
        &self,
        actor: &Actor,
        id: EmpresaId,
    ) -> impl Future<Output = Result<EmpresaVista, ErrorEmpresas>> + Send;
}
