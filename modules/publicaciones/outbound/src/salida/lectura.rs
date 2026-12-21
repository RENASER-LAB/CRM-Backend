//! El lado de las consultas de aprobar y publicar en PostgreSQL (CQRS ligero, 023-R20): vistas por SQL directo, cada una en una
//! transacción fijada a la empresa, solo de las marcas que la persona ve. Las horas locales las calcula la base con la zona de la
//! empresa (`AT TIME ZONE`, 023-R18). Implementa [`LeerSalidas`]; no cambia nada.

use kernel::{CanalId, EmpresaId, ErrorAlmacen, Limite, MarcaId, MarcasVisibles, UsuarioId};
use plataforma::bd::{error_almacen, transaccion_de};
use publicaciones_application::ports::outbound::{
    DestinoId, FilaCalendario, LeerSalidas, MetricaVista, PublicacionId, ReglasGuardadas, RevisionVista,
    SalidaVista, VistaDestino,
};
use publicaciones_domain::Estado;
use sqlx::{FromRow, PgPool};
use time::{Date, OffsetDateTime};
use uuid::Uuid;

/// Una hora en la zona de la empresa, como texto `AAAA-MM-DDTHH:MM`.
macro_rules! local {
    ($columna:literal, $zona:literal) => {
        concat!(
            "to_char(",
            $columna,
            " AT TIME ZONE ",
            $zona,
            ", 'YYYY-MM-DD\"T\"HH24:MI')"
        )
    };
}

/// La publicación, si la persona ve su marca (`$3` vacío: todas).
const SQL_PUBLICACION: &str = "SELECT id, marca_id, formato, estado FROM publicaciones.publicaciones
    WHERE empresa_id = $1 AND id = $2 AND ($3::uuid[] IS NULL OR marca_id = ANY($3))";

/// Sus revisiones, de la más vieja a la más nueva.
const SQL_REVISIONES: &str = "SELECT decision, nota, revisor_id, enviada_en, decidida_en
    FROM publicaciones.publicacion_revisiones WHERE empresa_id = $1 AND publicacion_id = $2 ORDER BY decidida_en, id";

/// Sus destinos con su estado, su hora (también local) y su error.
const SQL_DESTINOS: &str = concat!(
    "SELECT id, canal_id, ubicacion, estado, programada_para, ",
    local!("programada_para", "$3"),
    " AS programada_local, publicada_en, id_externo, enlace, detalle, error, intentos
    FROM publicaciones.publicacion_destinos WHERE empresa_id = $1 AND publicacion_id = $2
    ORDER BY programada_para NULLS LAST, id"
);

/// Las columnas de una fila del calendario (destino `d` con su publicación `p`).
macro_rules! fila_calendario {
    ($choque:literal) => {
        concat!(
            "SELECT d.id, d.publicacion_id, p.marca_id, p.titulo, d.canal_id, d.ubicacion, d.estado,
                    coalesce(d.publicada_en, d.programada_para, d.actualizado_en) AS hora, ",
            local!("coalesce(d.publicada_en, d.programada_para, d.actualizado_en)", "$2"),
            " AS hora_local, d.error, ", $choque, " AS choque
             FROM publicaciones.publicacion_destinos d
             JOIN publicaciones.publicaciones p ON p.empresa_id = d.empresa_id AND p.id = d.publicacion_id"
        )
    };
}

/// Cuenta por canal y hora local tras filtrar las marcas y los cancelados, antes del LIMIT de la respuesta.
const SQL_CALENDARIO: &str = concat!(
    fila_calendario!("count(*) OVER (PARTITION BY d.canal_id,
        date_trunc('hour', coalesce(d.publicada_en, d.programada_para, d.actualizado_en) AT TIME ZONE $2)) > 1"),
    " WHERE d.empresa_id = $1 AND d.estado <> 'cancelada' AND d.programada_para >= $3 AND d.programada_para < $4
        AND ($5::uuid[] IS NULL OR p.marca_id = ANY($5))
      ORDER BY d.programada_para, d.id LIMIT $6"
);

/// Lo que no salió, del más nuevo al más viejo.
const SQL_NO_SALIERON: &str = concat!(
    fila_calendario!("NULL::boolean"),
    " WHERE d.empresa_id = $1 AND d.estado IN ('fallida', 'sin_confirmar')
        AND ($3::uuid[] IS NULL OR p.marca_id = ANY($3))
      ORDER BY d.actualizado_en DESC, d.id DESC LIMIT $4"
);

/// Lo guardado de las reglas.
const SQL_REVISAR_TODO: &str =
    "SELECT revisar_todo FROM publicaciones.aprobacion_reglas WHERE empresa_id = $1";
