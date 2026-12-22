//! El lado de consultas del adaptador de PostgreSQL: SQL directo que arma las vistas, sin pasar por la entidad del dominio.
//! Cada lectura corre en una transacción fijada a su empresa ([`transaccion_de`]), con la misma seguridad por fila que al
//! escribir. Implementa [`LeerPublicaciones`]; no cambia nada (lo vigila `architecture-tests`).

use kernel::{EmpresaId, ErrorAlmacen, Limite, MarcaId, MarcasVisibles};
use plataforma::bd::{error_almacen, transaccion_de};
use publicaciones_application::ports::outbound::{
    AvisoDePublicacion, CursorPublicaciones, LaminaVista, LeerArchivoDeLamina, LeerPublicaciones,
    PublicacionId, PublicacionVista, ResumenPublicacion,
};
use publicaciones_domain::{Estado, Proporcion};
use sqlx::{FromRow, PgPool};
use time::OffsetDateTime;
use uuid::Uuid;

/// La publicación completa, sin pasar por la entidad. `$3` son las marcas que la persona ve (`NULL` es todas; spec
/// 019): la publicación de otra marca no aparece.
const SQL_VER: &str =
    "SELECT id, marca_id, autor_id, campana_id, formato, origen, proporcion, titulo, texto, estado, creado_en
    FROM publicaciones.publicaciones
    WHERE empresa_id = $1 AND id = $2 AND ($3::uuid[] IS NULL OR marca_id = ANY($3))";

/// El archivo de una lámina (`$3`) de la publicación `$2`, si es de una marca que se ve (`$4`, nulo si ve todas).
const SQL_ARCHIVO_DE_LAMINA: &str = "SELECT l.archivo_id FROM publicaciones.publicacion_laminas l
    JOIN publicaciones.publicaciones p ON p.empresa_id = l.empresa_id AND p.id = l.publicacion_id
    WHERE l.empresa_id = $1 AND l.publicacion_id = $2 AND l.orden = $3 AND l.archivo_id IS NOT NULL
      AND ($4::uuid[] IS NULL OR p.marca_id = ANY($4))";

/// Sus láminas y sus hashtags, en orden.
const SQL_LAMINAS: &str = "SELECT orden, titulo, archivo_id FROM publicaciones.publicacion_laminas
    WHERE empresa_id = $1 AND publicacion_id = $2 ORDER BY orden";
const SQL_HASHTAGS: &str = "SELECT hashtag FROM publicaciones.publicacion_hashtags
    WHERE empresa_id = $1 AND publicacion_id = $2 ORDER BY orden";

/// Sus avisos, en el orden en que el agente los dejó.
const SQL_AVISOS: &str = "SELECT lamina_orden, codigo, mensaje FROM publicaciones.publicacion_avisos
    WHERE empresa_id = $1 AND publicacion_id = $2 ORDER BY orden";

/// Una página de la lista, de la más nueva a la más vieja. El cursor compara el par (creado_en, id), así no se desordena si
/// llegan publicaciones nuevas mientras se recorre.
const SQL_LISTAR: &str = "SELECT p.id, p.marca_id, p.formato, p.titulo, p.estado, p.creado_en,
        (SELECT count(*) FROM publicaciones.publicacion_laminas l
          WHERE l.empresa_id = p.empresa_id AND l.publicacion_id = p.id) AS laminas,
        (SELECT l.archivo_id FROM publicaciones.publicacion_laminas l
          WHERE l.empresa_id = p.empresa_id AND l.publicacion_id = p.id AND l.orden = 1) AS portada
    FROM publicaciones.publicaciones p
    WHERE p.empresa_id = $1
      AND ($2::text IS NULL OR p.estado = $2)
      AND ($3::timestamptz IS NULL OR (p.creado_en, p.id) < ($3, $4))
      AND ($6::uuid[] IS NULL OR p.marca_id = ANY($6))
    ORDER BY p.creado_en DESC, p.id DESC LIMIT $5";

/// Lectura de publicaciones en PostgreSQL.
#[derive(Clone)]
pub struct LecturaPublicacionesPg {
    pool: PgPool,
}

impl LecturaPublicacionesPg {
    pub fn nuevo(pool: PgPool) -> Self {
        Self { pool }
    }
}

