//! Puertos de salida de los comandos de marcas: escribirlas y cargar la entidad para decidir sobre ella.

use empresas_domain::{CambiosMarca, EstadoMarca, Marca, NuevaMarca};
use kernel::{Autor, EmpresaId, ErrorAlmacen, MarcaId, Version};
use std::future::Future;

/// Por qué no se pudo guardar una marca.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ErrorGuardarMarca {
    #[error("ya hay una marca con ese nombre en la empresa")]
    NombreRepetido,
    #[error("la empresa no existe")]
    EmpresaNoExiste,
    #[error("la marca no existe")]
    NoExiste,
    #[error("la marca cambió desde que se leyó")]
    ConflictoVersion,
    #[error(transparent)]
    Almacen(#[from] ErrorAlmacen),
}

/// Escribir marcas. Cada método recibe el [`Autor`] y deja su fila de auditoría en la MISMA transacción: o quedan los dos o ninguno. Todas
/// reciben la empresa: el almacén solo deja ver y escribir las de esa empresa.
pub trait GuardarMarca: Send + Sync {
    /// Guarda una marca nueva (activa, versión 1) y la devuelve con su id y fecha.
    fn crear(
        &self,
        autor: &Autor,
        empresa: EmpresaId,
        nueva: &NuevaMarca,
    ) -> impl Future<Output = Result<Marca, ErrorGuardarMarca>> + Send;
    /// Aplica los cambios solo si la versión coincide; si no, [`ErrorGuardarMarca::ConflictoVersion`].
    fn editar(
        &self,
        autor: &Autor,
        empresa: EmpresaId,
        id: MarcaId,
        cambios: &CambiosMarca,
        version: Version,
    ) -> impl Future<Output = Result<Marca, ErrorGuardarMarca>> + Send;
    /// Lleva la marca a ese estado y sube la versión. Si ya está en él, la devuelve como está, sin cambiarla ni subir la
    /// versión: repetirlo es seguro. [`ErrorGuardarMarca::NoExiste`] si no existe.
    fn cambiar_estado(
        &self,
        autor: &Autor,
        empresa: EmpresaId,
        id: MarcaId,
        estado: EstadoMarca,
    ) -> impl Future<Output = Result<Marca, ErrorGuardarMarca>> + Send;
}

/// Cargar la entidad de una marca. Es del lado de los comandos: la usan para decidir sobre ella; quien solo quiere
/// mostrarla usa [`crate::ports::outbound::LeerMarcas`].
pub trait CargarMarca: Send + Sync {
    fn por_id(
        &self,
        empresa: EmpresaId,
        id: MarcaId,
    ) -> impl Future<Output = Result<Option<Marca>, ErrorAlmacen>> + Send;
}
