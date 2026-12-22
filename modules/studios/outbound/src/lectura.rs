//! El lado de consultas del adaptador de PostgreSQL: SQL directo que arma las vistas, sin pasar por entidades del dominio.
//! Cada lectura corre en una transacción fijada a su empresa y filtra por las marcas que la persona ve (`$n::uuid[] IS NULL`
//! es «todas»). Implementa `LeerProducciones`, `LeerMateriales` y `LeerPerfiles`; no cambia nada (arquitectura §8).

use kernel::{EmpresaId, ErrorAlmacen, Limite, MarcaId, MarcasVisibles};
use plataforma::bd::{error_almacen, transaccion_de};
use sqlx::{FromRow, PgPool};
use studios_application::ports::outbound::{
    CursorMateriales, CursorProducciones, LeerMateriales, LeerPerfiles, LeerProducciones, MaterialVista,
    PerfilVista, ProduccionVista, ResumenProduccion,
};
use time::OffsetDateTime;
use uuid::Uuid;

/// La producción completa. El video solo cuenta en revisión y lista.
const SQL_VER: &str = "SELECT p.id, p.marca_id, p.solicitante_id, p.modo, p.formato, p.orden, p.duracion_ms, p.estado, p.etapa,
        p.correcciones, p.nota, p.motivo_fallo, p.skill_clave, p.skill_version,
        (p.ruta_video IS NOT NULL AND p.estado IN ('revision', 'lista')) AS tiene_video, p.version, p.creado_en,
        ARRAY(SELECT m.material_id FROM studios.produccion_materiales m
              WHERE m.empresa_id = p.empresa_id AND m.produccion_id = p.id ORDER BY m.orden) AS materiales
    FROM studios.producciones p
    WHERE p.empresa_id = $1 AND p.id = $2 AND ($3::uuid[] IS NULL OR p.marca_id = ANY($3))";
/// Una página, de la más nueva a la más vieja; el cursor compara el par (creado_en, id).
const SQL_LISTAR: &str = "SELECT p.id, p.marca_id, p.modo, p.formato, p.orden, p.duracion_ms, p.estado, p.etapa, p.motivo_fallo,
        (p.ruta_video IS NOT NULL AND p.estado IN ('revision', 'lista')) AS tiene_video, p.version, p.creado_en
    FROM studios.producciones p
    WHERE p.empresa_id = $1 AND ($2::text IS NULL OR p.estado = $2)
      AND ($3::timestamptz IS NULL OR (p.creado_en, p.id) < ($3, $4))
      AND ($6::uuid[] IS NULL OR p.marca_id = ANY($6))
    ORDER BY p.creado_en DESC, p.id DESC LIMIT $5";
const SQL_VIDEO: &str = "SELECT p.ruta_video FROM studios.producciones p
    WHERE p.empresa_id = $1 AND p.id = $2 AND p.estado IN ('revision', 'lista') AND p.ruta_video IS NOT NULL
      AND ($3::uuid[] IS NULL OR p.marca_id = ANY($3))";
const SQL_MATERIALES: &str = "SELECT m.id, m.marca_id, m.ruta, m.huella, m.duracion_ms, m.con_permiso_uso, m.permiso_vence_en, m.creado_en
    FROM studios.materiales m
    WHERE m.empresa_id = $1 AND ($2::timestamptz IS NULL OR (m.creado_en, m.id) < ($2, $3))
      AND ($5::uuid[] IS NULL OR m.marca_id = ANY($5))
    ORDER BY m.creado_en DESC, m.id DESC LIMIT $4";
/// El perfil guardado de una marca visible. Sin fila, el perfil vacío de versión 0 lo arma `perfil` (studios no lee las tablas
/// de empresas: que la marca exista lo comprueba el caso de uso con `LeerMarca`, ARCH-04).
const SQL_PERFIL: &str =
    "SELECT f.marca_id, f.publico, f.voz, f.paleta, f.tipografia, f.ofertas, f.referencias, f.version
    FROM studios.perfiles_marca f
    WHERE f.empresa_id = $1 AND f.marca_id = $2 AND ($3::uuid[] IS NULL OR f.marca_id = ANY($3))";

/// Lectura de Studios en PostgreSQL.
#[derive(Clone)]
pub struct LecturaStudiosPg {
    pool: PgPool,
}

impl LecturaStudiosPg {
    /// Usa el pool de `crm_app` que arma `apps/api`.
    pub fn nuevo(pool: PgPool) -> Self {
        Self { pool }
    }
}