/// La fila completa de una publicación.
#[derive(FromRow)]
struct FilaVista {
    id: Uuid,
    marca_id: Uuid,
    autor_id: Uuid,
    campana_id: Option<Uuid>,
    formato: String,
    origen: String,
    proporcion: String,
    titulo: String,
    texto: String,
    estado: String,
    creado_en: OffsetDateTime,
}

/// Una lámina de la vista.
#[derive(FromRow)]
struct FilaLaminaVista {
    orden: i16,
    titulo: Option<String>,
    archivo_id: Option<Uuid>,
}

/// Un aviso de la vista.
#[derive(FromRow)]
struct FilaAviso {
    lamina_orden: Option<i16>,
    codigo: String,
    mensaje: String,
}

/// Una fila de la lista.
#[derive(FromRow)]
struct FilaResumen {
    id: Uuid,
    marca_id: Uuid,
    formato: String,
    titulo: String,
    estado: String,
    creado_en: OffsetDateTime,
    laminas: i64,
    portada: Option<Uuid>,
}

/// Un error del almacén por un dato que la base guarda pero la vista no entiende; dice el id y el campo.
fn roto(id: Uuid, campo: &str) -> ErrorAlmacen {
    ErrorAlmacen::Interno(format!("publicación {id} con un dato roto en {campo}"))
}

impl FilaVista {
    /// Vuelve a validar estado y proporción y arma la vista con sus láminas y hashtags.
    fn a_vista(
        self,
        laminas: Vec<FilaLaminaVista>,
        hashtags: Vec<String>,
        avisos: Vec<FilaAviso>,
    ) -> Result<PublicacionVista, ErrorAlmacen> {
        let id = self.id;
        let avisos = avisos
            .into_iter()
            .map(|a| {
                Ok(AvisoDePublicacion {
                    codigo: a.codigo,
                    mensaje: a.mensaje,
                    lamina: a
                        .lamina_orden
                        .map(|o| u16::try_from(o).map_err(|_| roto(id, "lamina_orden")))
                        .transpose()?,
                })
            })
            .collect::<Result<Vec<_>, ErrorAlmacen>>()?;
        let laminas = laminas
            .into_iter()
            .map(|l| {
                Ok(LaminaVista {
                    orden: u16::try_from(l.orden).map_err(|_| roto(id, "orden"))?,
                    titulo: l.titulo,
                    archivo: l.archivo_id,
                })
            })
            .collect::<Result<Vec<_>, ErrorAlmacen>>()?;
        Ok(PublicacionVista {
            id: PublicacionId::desde(id),
            marca: MarcaId::desde(self.marca_id),
            autor: self.autor_id,
            campana: self.campana_id,
            formato: self.formato,
            origen: self.origen,
            proporcion: Proporcion::desde_texto(&self.proporcion).map_err(|_| roto(id, "proporcion"))?,
            titulo: self.titulo,
            texto: self.texto,
            estado: Estado::desde_texto(&self.estado).map_err(|_| roto(id, "estado"))?,
            creado_en: self.creado_en,
            laminas,
            hashtags,
            avisos,
        })
    }
}

impl FilaResumen {
    /// Vuelve a validar el estado y arma la fila de la lista.
    fn a_resumen(self) -> Result<ResumenPublicacion, ErrorAlmacen> {
        let id = self.id;
        Ok(ResumenPublicacion {
            id: PublicacionId::desde(id),
            marca: MarcaId::desde(self.marca_id),
            formato: self.formato,
            titulo: self.titulo,
            estado: Estado::desde_texto(&self.estado).map_err(|_| roto(id, "estado"))?,
            creado_en: self.creado_en,
            laminas: u16::try_from(self.laminas).map_err(|_| roto(id, "laminas"))?,
            portada: self.portada,
        })
    }
}

