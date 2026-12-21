//! La cola de salidas en PostgreSQL (023-R11, R12, R19 y R21). Ver, reclamar y listar recorren los destinos de todas las empresas
//! en una transacción del trabajador, que fija `app.trabajador = 'publicaciones'` (la política `del_trabajador_*` de la 0007, solo
//! sobre `publicacion_destinos`); el reclamo es atómico con `FOR UPDATE SKIP LOCKED` y un arriendo. Lo demás (la pieza, registrar
//! con su intento y su auditoría, las métricas) va en una transacción fijada a la empresa. Implementa [`ColaSalidas`].

use kernel::{CanalId, EmpresaId, ErrorAlmacen, EventoAuditoria};
use plataforma::auditoria::insertar;
use plataforma::bd::{error_almacen, transaccion, transaccion_de};
use plataforma::sql_insertar_auditoria;
use publicaciones_application::ports::outbound::{
    ColaSalidas, DestinoId, DestinoPorMedir, DestinoReclamado, Metricas, PiezaParaPublicar, PublicacionId,
    Registro,
};
use publicaciones_domain::{Estado, Ubicacion};
use sqlx::{PgPool, Postgres, Transaction};
use std::time::Duration;
use time::{Date, OffsetDateTime};
use uuid::Uuid;

/// Fija `app.trabajador`, que es lo que lee la política `del_trabajador_*` de los destinos.
const SQL_TRABAJADOR: &str = "SELECT set_config('app.trabajador', 'publicaciones', true)";

/// Las columnas de un destino reclamado. La versión de la fila (`xmin`) identifica la toma, como en la cola de vectores de `ia`:
/// se usa una sola vez, al registrar, nunca como id permanente.
macro_rules! reclamado {
    () => {
        "empresa_id, id, publicacion_id, canal_id, ubicacion, intentos, xmin::text::bigint AS version"
    };
}

/// Los `publicando` con el arriendo vencido.
const SQL_VENCIDOS: &str = concat!(
    "SELECT ",
    reclamado!(),
    " FROM publicaciones.publicacion_destinos WHERE estado = 'publicando' AND arrendado_hasta < $1
      ORDER BY arrendado_hasta LIMIT $2"
);

/// Toma UN destino listo de una publicación aprobada (con `aprobada_en`): programado con su hora vencida o en reintento con la
/// suya. `SKIP LOCKED`: dos trabajadores nunca toman el mismo.
const SQL_RECLAMAR: &str = concat!(
    "UPDATE publicaciones.publicacion_destinos
        SET estado = 'publicando', intentos = intentos + 1, arrendado_hasta = $2, actualizado_en = $1
      WHERE id = (SELECT id FROM publicaciones.publicacion_destinos
                   WHERE aprobada_en IS NOT NULL
                     AND ((estado = 'programada' AND programada_para <= $1)
                       OR (estado = 'reintento' AND siguiente_intento_en <= $1))
                   ORDER BY coalesce(siguiente_intento_en, programada_para), id
                   LIMIT 1 FOR UPDATE SKIP LOCKED)
      RETURNING ",
    reclamado!()
);

/// La pieza que sale y los archivos de sus láminas.
const SQL_PIEZA: &str =
    "SELECT estado, titulo, texto FROM publicaciones.publicaciones WHERE empresa_id = $1 AND id = $2";
const SQL_LAMINAS: &str = "SELECT archivo_id FROM publicaciones.publicacion_laminas
    WHERE empresa_id = $1 AND publicacion_id = $2 ORDER BY orden";

