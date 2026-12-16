//! Lo que entra y sale por HTTP, separado de los tipos del caso de uso (ARCH-03). Los nombres de los campos JSON son
//! el contrato con el frontend.

use empresas_application::{CrearEmpresa, EditarEmpresa, EmpresaVista, FiltroEmpresas};
use kernel::{EmpresaId, Limite, Pagina, Version};
use serde::{Deserialize, Deserializer, Serialize};
use time::OffsetDateTime;
use uuid::Uuid;

/// Cuerpo de `POST /v1/empresas`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CrearDto {
    nombre: String,
    slug: String,
    ruc: Option<String>,
    zona_horaria: Option<String>,
}

impl From<CrearDto> for CrearEmpresa {
    fn from(d: CrearDto) -> Self {
        Self {
            nombre: d.nombre,
            slug: d.slug,
            ruc: d.ruc,
            zona_horaria: d.zona_horaria,
        }
    }
}

/// Cuerpo de `PATCH /v1/empresas/{id}`. `"ruc": null` quita el RUC; no mandarlo lo deja igual.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EditarDto {
    version: i32,
    nombre: Option<String>,
    #[serde(default, deserialize_with = "presente")]
    ruc: Option<Option<String>>,
    zona_horaria: Option<String>,
}

/// Distingue «vino `null`» (`Some(None)`) de «no vino» (`None`, por `#[serde(default)]`).
pub(crate) fn presente<'de, D: Deserializer<'de>, T: Deserialize<'de>>(
    d: D,
) -> Result<Option<Option<T>>, D::Error> {
    Option::<T>::deserialize(d).map(Some)
}

impl From<EditarDto> for EditarEmpresa {
    fn from(d: EditarDto) -> Self {
        Self {
            version: Version(d.version),
            nombre: d.nombre,
            ruc: d.ruc,
            zona_horaria: d.zona_horaria,
        }
    }
}

/// Parámetros de `GET /v1/empresas`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FiltroDto {
    estado: Option<String>,
    despues: Option<Uuid>,
    limite: Option<u16>,
}

impl From<FiltroDto> for FiltroEmpresas {
    fn from(f: FiltroDto) -> Self {
        Self {
            estado: f.estado,
            despues: f.despues.map(EmpresaId::desde),
            limite: Limite::desde(f.limite),
        }
    }
}

/// Una empresa en la respuesta.
#[derive(Serialize)]
pub struct EmpresaDto {
    id: Uuid,
    nombre: String,
    slug: String,
    ruc: Option<String>,
    zona_horaria: String,
    estado: &'static str,
    version: i32,
    #[serde(with = "time::serde::rfc3339")]
    creado_en: OffsetDateTime,
}

impl From<EmpresaVista> for EmpresaDto {
    fn from(v: EmpresaVista) -> Self {
        Self {
            id: v.id.valor(),
            nombre: v.nombre,
            slug: v.slug,
            ruc: v.ruc,
            zona_horaria: v.zona_horaria,
            estado: v.estado,
            version: v.version.0,
            creado_en: v.creado_en,
        }
    }
}

/// Una página de empresas y el cursor de la siguiente.
#[derive(Serialize)]
pub struct PaginaDto {
    datos: Vec<EmpresaDto>,
    siguiente: Option<Uuid>,
}

impl From<Pagina<EmpresaVista, EmpresaId>> for PaginaDto {
    fn from(p: Pagina<EmpresaVista, EmpresaId>) -> Self {
        Self {
            datos: p.datos.into_iter().map(Into::into).collect(),
            siguiente: p.siguiente.map(EmpresaId::valor),
        }
    }
}
