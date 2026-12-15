//! Lo que el módulo devuelve hacia afuera: datos simples, independientes del dominio (ARCH-03).

use kernel::{RolId, UsuarioId, Version};
use time::OffsetDateTime;
use usuarios_domain::{Miembro, Rol};

/// Un rol listo para mostrar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RolVista {
    pub id: RolId,
    pub nombre: String,
    pub es_sistema: bool,
}

impl From<&Rol> for RolVista {
    fn from(r: &Rol) -> Self {
        Self {
            id: r.id,
            nombre: r.nombre.clone(),
            es_sistema: r.es_sistema,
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

impl From<&Miembro> for MiembroVista {
    fn from(m: &Miembro) -> Self {
        Self {
            usuario_id: m.usuario_id,
            correo: m.correo.como_texto().to_owned(),
            nombre: m.nombre.como_texto().to_owned(),
            rol: RolVista::from(&m.rol),
            estado: m.estado.como_texto(),
            version: m.version,
            creado_en: m.creado_en,
        }
    }
}