/// Registra el estado nuevo solo si seguía en `desde` y nadie tocó la fila desde que se leyó; publicada guarda su hora; el arriendo se suelta.
const SQL_REGISTRAR: &str = "UPDATE publicaciones.publicacion_destinos
    SET estado = $4, actualizado_en = $5, id_externo = coalesce($6, id_externo), enlace = coalesce($7, enlace),
        detalle = $8, error = $9, siguiente_intento_en = $10, arrendado_hasta = NULL,
        publicada_en = CASE WHEN $4 = 'publicada' THEN $5 ELSE publicada_en END,
        intentos = greatest(intentos - CASE WHEN $11 THEN 1 ELSE 0 END, 0)
    WHERE empresa_id = $1 AND id = $2 AND estado = $3 AND xmin::text::bigint = $12
    RETURNING intentos";

/// El intento, con su número.
const SQL_INTENTO: &str = "INSERT INTO publicaciones.destino_intentos
    (empresa_id, destino_id, n, modo, solicitud, respuesta, estado) VALUES ($1, $2, $3, $4, $5::text::jsonb, $6::text::jsonb, $7)";

/// Los `sin_confirmar` quietos desde antes de `$1`.
const SQL_POR_VERIFICAR: &str = concat!(
    "SELECT ",
    reclamado!(),
    " FROM publicaciones.publicacion_destinos WHERE estado = 'sin_confirmar' AND actualizado_en <= $1
      ORDER BY actualizado_en LIMIT $2"
);

/// Los publicados desde `$2` sin la medición del día `$1`.
const SQL_POR_MEDIR: &str = "SELECT empresa_id, id, canal_id, id_externo FROM publicaciones.publicacion_destinos
    WHERE estado = 'publicada' AND publicada_en >= $2 AND (medido_el IS NULL OR medido_el < $1) AND id_externo IS NOT NULL
    ORDER BY publicada_en LIMIT $3";

/// Las cifras del día (medir dos veces reemplaza la fila) y el último día medido.
const SQL_METRICAS: &str = "INSERT INTO publicaciones.destino_metricas
    (empresa_id, destino_id, medido_el, alcance, visualizaciones, interacciones, clics) VALUES ($1, $2, $3, $4, $5, $6, $7)
    ON CONFLICT ON CONSTRAINT destino_metricas_pk DO UPDATE SET alcance = EXCLUDED.alcance,
        visualizaciones = EXCLUDED.visualizaciones, interacciones = EXCLUDED.interacciones, clics = EXCLUDED.clics";
const SQL_MEDIDO: &str =
    "UPDATE publicaciones.publicacion_destinos SET medido_el = $3 WHERE empresa_id = $1 AND id = $2";

/// La auditoría de este módulo.
const SQL_AUDITORIA: &str = sql_insertar_auditoria!("publicaciones");

/// La cola de salidas sobre PostgreSQL.
#[derive(Clone)]
pub struct ColaSalidasPg {
    pool: PgPool,
}

impl ColaSalidasPg {
    /// Comparte la conexión del servicio con los comandos del trabajador.
    pub fn nuevo(pool: PgPool) -> Self {
        Self { pool }
    }

    /// Una transacción del trabajador: sin empresa fijada y con `app.trabajador`.
    async fn del_trabajador(&self) -> Result<Transaction<'static, Postgres>, ErrorAlmacen> {
        let mut tx = transaccion(&self.pool).await?;
        sqlx::query(SQL_TRABAJADOR)
            .execute(&mut *tx)
            .await
            .map_err(error_almacen)?;
        Ok(tx)
    }

    /// Lista con `sql` en una transacción del trabajador (los vencidos o los por verificar).
    async fn listar(
        &self,
        sql: &'static str,
        hasta: OffsetDateTime,
        limite: u16,
    ) -> Result<Vec<DestinoReclamado>, ErrorAlmacen> {
        let mut tx = self.del_trabajador().await?;
        let filas: Vec<FilaReclamada> = sqlx::query_as(sql)
            .bind(hasta)
            .bind(i64::from(limite))
            .fetch_all(&mut *tx)
            .await
            .map_err(error_almacen)?;
        tx.commit().await.map_err(error_almacen)?;
        filas.into_iter().map(FilaReclamada::a_reclamado).collect()
    }
}

