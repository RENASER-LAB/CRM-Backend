//! Lo que el módulo devuelve hacia afuera: datos simples, independientes del dominio (ARCH-03). Las consultas las arman
//! directo desde la base; los comandos, desde la entidad (los `From` viven en `use_cases/comandos.rs`).

use kernel::{Permiso, RolId, UsuarioId, Version};
use time::OffsetDateTime;
use usuarios_domain::es_rol_protegido;

/// Un rol listo para mostrar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RolVista {
    pub id: RolId,
    pub nombre: String,
    pub es_sistema: bool,
}

/// Un permiso del catálogo, listo para mostrar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PermisoVista {
    pub codigo: &'static str,
    pub descripcion: &'static str,
}

impl From<Permiso> for PermisoVista {
    /// Copia el código y la descripción del catálogo de `kernel`.
    fn from(p: Permiso) -> Self {
        Self {
            codigo: p.codigo(),
            descripcion: p.descripcion(),
        }
    }
}

/// Un rol con sus permisos y la versión para editarlos. `editable` es falso para el rol protegido (el Administrador).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PermisosRolVista {
    pub rol: RolVista,
    pub version: Version,
    pub permisos: Vec<Permiso>,
    pub editable: bool,
}

impl PermisosRolVista {
    /// Arma la vista y decide `editable` con [`es_rol_protegido`]: la usan los comandos (desde la entidad) y la lectura
    /// del adaptador, para que las dos respondan lo mismo.
    pub fn nueva(rol: RolVista, version: Version, permisos: Vec<Permiso>) -> Self {
        let editable = !es_rol_protegido(&rol.nombre);
        Self {
            rol,
            version,
            permisos,
            editable,
        }
    }
}

/// Una persona dentro de una empresa, lista para mostrar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MiembroVista {
    pub usuario_id: UsuarioId,
    pub correo: String,
    pub nombre: String,
    pub rol: RolVista,
    pub estado: &'static str,
    pub version: Version,
    pub creado_en: OffsetDateTime,
}