#[derive(FromRow)]
struct FilaVista {
    id: Uuid,
    marca_id: Uuid,
    solicitante_id: Uuid,
    modo: String,
    formato: String,
    orden: String,
    duracion_ms: i32,
    estado: String,
    etapa: String,
    correcciones: i16,
    nota: Option<String>,
    motivo_fallo: Option<String>,
    skill_clave: Option<String>,
    skill_version: Option<String>,
    tiene_video: bool,
    version: i32,
    creado_en: OffsetDateTime,
    materiales: Vec<Uuid>,
}

#[derive(FromRow)]
struct FilaResumen {
    id: Uuid,
    marca_id: Uuid,
    modo: String,
    formato: String,
    orden: String,
    duracion_ms: i32,
    estado: String,
    etapa: String,
    motivo_fallo: Option<String>,
    tiene_video: bool,
    version: i32,
    creado_en: OffsetDateTime,
}

#[derive(FromRow)]
struct FilaMaterialVista {
    id: Uuid,
    marca_id: Uuid,
    ruta: String,
    huella: String,
    duracion_ms: i32,
    con_permiso_uso: bool,
    permiso_vence_en: Option<OffsetDateTime>,
    creado_en: OffsetDateTime,
}

#[derive(FromRow)]
struct FilaPerfilVista {
    marca_id: Uuid,
    publico: String,
    voz: String,
    paleta: String,
    tipografia: String,
    ofertas: String,
    referencias: String,
    version: i32,
}

/// Un número de la base que debe caber en el tipo de la vista.
fn cabe<T: TryFrom<i64>>(v: impl Into<i64>) -> Result<T, ErrorAlmacen> {
    T::try_from(v.into())
        .map_err(|_| ErrorAlmacen::Interno("dato fuera de rango en una vista de Studios".into()))
}

impl LeerProducciones for LecturaStudiosPg {
    /// La producción de una marca visible con `SQL_VER`; otra marca u otra empresa devuelve `None`.
    async fn ver(
        &self,
        empresa: EmpresaId,
        id: Uuid,
        marcas: &MarcasVisibles,
    ) -> Result<Option<ProduccionVista>, ErrorAlmacen> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let fila: Option<FilaVista> = sqlx::query_as(SQL_VER)
            .bind(empresa.valor())
            .bind(id)
            .bind(marcas.como_filtro())
            .fetch_optional(&mut *tx)
            .await
            .map_err(error_almacen)?;
        tx.commit().await.map_err(error_almacen)?;
        fila.map(|f| {
            Ok(ProduccionVista {
                id: f.id,
                marca: MarcaId::desde(f.marca_id),
                solicitante: f.solicitante_id,
                modo: f.modo,
                formato: f.formato,
                orden: f.orden,
                duracion_ms: cabe(f.duracion_ms)?,
                estado: f.estado,
                etapa: f.etapa,
                correcciones: cabe(f.correcciones)?,
                nota: f.nota,
                motivo_fallo: f.motivo_fallo,
                skill_clave: f.skill_clave,
                skill_version: f.skill_version,
                tiene_video: f.tiene_video,
                materiales: f.materiales,
                version: f.version,
                creado_en: f.creado_en,
            })
        })
        .transpose()
    }

    /// Una página con `SQL_LISTAR` de las marcas visibles; pide una fila de más para saber si hay siguiente.
    async fn listar(
        &self,
        empresa: EmpresaId,
        marcas: &MarcasVisibles,
        estado: Option<&str>,
        despues: Option<CursorProducciones>,
        limite: Limite,
    ) -> Result<Vec<ResumenProduccion>, ErrorAlmacen> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let filas: Vec<FilaResumen> = sqlx::query_as(SQL_LISTAR)
            .bind(empresa.valor())
            .bind(estado)
            .bind(despues.map(|c| c.creado_en))
            .bind(despues.map(|c| c.id))
            .bind(i64::from(limite.valor()) + 1)
            .bind(marcas.como_filtro())
            .fetch_all(&mut *tx)
            .await
            .map_err(error_almacen)?;
        tx.commit().await.map_err(error_almacen)?;
        filas
            .into_iter()
            .map(|f| {
                Ok(ResumenProduccion {
                    id: f.id,
                    marca: MarcaId::desde(f.marca_id),
                    modo: f.modo,
                    formato: f.formato,
                    orden: f.orden,
                    duracion_ms: cabe(f.duracion_ms)?,
                    estado: f.estado,
                    etapa: f.etapa,
                    motivo_fallo: f.motivo_fallo,
                    tiene_video: f.tiene_video,
                    version: f.version,
                    creado_en: f.creado_en,
                })
            })
            .collect()
    }

    /// La ruta del video de una producción visible en revisión o lista (`SQL_VIDEO`).
    async fn ruta_video(
        &self,
        empresa: EmpresaId,
        id: Uuid,
        marcas: &MarcasVisibles,
    ) -> Result<Option<String>, ErrorAlmacen> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let ruta: Option<String> = sqlx::query_scalar(SQL_VIDEO)
            .bind(empresa.valor())
            .bind(id)
            .bind(marcas.como_filtro())
            .fetch_optional(&mut *tx)
            .await
            .map_err(error_almacen)?;
        tx.commit().await.map_err(error_almacen)?;
        Ok(ruta)
    }
}