/// Un destino tal como lo devuelven el reclamo y los listados.
#[derive(sqlx::FromRow)]
struct FilaReclamada {
    empresa_id: Uuid,
    id: Uuid,
    publicacion_id: Uuid,
    canal_id: Uuid,
    ubicacion: String,
    intentos: i16,
    version: i64,
}

impl FilaReclamada {
    /// Convierte el reclamo de PostgreSQL en los datos que recibe el publicador.
    fn a_reclamado(self) -> Result<DestinoReclamado, ErrorAlmacen> {
        Ok(DestinoReclamado {
            empresa: EmpresaId::desde(self.empresa_id),
            destino: DestinoId::desde(self.id),
            publicacion: PublicacionId::desde(self.publicacion_id),
            canal: CanalId::desde(self.canal_id),
            ubicacion: Ubicacion::desde_texto(&self.ubicacion)
                .map_err(|_| ErrorAlmacen::Interno("ubicación desconocida en la base".into()))?,
            intentos: u16::try_from(self.intentos).unwrap_or(0),
            version: self.version,
        })
    }
}

/// Deja la auditoría del sistema dentro de la transacción.
async fn auditar(
    tx: &mut Transaction<'static, Postgres>,
    evento: &EventoAuditoria,
) -> Result<(), ErrorAlmacen> {
    insertar(tx, SQL_AUDITORIA, evento).await
}

/// Una cifra en el entero de la base, sin pasar su tope.
fn cifra(n: u32) -> i32 {
    i32::try_from(n).unwrap_or(i32::MAX)
}

impl ColaSalidas for ColaSalidasPg {
    /// Con [`SQL_VENCIDOS`], en una transacción del trabajador.
    async fn arriendos_vencidos(
        &self,
        ahora: OffsetDateTime,
        limite: u16,
    ) -> Result<Vec<DestinoReclamado>, ErrorAlmacen> {
        self.listar(SQL_VENCIDOS, ahora, limite).await
    }

    /// Con [`SQL_RECLAMAR`], en una transacción del trabajador corta: el arriendo vence en `ahora + arriendo`.
    async fn reclamar(
        &self,
        ahora: OffsetDateTime,
        arriendo: Duration,
    ) -> Result<Option<DestinoReclamado>, ErrorAlmacen> {
        let hasta = ahora + time::Duration::try_from(arriendo).unwrap_or(time::Duration::MINUTE);
        let mut tx = self.del_trabajador().await?;
        let fila: Option<FilaReclamada> = sqlx::query_as(SQL_RECLAMAR)
            .bind(ahora)
            .bind(hasta)
            .fetch_optional(&mut *tx)
            .await
            .map_err(error_almacen)?;
        tx.commit().await.map_err(error_almacen)?;
        fila.map(FilaReclamada::a_reclamado).transpose()
    }

