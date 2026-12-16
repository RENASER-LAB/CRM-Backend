//! Lo que el módulo devuelve hacia afuera: datos simples, independientes del dominio (ARCH-03). Las consultas la arman
//! directo desde la base; los comandos, desde la entidad (`From<&Empresa>` vive en `use_cases/comandos.rs`).

use empresas_domain::EstadoEmpresa;
use kernel::{EmpresaId, MarcaId, Version};
use time::OffsetDateTime;

/// Una empresa lista para mostrar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EmpresaVista {
    pub id: EmpresaId,
    pub nombre: String,
    pub slug: String,
    pub ruc: Option<String>,
    pub zona_horaria: String,
    pub estado: &'static str,
    pub version: Version,
    pub creado_en: OffsetDateTime,
}

impl EmpresaVista {
    /// ¿Está activa? Compara su estado con el texto de [`EstadoEmpresa::Activa`]; la usan `ver` y `estado` para decidir
    /// el permiso sin volver a armar la entidad.
    pub fn activa(&self) -> bool {
        self.estado == EstadoEmpresa::Activa.como_texto()
    }
}

/// Una marca lista para mostrar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MarcaVista {
    pub id: MarcaId,
    pub empresa: EmpresaId,
    pub nombre: String,
    pub nombre_corto: String,
    pub color: String,
    /// El hashtag propio de la marca con su `#`, si tiene.
    pub hashtag: Option<String>,
    /// La clave con la que `render` identifica la marca, si usa plantillas.
    pub plantilla_render: Option<String>,
    pub estado: &'static str,
    pub version: Version,
    pub creado_en: OffsetDateTime,
}
