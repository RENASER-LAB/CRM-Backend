//! Las filas de `studios.*` y su paso a las piezas del dominio, para el lado de escribir. Un dato roto en la base es un error
//! del almacén que dice el id y el campo, nunca el contenido. Las usan `producciones`, `cola` y `materiales`.

use kernel::{EmpresaId, ErrorAlmacen, MarcaId};
use sqlx::FromRow;
use studios_domain::{
    DatosMaterial, DatosProduccion, Estado, Etapa, Formato, Material, Modo, Produccion, ProduccionGuardada,
    RutaRelativa,
};
use time::OffsetDateTime;
use uuid::Uuid;

/// Las columnas de una producción y sus materiales en orden, para leerla completa.
pub(crate) const SQL_PRODUCCION: &str = "SELECT p.id, p.empresa_id, p.marca_id, p.solicitante_id, p.modo, p.formato, p.orden,
        p.duracion_ms, p.presupuesto_tokens, p.clave, p.estado, p.etapa, p.intento, p.correcciones, p.pasos, p.reintentos, p.tokens,
        p.nota, p.motivo_fallo, p.skill_clave, p.skill_version, p.ruta_video, p.version, p.iniciado_en, p.creado_en,
        ARRAY(SELECT m.material_id FROM studios.produccion_materiales m
              WHERE m.empresa_id = p.empresa_id AND m.produccion_id = p.id ORDER BY m.orden) AS materiales
    FROM studios.producciones p";

/// Una producción tal como está en `studios.producciones`.
#[derive(FromRow)]
pub(crate) struct FilaProduccion {
    pub id: Uuid,
    pub empresa_id: Uuid,
    pub marca_id: Uuid,
    pub solicitante_id: Uuid,
    pub modo: String,
    pub formato: String,
    pub orden: String,
    pub duracion_ms: i32,
    pub presupuesto_tokens: Option<i64>,
    pub clave: String,
    pub estado: String,
    pub etapa: String,
    pub intento: i16,
    pub correcciones: i16,
    pub pasos: i16,
    pub reintentos: i16,
    pub tokens: i64,
    pub nota: Option<String>,
    pub motivo_fallo: Option<String>,
    pub skill_clave: Option<String>,
    pub skill_version: Option<String>,
    pub ruta_video: Option<String>,
    pub version: i32,
    pub iniciado_en: Option<OffsetDateTime>,
    pub creado_en: OffsetDateTime,
    pub materiales: Vec<Uuid>,
}

/// Un error del almacén por un dato que la base guarda pero el dominio no acepta.
fn roto(id: Uuid, campo: &str) -> ErrorAlmacen {
    ErrorAlmacen::Interno(format!("producción {id} con un dato roto en {campo}"))
}

impl FilaProduccion {
    /// Arma la entidad con [`Produccion::restaurar`]; la base ya validó los datos, aquí solo se traducen textos y números.
    pub(crate) fn a_produccion(self) -> Result<Produccion, ErrorAlmacen> {
        let id = self.id;
        let num = |v: i64, c: &str| u64::try_from(v).map_err(|_| roto(id, c));
        Ok(Produccion::restaurar(ProduccionGuardada {
            datos: DatosProduccion {
                id,
                empresa: EmpresaId::desde(self.empresa_id),
                marca: MarcaId::desde(self.marca_id),
                solicitante: self.solicitante_id,
                modo: Modo::desde_texto(&self.modo).ok_or_else(|| roto(id, "modo"))?,
                formato: Formato::desde_texto(&self.formato).ok_or_else(|| roto(id, "formato"))?,
                orden: self.orden,
                duracion_ms: u32::try_from(self.duracion_ms).map_err(|_| roto(id, "duracion_ms"))?,
                presupuesto_tokens: self
                    .presupuesto_tokens
                    .map(|v| num(v, "presupuesto_tokens"))
                    .transpose()?,
                clave: self.clave,
                materiales: self.materiales,
                ahora: self.creado_en,
            },
            estado: Estado::desde_texto(&self.estado).ok_or_else(|| roto(id, "estado"))?,
            etapa: Etapa::desde_texto(&self.etapa).ok_or_else(|| roto(id, "etapa"))?,
            intento: u16::try_from(self.intento).map_err(|_| roto(id, "intento"))?,
            correcciones: u8::try_from(self.correcciones).map_err(|_| roto(id, "correcciones"))?,
            pasos: u16::try_from(self.pasos).map_err(|_| roto(id, "pasos"))?,
            reintentos: u8::try_from(self.reintentos).map_err(|_| roto(id, "reintentos"))?,
            tokens: num(self.tokens, "tokens")?,
            nota: self.nota,
            motivo_fallo: self.motivo_fallo,
            skill: self.skill_clave.zip(self.skill_version),
            ruta_video: self.ruta_video,
            version: self.version,
            iniciado_en: self.iniciado_en,
        }))
    }
}

/// Un material tal como está en `studios.materiales`.
#[derive(FromRow)]
pub(crate) struct FilaMaterial {
    pub id: Uuid,
    pub empresa_id: Uuid,
    pub marca_id: Uuid,
    pub ruta: String,
    pub huella: String,
    pub duracion_ms: i32,
    pub con_permiso_uso: bool,
    pub permiso_vence_en: Option<OffsetDateTime>,
    pub registrado_por: Uuid,
}

impl FilaMaterial {
    /// Arma el [`Material`] con [`Material::restaurar`]; una ruta o duración rota es un error del almacén.
    pub(crate) fn a_material(self) -> Result<Material, ErrorAlmacen> {
        let id = self.id;
        Ok(Material::restaurar(DatosMaterial {
            id,
            empresa: EmpresaId::desde(self.empresa_id),
            marca: MarcaId::desde(self.marca_id),
            ruta: RutaRelativa::nueva(&self.ruta).map_err(|_| roto(id, "ruta"))?,
            huella: self.huella,
            duracion_ms: u32::try_from(self.duracion_ms).map_err(|_| roto(id, "duracion_ms"))?,
            con_permiso_uso: self.con_permiso_uso,
            permiso_vence_en: self.permiso_vence_en,
            registrado_por: self.registrado_por,
        }))
    }
}
