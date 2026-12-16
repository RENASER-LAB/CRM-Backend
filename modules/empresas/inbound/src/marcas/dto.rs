//! Lo que entra y sale por HTTP en las rutas de marcas, separado de los tipos del caso de uso (ARCH-03). Los nombres de
//! los campos JSON son el contrato con el frontend.

use empresas_application::{CrearMarca, EditarMarca, FiltroMarcas, MarcaVista};
use kernel::{Limite, MarcaId, Pagina, Version};
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use uuid::Uuid;

/// Cuerpo de `POST /v1/empresas/{empresa_id}/marcas`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CrearMarcaDto {
    nombre: String,
    nombre_corto: String,
    color: String,
    hashtag: Option<String>,
    plantilla_render: Option<String>,
}

impl From<CrearMarcaDto> for CrearMarca {
    fn from(d: CrearMarcaDto) -> Self {
        Self {
            nombre: d.nombre,
            nombre_corto: d.nombre_corto,
            color: d.color,
            hashtag: d.hashtag,
            plantilla_render: d.plantilla_render,
        }
    }
}

/// Cuerpo de `PATCH …/marcas/{marca_id}`. Lo que no se manda se deja igual.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EditarMarcaDto {
    version: i32,
    nombre: Option<String>,
    nombre_corto: Option<String>,
    color: Option<String>,
    /// `"hashtag": null` lo quita; no mandarlo lo deja igual (como el RUC de la empresa).
    #[serde(default, deserialize_with = "crate::dto::presente")]
    hashtag: Option<Option<String>>,
    /// `"plantilla_render": null` la quita; no mandarla la deja igual. `""` es dato inválido (422).
    #[serde(default, deserialize_with = "crate::dto::presente")]
    plantilla_render: Option<Option<String>>,
}

impl From<EditarMarcaDto> for EditarMarca {
    fn from(d: EditarMarcaDto) -> Self {
        Self {
            version: Version(d.version),
            nombre: d.nombre,
            nombre_corto: d.nombre_corto,
            color: d.color,
            hashtag: d.hashtag,
            plantilla_render: d.plantilla_render,
        }
    }
}

/// Parámetros de `GET …/marcas`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FiltroMarcasDto {
    estado: Option<String>,
    despues: Option<Uuid>,
    limite: Option<u16>,
}

impl From<FiltroMarcasDto> for FiltroMarcas {
    fn from(f: FiltroMarcasDto) -> Self {
        Self {
            estado: f.estado,
            despues: f.despues.map(MarcaId::desde),
            limite: Limite::desde(f.limite),
        }
    }
}

/// Una marca en la respuesta.
#[derive(Serialize)]
pub struct MarcaDto {
    id: Uuid,
    nombre: String,
    nombre_corto: String,
    color: String,
    hashtag: Option<String>,
    plantilla_render: Option<String>,
    estado: &'static str,
    version: i32,
    #[serde(with = "time::serde::rfc3339")]
    creado_en: OffsetDateTime,
}

impl From<MarcaVista> for MarcaDto {
    fn from(v: MarcaVista) -> Self {
        Self {
            id: v.id.valor(),
            nombre: v.nombre,
            nombre_corto: v.nombre_corto,
            color: v.color,
            hashtag: v.hashtag,
            plantilla_render: v.plantilla_render,
            estado: v.estado,
            version: v.version.0,
            creado_en: v.creado_en,
        }
    }
}

/// Una página de marcas y el cursor de la siguiente.
#[derive(Serialize)]
pub struct PaginaMarcasDto {
    datos: Vec<MarcaDto>,
    siguiente: Option<Uuid>,
}

impl From<Pagina<MarcaVista, MarcaId>> for PaginaMarcasDto {
    fn from(p: Pagina<MarcaVista, MarcaId>) -> Self {
        Self {
            datos: p.datos.into_iter().map(Into::into).collect(),
            siguiente: p.siguiente.map(MarcaId::valor),
        }
    }
}
