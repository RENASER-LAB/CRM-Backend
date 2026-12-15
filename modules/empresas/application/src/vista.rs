//! Lo que el módulo devuelve hacia afuera: datos simples, independientes del dominio (ARCH-03).

use empresas_domain::Empresa;
use kernel::{EmpresaId, Version};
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

impl From<&Empresa> for EmpresaVista {
    /// Copia los datos de la empresa a texto plano.
    fn from(e: &Empresa) -> Self {
        Self {
            id: e.id(),
            nombre: e.nombre().como_texto().to_owned(),
            slug: e.slug().como_texto().to_owned(),
            ruc: e.ruc().map(|r| r.como_texto().to_owned()),
            zona_horaria: e.zona_horaria().como_texto().to_owned(),
            estado: e.estado().como_texto(),
            version: e.version(),
            creado_en: e.creado_en(),
        }
    }
}
