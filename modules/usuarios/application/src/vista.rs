//! Lo que el módulo devuelve hacia afuera: datos simples, independientes del dominio (ARCH-03). Las consultas las arman
//! directo desde la base; los comandos, desde la entidad (los `From` viven en `use_cases/comandos.rs`).

use kernel::{RolId, UsuarioId, Version};
use time::OffsetDateTime;

/// Un rol listo para mostrar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RolVista {
    pub id: RolId,
    pub nombre: String,
    pub es_sistema: bool,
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