impl LeerMateriales for LecturaStudiosPg {
    /// Una página de materiales de las marcas visibles (`SQL_MATERIALES`), con una fila de más para el cursor.
    async fn listar(
        &self,
        empresa: EmpresaId,
        marcas: &MarcasVisibles,
        despues: Option<CursorMateriales>,
        limite: Limite,
    ) -> Result<Vec<MaterialVista>, ErrorAlmacen> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let filas: Vec<FilaMaterialVista> = sqlx::query_as(SQL_MATERIALES)
            .bind(empresa.valor())
            .bind(despues.map(|c| c.creado_en))
            .bind(despues.map(|c| c.id))
            .bind(i64::from(limite.valor()) + 1)
            .bind(marcas.como_filtro())
            .fetch_all(&mut *tx)
            .await
            .map_err(error_almacen)?;
        tx.commit().await.map_err(error_almacen)?;
        filas
            .into_iter()
            .map(|f| {
                Ok(MaterialVista {
                    id: f.id,
                    marca: MarcaId::desde(f.marca_id),
                    ruta: f.ruta,
                    huella: f.huella,
                    duracion_ms: cabe(f.duracion_ms)?,
                    con_permiso_uso: f.con_permiso_uso,
                    permiso_vence_en: f.permiso_vence_en,
                    creado_en: f.creado_en,
                })
            })
            .collect()
    }
}

impl LeerPerfiles for LecturaStudiosPg {
    /// El perfil de una marca visible (`SQL_PERFIL`), o uno vacío de versión 0; una marca que no se ve devuelve `None`.
    async fn perfil(
        &self,
        empresa: EmpresaId,
        marca: MarcaId,
        marcas: &MarcasVisibles,
    ) -> Result<Option<PerfilVista>, ErrorAlmacen> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let fila: Option<FilaPerfilVista> = sqlx::query_as(SQL_PERFIL)
            .bind(empresa.valor())
            .bind(marca.valor())
            .bind(marcas.como_filtro())
            .fetch_optional(&mut *tx)
            .await
            .map_err(error_almacen)?;
        tx.commit().await.map_err(error_almacen)?;
        if fila.is_none() {
            return Ok(marcas.permite(marca).then(|| PerfilVista {
                marca,
                publico: String::new(),
                voz: String::new(),
                paleta: String::new(),
                tipografia: String::new(),
                ofertas: String::new(),
                referencias: String::new(),
                version: 0,
            }));
        }
        Ok(fila.map(|f| PerfilVista {
            marca: MarcaId::desde(f.marca_id),
            publico: f.publico,
            voz: f.voz,
            paleta: f.paleta,
            tipografia: f.tipografia,
            ofertas: f.ofertas,
            referencias: f.referencias,
            version: f.version,
        }))
    }
}

impl kernel::ConsultaAuditoria for LecturaStudiosPg {
    /// La auditoría de este módulo en la empresa, para `GET …/auditoria`, con [`plataforma::auditoria::leer`].
    async fn auditoria(
        &self,
        empresa: EmpresaId,
        despues: Option<kernel::CursorAuditoria>,
        limite: kernel::Limite,
    ) -> Result<Vec<kernel::RegistroAuditoria>, ErrorAlmacen> {
        plataforma::auditoria::leer(
            &self.pool,
            plataforma::sql_leer_auditoria!("studios"),
            empresa,
            despues,
            limite,
        )
        .await
    }
}