impl LeerPublicaciones for LecturaPublicacionesPg {
    /// Cuatro lecturas en la transacción de la empresa (la publicación, sus láminas, sus hashtags y sus avisos). Con la política
    /// `por_empresa`, la publicación de otra empresa no aparece aunque se conozca su id, y con `marcas` tampoco la de una
    /// marca que la persona no ve.
    async fn ver(
        &self,
        empresa: EmpresaId,
        id: PublicacionId,
        marcas: &MarcasVisibles,
    ) -> Result<Option<PublicacionVista>, ErrorAlmacen> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let fila: Option<FilaVista> = sqlx::query_as(SQL_VER)
            .bind(empresa.valor())
            .bind(id.valor())
            .bind(marcas.como_filtro())
            .fetch_optional(&mut *tx)
            .await
            .map_err(error_almacen)?;
        let Some(fila) = fila else {
            tx.commit().await.map_err(error_almacen)?;
            return Ok(None);
        };
        let laminas: Vec<FilaLaminaVista> = sqlx::query_as(SQL_LAMINAS)
            .bind(empresa.valor())
            .bind(id.valor())
            .fetch_all(&mut *tx)
            .await
            .map_err(error_almacen)?;
        let hashtags: Vec<String> = sqlx::query_scalar(SQL_HASHTAGS)
            .bind(empresa.valor())
            .bind(id.valor())
            .fetch_all(&mut *tx)
            .await
            .map_err(error_almacen)?;
        let avisos: Vec<FilaAviso> = sqlx::query_as(SQL_AVISOS)
            .bind(empresa.valor())
            .bind(id.valor())
            .fetch_all(&mut *tx)
            .await
            .map_err(error_almacen)?;
        tx.commit().await.map_err(error_almacen)?;
        fila.a_vista(laminas, hashtags, avisos).map(Some)
    }

    /// Una página con [`SQL_LISTAR`], solo de las marcas de `marcas`: pide una fila de más para que el caso de uso sepa si hay
    /// otra página.
    async fn listar(
        &self,
        empresa: EmpresaId,
        marcas: &MarcasVisibles,
        estado: Option<Estado>,
        despues: Option<CursorPublicaciones>,
        limite: Limite,
    ) -> Result<Vec<ResumenPublicacion>, ErrorAlmacen> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let filas: Vec<FilaResumen> = sqlx::query_as(SQL_LISTAR)
            .bind(empresa.valor())
            .bind(estado.map(Estado::como_texto))
            .bind(despues.map(|c| c.creado_en))
            .bind(despues.map(|c| c.id.valor()))
            .bind(i64::from(limite.valor()) + 1)
            .bind(marcas.como_filtro())
            .fetch_all(&mut *tx)
            .await
            .map_err(error_almacen)?;
        tx.commit().await.map_err(error_almacen)?;
        filas.into_iter().map(FilaResumen::a_resumen).collect()
    }
}

impl LeerArchivoDeLamina for LecturaPublicacionesPg {
    /// Una sentencia, [`SQL_ARCHIVO_DE_LAMINA`], en la transacción de la empresa.
    async fn archivo_de_lamina(
        &self,
        empresa: EmpresaId,
        publicacion: PublicacionId,
        orden: u16,
        marcas: &MarcasVisibles,
    ) -> Result<Option<Uuid>, ErrorAlmacen> {
        // La columna es smallint: un orden que no cabe no puede existir.
        let Ok(orden) = i16::try_from(orden) else {
            return Ok(None);
        };
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let archivo = sqlx::query_scalar(SQL_ARCHIVO_DE_LAMINA)
            .bind(empresa.valor())
            .bind(publicacion.valor())
            .bind(orden)
            .bind(marcas.como_filtro())
            .fetch_optional(&mut *tx)
            .await
            .map_err(error_almacen)?;
        tx.commit().await.map_err(error_almacen)?;
        Ok(archivo)
    }
}

impl kernel::ConsultaAuditoria for LecturaPublicacionesPg {
    /// La auditoría de este módulo en la empresa, para `GET …/auditoria`, con [`plataforma::auditoria::leer`].
    async fn auditoria(
        &self,
        empresa: EmpresaId,
        despues: Option<kernel::CursorAuditoria>,
        limite: kernel::Limite,
    ) -> Result<Vec<kernel::RegistroAuditoria>, ErrorAlmacen> {
        plataforma::auditoria::leer(
            &self.pool,
            plataforma::sql_leer_auditoria!("publicaciones"),
            empresa,
            despues,
            limite,
        )
        .await
    }
}
