//! Puertos de salida de los comandos: escribir empresas y cargar la entidad para decidir sobre ella.

use empresas_domain::{CambiosEmpresa, Empresa, EstadoEmpresa, NuevaEmpresa};
use kernel::{EmpresaId, ErrorAlmacen, Version};
use std::future::Future;

/// Por qué no se pudo guardar.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ErrorGuardar {
    #[error("el slug ya está en uso")]
    SlugRepetido,
    #[error("el RUC ya está en uso")]
    RucRepetido,
    #[error("la zona horaria no existe")]
    ZonaHorariaDesconocida,
    #[error("la empresa no existe")]
    NoExiste,
    #[error("la empresa cambió desde que se leyó")]
    ConflictoVersion,
    #[error(transparent)]
    Almacen(#[from] ErrorAlmacen),
}

/// Escribir empresas.
pub trait GuardarEmpresa: Send + Sync {
    /// Guarda una empresa nueva y la devuelve con su id, versión y fecha.
    fn crear(&self, nueva: &NuevaEmpresa) -> impl Future<Output = Result<Empresa, ErrorGuardar>> + Send;
    /// Aplica los cambios solo si la versión coincide; si no, [`ErrorGuardar::ConflictoVersion`].
    fn editar(
        &self,
        id: EmpresaId,
        cambios: &CambiosEmpresa,
        version: Version,
    ) -> impl Future<Output = Result<Empresa, ErrorGuardar>> + Send;
    /// Lleva la empresa a ese estado y sube la versión. Si ya está en él, la devuelve como está, sin cambiarla ni subir
    /// la versión: repetirlo es seguro. [`ErrorGuardar::NoExiste`] si no existe.
    fn cambiar_estado(
        &self,
        id: EmpresaId,
        estado: EstadoEmpresa,
    ) -> impl Future<Output = Result<Empresa, ErrorGuardar>> + Send;
}

/// Cargar la entidad de una empresa. Es del lado de los comandos: la usan para decidir el permiso de quien no es
/// admin-plataforma y el motivo de un rechazo; quien solo quiere mostrarla usa [`crate::ports::outbound::LeerEmpresas`].
pub trait CargarEmpresa: Send + Sync {
    fn por_id(&self, id: EmpresaId) -> impl Future<Output = Result<Option<Empresa>, ErrorAlmacen>> + Send;
}