const SQL_FORMATOS: &str =
    "SELECT formato, requiere FROM publicaciones.aprobacion_formatos WHERE empresa_id = $1 ORDER BY formato";

/// Si el destino existe y la persona ve su marca.
const SQL_DESTINO_VISIBLE: &str = "SELECT EXISTS (SELECT 1 FROM publicaciones.publicacion_destinos d
    JOIN publicaciones.publicaciones p ON p.empresa_id = d.empresa_id AND p.id = d.publicacion_id
    WHERE d.empresa_id = $1 AND d.id = $2 AND ($3::uuid[] IS NULL OR p.marca_id = ANY($3)))";

/// Sus cifras por día.
const SQL_METRICAS: &str = "SELECT medido_el, alcance, visualizaciones, interacciones, clics
    FROM publicaciones.destino_metricas WHERE empresa_id = $1 AND destino_id = $2 ORDER BY medido_el";

/// La lectura de salidas sobre PostgreSQL.
#[derive(Clone)]
pub struct LecturaSalidasPg {
    pool: PgPool,
}

impl LecturaSalidasPg {
    /// Usa el pool del servicio para las consultas de salida por empresa.
    pub fn nuevo(pool: PgPool) -> Self {
        Self { pool }
    }
}

#[derive(FromRow)]
struct FilaPublicacion {
    id: Uuid,
    marca_id: Uuid,
    formato: String,
    estado: String,
}

#[derive(FromRow)]
struct FilaRevision {
    decision: String,
    nota: Option<String>,
    revisor_id: Uuid,
    enviada_en: OffsetDateTime,
    decidida_en: OffsetDateTime,
}

#[derive(FromRow)]
struct FilaVistaDestino {
    id: Uuid,
    canal_id: Uuid,
    ubicacion: String,
    estado: String,
    programada_para: Option<OffsetDateTime>,
    programada_local: Option<String>,
    publicada_en: Option<OffsetDateTime>,
    id_externo: Option<String>,
    enlace: Option<String>,
    detalle: Option<String>,
    error: Option<String>,
    intentos: i16,
}

#[derive(FromRow)]
struct FilaDeCalendario {
    id: Uuid,
    publicacion_id: Uuid,
    marca_id: Uuid,
    titulo: String,
    canal_id: Uuid,
    ubicacion: String,
    estado: String,
    hora: OffsetDateTime,
    hora_local: String,
    choque: Option<bool>,
    error: Option<String>,
}

impl FilaDeCalendario {
    /// Pasa los datos y las horas locales al calendario y a las salidas fallidas.
    fn a_vista(self) -> FilaCalendario {
        FilaCalendario {
            destino: DestinoId::desde(self.id),
            publicacion: PublicacionId::desde(self.publicacion_id),
            marca: MarcaId::desde(self.marca_id),
            titulo: self.titulo,
            canal: CanalId::desde(self.canal_id),
            ubicacion: self.ubicacion,
            estado: self.estado,
            hora: self.hora,
            hora_local: self.hora_local,
            choque: self.choque,
            error: self.error,
        }
    }
}

#[derive(FromRow)]
struct FilaMetrica {
    medido_el: Date,
    alcance: i32,
    visualizaciones: i32,
    interacciones: i32,
    clics: i32,
}

/// Una cifra de la base (no negativa por su CHECK).
fn positiva(n: i32) -> u32 {
    u32::try_from(n).unwrap_or(0)
}

