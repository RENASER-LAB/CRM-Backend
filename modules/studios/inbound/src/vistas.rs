//! Lo que sale por HTTP en las rutas de Studios: las vistas de lectura convertidas a JSON, separadas de los tipos del caso de uso
//! (ARCH-03). El video y las rutas del disco nunca salen aquí: la ruta es interna. Lo usan `comandos` y `consultas`.

use crate::dto::cursor_a_texto;
use kernel::Pagina;
use serde::Serialize;
use studios_application::ports::inbound::{ResultadoMaterial, ResultadoProduccion};
use studios_application::ports::outbound::{
    CursorMateriales, CursorProducciones, MaterialVista, PerfilVista, ProduccionVista, ResumenProduccion,
};
use time::OffsetDateTime;
use uuid::Uuid;

/// Respuesta de pedir o cambiar una producción: su id y su estado.
#[derive(Serialize)]
pub struct ProduccionAceptadaDto {
    pub id: Uuid,
    pub estado: &'static str,
}

impl From<ResultadoProduccion> for ProduccionAceptadaDto {
    fn from(r: ResultadoProduccion) -> Self {
        Self {
            id: r.id,
            estado: r.estado,
        }
    }
}

/// Respuesta de registrar un material: su id y si es nuevo o ya estaba registrado.
#[derive(Serialize)]
pub struct MaterialRegistradoDto {
    pub id: Uuid,
    pub nuevo: bool,
}

impl From<ResultadoMaterial> for MaterialRegistradoDto {
    fn from(r: ResultadoMaterial) -> Self {
        Self {
            id: r.id,
            nuevo: r.nuevo,
        }
    }
}

/// Una producción completa, en la respuesta de `GET …/producciones/{id}`.
#[derive(Serialize)]
pub struct ProduccionDto {
    id: Uuid,
    marca_id: Uuid,
    solicitante: Uuid,
    modo: String,
    formato: String,
    orden: String,
    duracion_ms: u32,
    estado: String,
    etapa: String,
    correcciones: u8,
    nota: Option<String>,
    motivo_fallo: Option<String>,
    skill: Option<String>,
    skill_version: Option<String>,
    tiene_video: bool,
    material_ids: Vec<Uuid>,
    version: i32,
    #[serde(with = "time::serde::rfc3339")]
    creado_en: OffsetDateTime,
}

impl From<ProduccionVista> for ProduccionDto {
    fn from(p: ProduccionVista) -> Self {
        Self {
            id: p.id,
            marca_id: p.marca.valor(),
            solicitante: p.solicitante,
            modo: p.modo,
            formato: p.formato,
            orden: p.orden,
            duracion_ms: p.duracion_ms,
            estado: p.estado,
            etapa: p.etapa,
            correcciones: p.correcciones,
            nota: p.nota,
            motivo_fallo: p.motivo_fallo,
            skill: p.skill_clave,
            skill_version: p.skill_version,
            tiene_video: p.tiene_video,
            material_ids: p.materiales,
            version: p.version,
            creado_en: p.creado_en,
        }
    }
}

/// Una fila de la lista de producciones.
#[derive(Serialize)]
pub struct ResumenDto {
    id: Uuid,
    marca_id: Uuid,
    modo: String,
    formato: String,
    orden: String,
    duracion_ms: u32,
    estado: String,
    etapa: String,
    motivo_fallo: Option<String>,
    tiene_video: bool,
    version: i32,
    #[serde(with = "time::serde::rfc3339")]
    creado_en: OffsetDateTime,
}

/// Una página de producciones y el cursor de la siguiente.
#[derive(Serialize)]
pub struct PaginaDto {
    datos: Vec<ResumenDto>,
    siguiente: Option<String>,
}

impl From<Pagina<ResumenProduccion, CursorProducciones>> for PaginaDto {
    fn from(p: Pagina<ResumenProduccion, CursorProducciones>) -> Self {
        Self {
            datos: p
                .datos
                .into_iter()
                .map(|r| ResumenDto {
                    id: r.id,
                    marca_id: r.marca.valor(),
                    modo: r.modo,
                    formato: r.formato,
                    orden: r.orden,
                    duracion_ms: r.duracion_ms,
                    estado: r.estado,
                    etapa: r.etapa,
                    motivo_fallo: r.motivo_fallo,
                    tiene_video: r.tiene_video,
                    version: r.version,
                    creado_en: r.creado_en,
                })
                .collect(),
            siguiente: p.siguiente.map(|c| cursor_a_texto(c.creado_en, c.id)),
        }
    }
}

/// Un material en la lista.
#[derive(Serialize)]
pub struct MaterialDto {
    id: Uuid,
    marca_id: Uuid,
    ruta: String,
    huella: String,
    duracion_ms: u32,
    con_permiso_uso: bool,
    #[serde(with = "time::serde::rfc3339::option")]
    permiso_vence_en: Option<OffsetDateTime>,
    #[serde(with = "time::serde::rfc3339")]
    creado_en: OffsetDateTime,
}

/// Una página de materiales y el cursor de la siguiente.
#[derive(Serialize)]
pub struct PaginaMaterialesDto {
    datos: Vec<MaterialDto>,
    siguiente: Option<String>,
}

impl From<Pagina<MaterialVista, CursorMateriales>> for PaginaMaterialesDto {
    fn from(p: Pagina<MaterialVista, CursorMateriales>) -> Self {
        Self {
            datos: p
                .datos
                .into_iter()
                .map(|m| MaterialDto {
                    id: m.id,
                    marca_id: m.marca.valor(),
                    ruta: m.ruta,
                    huella: m.huella,
                    duracion_ms: m.duracion_ms,
                    con_permiso_uso: m.con_permiso_uso,
                    permiso_vence_en: m.permiso_vence_en,
                    creado_en: m.creado_en,
                })
                .collect(),
            siguiente: p.siguiente.map(|c| cursor_a_texto(c.creado_en, c.id)),
        }
    }
}

/// El perfil de una marca, con la versión que hay que devolver al guardarlo.
#[derive(Serialize)]
pub struct PerfilVistaDto {
    marca_id: Uuid,
    publico: String,
    voz: String,
    paleta: String,
    tipografia: String,
    ofertas: String,
    referencias: String,
    version: i32,
}

impl From<PerfilVista> for PerfilVistaDto {
    fn from(p: PerfilVista) -> Self {
        Self {
            marca_id: p.marca.valor(),
            publico: p.publico,
            voz: p.voz,
            paleta: p.paleta,
            tipografia: p.tipografia,
            ofertas: p.ofertas,
            referencias: p.referencias,
            version: p.version,
        }
    }
}
