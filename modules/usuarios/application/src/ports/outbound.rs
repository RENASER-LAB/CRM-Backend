//! Puertos de salida, partidos por intención (ISP). Los implementa `usuarios-outbound`; en las pruebas, un doble en
//! memoria con el mismo contrato (LSP).

use kernel::{EmpresaId, ErrorAlmacen, Limite, Membresia, RolId, UsuarioId, Version};
use std::future::Future;
use usuarios_domain::{EstadoMembresia, Miembro, NuevoMiembro, Rol};

/// Estado de una empresa visto desde usuarios. Lo trae un adaptador que le pregunta al módulo de empresas por su API.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EstadoEmpresa {
    Activa,
    Suspendida,
}

/// Preguntar por una empresa sin depender de su módulo (DIP).
pub trait ConsultaEmpresa: Send + Sync {
    fn estado(
        &self,
        empresa: EmpresaId,
    ) -> impl Future<Output = Result<Option<EstadoEmpresa>, ErrorAlmacen>> + Send;
}

/// Por qué no se pudo guardar.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ErrorGuardar {
    #[error("la persona ya está en la empresa")]
    YaEsMiembro,
    #[error("el rol no existe en la empresa")]
    RolNoExiste,
    #[error("la persona no está en la empresa")]
    NoExiste,
    #[error("la membresía cambió desde que se leyó")]
    ConflictoVersion,
    #[error(transparent)]
    Almacen(#[from] ErrorAlmacen),
}

/// Personas en todas sus empresas, para reconocer a quien inicia sesión.
pub trait PersonasGlobales: Send + Sync {
    fn persona_por_correo(
        &self,
        correo: &str,
    ) -> impl Future<Output = Result<Option<UsuarioId>, ErrorAlmacen>> + Send;
    fn membresias_de(
        &self,
        usuario: UsuarioId,
    ) -> impl Future<Output = Result<Vec<Membresia>, ErrorAlmacen>> + Send;
}

/// Los roles de una empresa.
pub trait RolesEmpresa: Send + Sync {
    /// Los roles de la empresa, ordenados por nombre. Si le falta alguno de los roles base, lo crea antes de
    /// devolverlos (en el mismo viaje a la base). Repetirlo no duplica nada.
    fn roles_de(&self, empresa: EmpresaId) -> impl Future<Output = Result<Vec<Rol>, ErrorAlmacen>> + Send;
}

/// Escribir membresías.
pub trait GuardarMiembro: Send + Sync {
    /// Suma la persona (la crea si su correo es nuevo; si existe, la reutiliza) con el rol dado.
    fn agregar(
        &self,
        empresa: EmpresaId,
        nuevo: &NuevoMiembro,
        rol: RolId,
    ) -> impl Future<Output = Result<Miembro, ErrorGuardar>> + Send;
    /// Cambia el rol solo si la versión coincide.
    fn cambiar_rol(
        &self,
        empresa: EmpresaId,
        usuario: UsuarioId,
        rol: RolId,
        version: Version,
    ) -> impl Future<Output = Result<Miembro, ErrorGuardar>> + Send;
    /// Lleva la membresía a ese estado y sube la versión. Si ya está en él, la devuelve como está, sin cambiarla ni
    /// subir la versión: repetirlo es seguro. [`ErrorGuardar::NoExiste`] si la persona no está en la empresa.
    fn cambiar_estado(
        &self,
        empresa: EmpresaId,
        usuario: UsuarioId,
        estado: EstadoMembresia,
    ) -> impl Future<Output = Result<Miembro, ErrorGuardar>> + Send;
}

/// Leer membresías.
pub trait BuscarMiembros: Send + Sync {
    fn miembro(
        &self,
        empresa: EmpresaId,
        usuario: UsuarioId,
    ) -> impl Future<Output = Result<Option<Miembro>, ErrorAlmacen>> + Send;
    /// Hasta `limite + 1` personas ordenadas por id, después de `despues`.
    fn listar_miembros(
        &self,
        empresa: EmpresaId,
        estado: Option<EstadoMembresia>,
        rol: Option<RolId>,
        despues: Option<UsuarioId>,
        limite: Limite,
    ) -> impl Future<Output = Result<Vec<Miembro>, ErrorAlmacen>> + Send;
}