impl LeerSalidas for LecturaSalidasPg {
    /// La publicación visible con sus revisiones y sus destinos, en una transacción.
    async fn salida(
        &self,
        empresa: EmpresaId,
        publicacion: PublicacionId,
        marcas: &MarcasVisibles,
        zona: &str,
    ) -> Result<Option<SalidaVista>, ErrorAlmacen> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let fila: Option<FilaPublicacion> = sqlx::query_as(SQL_PUBLICACION)
            .bind(empresa.valor())
            .bind(publicacion.valor())
            .bind(marcas.como_filtro())
            .fetch_optional(&mut *tx)
            .await
            .map_err(error_almacen)?;
        let Some(p) = fila else { return Ok(None) };
        let revisiones: Vec<FilaRevision> = sqlx::query_as(SQL_REVISIONES)
            .bind(empresa.valor())
            .bind(p.id)
            .fetch_all(&mut *tx)
            .await
            .map_err(error_almacen)?;
        let destinos: Vec<FilaVistaDestino> = sqlx::query_as(SQL_DESTINOS)
            .bind(empresa.valor())
            .bind(p.id)
            .bind(zona)
            .fetch_all(&mut *tx)
            .await
            .map_err(error_almacen)?;
        tx.commit().await.map_err(error_almacen)?;
        Ok(Some(SalidaVista {
            publicacion: PublicacionId::desde(p.id),
            marca: MarcaId::desde(p.marca_id),
            formato: p.formato,
            estado: Estado::desde_texto(&p.estado)
                .map_err(|_| ErrorAlmacen::Interno("estado desconocido".into()))?,
            revisiones: revisiones
                .into_iter()
                .map(|r| RevisionVista {
                    decision: r.decision,
                    nota: r.nota,
                    revisor: UsuarioId::desde(r.revisor_id),
                    enviada_en: r.enviada_en,
                    decidida_en: r.decidida_en,
                })
                .collect(),
            destinos: destinos
                .into_iter()
                .map(|d| VistaDestino {
                    id: DestinoId::desde(d.id),
                    canal: CanalId::desde(d.canal_id),
                    ubicacion: d.ubicacion,
                    estado: d.estado,
                    programada_para: d.programada_para,
                    programada_local: d.programada_local,
                    publicada_en: d.publicada_en,
                    id_externo: d.id_externo,
                    enlace: d.enlace,
                    detalle: d.detalle,
                    error: d.error,
                    intentos: u16::try_from(d.intentos).unwrap_or(0),
                })
                .collect(),
        }))
    }

    /// Con [`SQL_CALENDARIO`].
    async fn calendario(
        &self,
        empresa: EmpresaId,
        desde: OffsetDateTime,
        hasta: OffsetDateTime,
        marcas: &MarcasVisibles,
        zona: &str,
        limite: Limite,
    ) -> Result<Vec<FilaCalendario>, ErrorAlmacen> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let filas: Vec<FilaDeCalendario> = sqlx::query_as(SQL_CALENDARIO)
            .bind(empresa.valor())
            .bind(zona)
            .bind(desde)
            .bind(hasta)
            .bind(marcas.como_filtro())
            .bind(i64::from(limite.valor()))
            .fetch_all(&mut *tx)
            .await
            .map_err(error_almacen)?;
        tx.commit().await.map_err(error_almacen)?;
        Ok(filas.into_iter().map(FilaDeCalendario::a_vista).collect())
    }

    /// Con [`SQL_NO_SALIERON`].
    async fn no_salieron(
        &self,
        empresa: EmpresaId,
        marcas: &MarcasVisibles,
        zona: &str,
        limite: Limite,
    ) -> Result<Vec<FilaCalendario>, ErrorAlmacen> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let filas: Vec<FilaDeCalendario> = sqlx::query_as(SQL_NO_SALIERON)
            .bind(empresa.valor())
            .bind(zona)
            .bind(marcas.como_filtro())
            .bind(i64::from(limite.valor()))
            .fetch_all(&mut *tx)
            .await
            .map_err(error_almacen)?;
        tx.commit().await.map_err(error_almacen)?;
        Ok(filas.into_iter().map(FilaDeCalendario::a_vista).collect())
    }

    /// El interruptor y las filas de formato.
    async fn reglas(&self, empresa: EmpresaId) -> Result<ReglasGuardadas, ErrorAlmacen> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let revisar: Option<bool> = sqlx::query_scalar(SQL_REVISAR_TODO)
            .bind(empresa.valor())
            .fetch_optional(&mut *tx)
            .await
            .map_err(error_almacen)?;
        let filas: Vec<(String, bool)> = sqlx::query_as(SQL_FORMATOS)
            .bind(empresa.valor())
            .fetch_all(&mut *tx)
            .await
            .map_err(error_almacen)?;
        tx.commit().await.map_err(error_almacen)?;
        Ok((revisar, filas))
    }

    /// Las cifras del destino, si existe y se ve su marca.
    async fn metricas(
        &self,
        empresa: EmpresaId,
        destino: DestinoId,
        marcas: &MarcasVisibles,
    ) -> Result<Option<Vec<MetricaVista>>, ErrorAlmacen> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let visible: bool = sqlx::query_scalar(SQL_DESTINO_VISIBLE)
            .bind(empresa.valor())
            .bind(destino.valor())
            .bind(marcas.como_filtro())
            .fetch_one(&mut *tx)
            .await
            .map_err(error_almacen)?;
        if !visible {
            return Ok(None);
        }
        let filas: Vec<FilaMetrica> = sqlx::query_as(SQL_METRICAS)
            .bind(empresa.valor())
            .bind(destino.valor())
            .fetch_all(&mut *tx)
            .await
            .map_err(error_almacen)?;
        tx.commit().await.map_err(error_almacen)?;
        Ok(Some(
            filas
                .into_iter()
                .map(|m| MetricaVista {
                    dia: m.medido_el,
                    alcance: positiva(m.alcance),
                    visualizaciones: positiva(m.visualizaciones),
                    interacciones: positiva(m.interacciones),
                    clics: positiva(m.clics),
                })
                .collect(),
        ))
    }
}