    /// La pieza y sus láminas con la empresa fijada.
    async fn pieza(
        &self,
        empresa: EmpresaId,
        publicacion: PublicacionId,
    ) -> Result<Option<PiezaParaPublicar>, ErrorAlmacen> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let fila: Option<(String, String, String)> = sqlx::query_as(SQL_PIEZA)
            .bind(empresa.valor())
            .bind(publicacion.valor())
            .fetch_optional(&mut *tx)
            .await
            .map_err(error_almacen)?;
        let Some((estado, titulo, texto)) = fila else {
            return Ok(None);
        };
        let laminas: Vec<Option<Uuid>> = sqlx::query_scalar(SQL_LAMINAS)
            .bind(empresa.valor())
            .bind(publicacion.valor())
            .fetch_all(&mut *tx)
            .await
            .map_err(error_almacen)?;
        tx.commit().await.map_err(error_almacen)?;
        Ok(Some(PiezaParaPublicar {
            estado: Estado::desde_texto(&estado)
                .map_err(|_| ErrorAlmacen::Interno("estado desconocido".into()))?,
            titulo,
            texto,
            laminas,
        }))
    }

    /// En una transacción fijada a la empresa: el estado (solo si seguía en `desde`), el intento y la auditoría.
    async fn registrar(&self, r: Registro) -> Result<bool, ErrorAlmacen> {
        let mut tx = transaccion_de(&self.pool, r.empresa).await?;
        let intentos: Option<i16> = sqlx::query_scalar(SQL_REGISTRAR)
            .bind(r.empresa.valor())
            .bind(r.destino.valor())
            .bind(r.desde.como_texto())
            .bind(r.hacia.como_texto())
            .bind(r.ahora)
            .bind(r.id_externo.as_deref())
            .bind(r.enlace.as_deref())
            .bind(r.detalle.as_deref())
            .bind(r.error.as_deref())
            .bind(r.siguiente_intento_en)
            .bind(r.descontar_intento)
            .bind(r.version)
            .fetch_optional(&mut *tx)
            .await
            .map_err(error_almacen)?;
        let Some(n) = intentos else {
            return Ok(false);
        };
        if let Some(i) = &r.intento {
            sqlx::query(SQL_INTENTO)
                .bind(r.empresa.valor())
                .bind(r.destino.valor())
                .bind(n)
                .bind(i.modo)
                .bind(i.solicitud.to_string())
                .bind(i.respuesta.to_string())
                .bind(r.hacia.como_texto())
                .execute(&mut *tx)
                .await
                .map_err(error_almacen)?;
        }
        auditar(&mut tx, &r.auditoria).await?;
        tx.commit().await.map_err(error_almacen)?;
        Ok(true)
    }

    /// Con [`SQL_POR_VERIFICAR`], en una transacción del trabajador.
    async fn por_verificar(
        &self,
        hasta: OffsetDateTime,
        limite: u16,
    ) -> Result<Vec<DestinoReclamado>, ErrorAlmacen> {
        self.listar(SQL_POR_VERIFICAR, hasta, limite).await
    }

    /// Con [`SQL_POR_MEDIR`], en una transacción del trabajador.
    async fn por_medir(
        &self,
        dia: Date,
        desde: OffsetDateTime,
        limite: u16,
    ) -> Result<Vec<DestinoPorMedir>, ErrorAlmacen> {
        let mut tx = self.del_trabajador().await?;
        let filas: Vec<(Uuid, Uuid, Uuid, String)> = sqlx::query_as(SQL_POR_MEDIR)
            .bind(dia)
            .bind(desde)
            .bind(i64::from(limite))
            .fetch_all(&mut *tx)
            .await
            .map_err(error_almacen)?;
        tx.commit().await.map_err(error_almacen)?;
        Ok(filas
            .into_iter()
            .map(|(empresa, id, canal, id_externo)| DestinoPorMedir {
                empresa: EmpresaId::desde(empresa),
                destino: DestinoId::desde(id),
                canal: CanalId::desde(canal),
                id_externo,
            })
            .collect())
    }

    /// Las cifras del día y el último día medido, en una transacción fijada a la empresa.
    async fn guardar_metricas(
        &self,
        d: &DestinoPorMedir,
        dia: Date,
        m: Metricas,
    ) -> Result<(), ErrorAlmacen> {
        let mut tx = transaccion_de(&self.pool, d.empresa).await?;
        sqlx::query(SQL_METRICAS)
            .bind(d.empresa.valor())
            .bind(d.destino.valor())
            .bind(dia)
            .bind(cifra(m.alcance))
            .bind(cifra(m.visualizaciones))
            .bind(cifra(m.interacciones))
            .bind(cifra(m.clics))
            .execute(&mut *tx)
            .await
            .map_err(error_almacen)?;
        sqlx::query(SQL_MEDIDO)
            .bind(d.empresa.valor())
            .bind(d.destino.valor())
            .bind(dia)
            .execute(&mut *tx)
            .await
            .map_err(error_almacen)?;
        tx.commit().await.map_err(error_almacen)
    }
}
