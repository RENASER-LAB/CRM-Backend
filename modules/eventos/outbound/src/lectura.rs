//! Lado de las consultas de eventos: los eventos con sus fechas, su embudo y sus recordatorios, el resumen y una fecha. SQL directo
//! que devuelve vistas, sin entidades del dominio ni puertos de escritura (arquitectura §8). Todo se cuenta aquí (el embudo, el
//! alcance de los recordatorios): nada calculado se guarda. Los inscritos y la lista de espera están en `lectura_inscritos.rs`.

use crate::auditoria::SQL_LEER;
use eventos_api::{FechaEventoId, ProductoId, RecordatorioId};
use eventos_application::{
    EmbudoLeido, EventoLeido, FechaLeida, LeerEventos, Periodo, RecordatorioLeido, ResumenLeido,
};
use kernel::{ConsultaAuditoria, CursorAuditoria, EmpresaId, ErrorAlmacen, Limite, RegistroAuditoria};
use plataforma::bd::{error_almacen, transaccion_de};
use sqlx::{PgConnection, PgPool};
use std::collections::HashMap;
use time::OffsetDateTime;
use uuid::Uuid;

/// Lectura de eventos en PostgreSQL, con la seguridad por fila de la empresa fijada en cada transacción de solo lectura.
#[derive(Clone)]
pub struct LecturaEventosPg {
    pub(crate) pool: PgPool,
}

impl LecturaEventosPg {
    /// Arma el adaptador sobre el pool de `crm_app`; lo crea `apps/api`.
    pub fn nuevo(pool: PgPool) -> Self {
        Self { pool }
    }
}

/// Un recordatorio leído: id, fecha, evento, momento, hora, estado, si falta la plantilla y a cuántos se mandó.
type FilaDeRecordatorio = (Uuid, Uuid, Uuid, String, OffsetDateTime, String, bool, i64);

/// Un contador de la base como `u32` (los conteos nunca son negativos).
fn contado(n: i64) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
}

/// Lee varios eventos en pocas consultas (los eventos, sus fechas, su embudo y sus recordatorios), en el orden de `ids`.
async fn leer_por_ids(
    c: &mut PgConnection,
    empresa: EmpresaId,
    ids: &[Uuid],
) -> Result<Vec<EventoLeido>, ErrorAlmacen> {
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    let eventos: Vec<(Uuid, Option<String>, i16, Option<String>)> = sqlx::query_as(
        "SELECT producto_id, dirige, porcentaje_separacion, enlace_grupo FROM eventos.eventos
         WHERE empresa_id = $1 AND producto_id = ANY($2)",
    )
    .bind(empresa.valor())
    .bind(ids)
    .fetch_all(&mut *c)
    .await
    .map_err(error_almacen)?;
    let mut fechas: HashMap<Uuid, Vec<FechaLeida>> = HashMap::new();
    for f in fechas_de(c, empresa, ids).await? {
        fechas.entry(f.producto.valor()).or_default().push(f);
    }
    let embudos: Vec<(Uuid, i64, i64, i64)> = sqlx::query_as(
        "SELECT f.producto_id,
                COUNT(*) FILTER (WHERE i.estado <> 'cancelada'),
                COUNT(*) FILTER (WHERE i.estado = 'confirmada'),
                COUNT(*) FILTER (WHERE i.llegada_en IS NOT NULL AND i.estado <> 'cancelada')
         FROM eventos.inscripciones i JOIN eventos.fechas_evento f ON f.empresa_id = i.empresa_id AND f.id = i.fecha_evento_id
         WHERE i.empresa_id = $1 AND f.producto_id = ANY($2) GROUP BY f.producto_id",
    )
    .bind(empresa.valor())
    .bind(ids)
    .fetch_all(&mut *c)
    .await
    .map_err(error_almacen)?;
    let embudos: HashMap<Uuid, EmbudoLeido> = embudos
        .into_iter()
        .map(|(p, r, c, a)| {
            (
                p,
                EmbudoLeido {
                    registrados: contado(r),
                    confirmados: contado(c),
                    asistieron: contado(a),
                },
            )
        })
        .collect();
    let recordatorios: Vec<FilaDeRecordatorio> = sqlx::query_as(
        "SELECT r.id, r.fecha_evento_id, f.producto_id, r.momento, r.programado_para, r.estado, r.plantilla_id IS NULL,
                (SELECT COUNT(*) FROM eventos.recordatorio_envios x WHERE x.empresa_id = r.empresa_id AND x.recordatorio_id = r.id)
         FROM eventos.recordatorios r JOIN eventos.fechas_evento f ON f.empresa_id = r.empresa_id AND f.id = r.fecha_evento_id
         WHERE r.empresa_id = $1 AND f.producto_id = ANY($2) ORDER BY r.programado_para, r.id",
    )
    .bind(empresa.valor())
    .bind(ids)
    .fetch_all(&mut *c)
    .await
    .map_err(error_almacen)?;
    let mut por_producto: HashMap<Uuid, Vec<RecordatorioLeido>> = HashMap::new();
    for (id, fecha, producto, momento, programado_para, estado, sin_plantilla, alcance) in recordatorios {
        por_producto.entry(producto).or_default().push(RecordatorioLeido {
            id: RecordatorioId::desde(id),
            fecha: FechaEventoId::desde(fecha),
            momento,
            programado_para,
            estado,
            sin_plantilla,
            alcance: contado(alcance),
        });
    }
    let mut por_id: HashMap<Uuid, (Option<String>, i16, Option<String>)> =
        eventos.into_iter().map(|(p, d, s, g)| (p, (d, s, g))).collect();
    let mut lista = Vec::with_capacity(ids.len());
    for id in ids {
        let Some((dirige, separacion, enlace_grupo)) = por_id.remove(id) else {
            continue;
        };
        lista.push(EventoLeido {
            producto: ProductoId::desde(*id),
            dirige,
            porcentaje_separacion: u8::try_from(separacion)
                .map_err(|e| ErrorAlmacen::Interno(e.to_string()))?,
            enlace_grupo,
            fechas: fechas.remove(id).unwrap_or_default(),
            embudo: embudos.get(id).copied().unwrap_or_default(),
            recordatorios: por_producto.remove(id).unwrap_or_default(),
        });
    }
    Ok(lista)
}

/// Las fechas de esos eventos, por hora de inicio.
async fn fechas_de(
    c: &mut PgConnection,
    empresa: EmpresaId,
    productos: &[Uuid],
) -> Result<Vec<FechaLeida>, ErrorAlmacen> {
    type Fila = (
        Uuid,
        Uuid,
        OffsetDateTime,
        Option<OffsetDateTime>,
        String,
        Option<String>,
        Option<String>,
        Option<i32>,
    );
    let filas: Vec<Fila> = sqlx::query_as(
        "SELECT id, producto_id, inicia_en, termina_en, modalidad, lugar, enlace, cupos FROM eventos.fechas_evento
         WHERE empresa_id = $1 AND producto_id = ANY($2) ORDER BY inicia_en, id",
    )
    .bind(empresa.valor())
    .bind(productos)
    .fetch_all(&mut *c)
    .await
    .map_err(error_almacen)?;
    Ok(filas
        .into_iter()
        .map(
            |(id, producto, inicia_en, termina_en, modalidad, lugar, enlace, cupos)| FechaLeida {
                id: FechaEventoId::desde(id),
                producto: ProductoId::desde(producto),
                inicia_en,
                termina_en,
                modalidad,
                lugar,
                enlace,
                cupos,
            },
        )
        .collect())
}

impl LeerEventos for LecturaEventosPg {
    /// Los eventos del periodo: «próximo» si alguna de sus fechas aún no empieza; «realizado» si todas ya empezaron. Los próximos
    /// del más cercano y los realizados del más reciente.
    async fn de_productos(
        &self,
        empresa: EmpresaId,
        productos: &[ProductoId],
        periodo: Periodo,
        ahora: OffsetDateTime,
        limite: Limite,
    ) -> Result<Vec<EventoLeido>, ErrorAlmacen> {
        let ids: Vec<Uuid> = productos.iter().map(|p| p.valor()).collect();
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let ordenados: Vec<Uuid> = match periodo {
            Periodo::Proximos => sqlx::query_scalar(
                "SELECT producto_id FROM eventos.fechas_evento WHERE empresa_id = $1 AND producto_id = ANY($2)
                 GROUP BY producto_id HAVING BOOL_OR(inicia_en >= $3) ORDER BY MIN(inicia_en) FILTER (WHERE inicia_en >= $3), producto_id
                 LIMIT $4",
            ),
            Periodo::Realizados => sqlx::query_scalar(
                "SELECT producto_id FROM eventos.fechas_evento WHERE empresa_id = $1 AND producto_id = ANY($2)
                 GROUP BY producto_id HAVING NOT BOOL_OR(inicia_en >= $3) ORDER BY MAX(inicia_en) DESC, producto_id
                 LIMIT $4",
            ),
        }
        .bind(empresa.valor())
        .bind(&ids)
        .bind(ahora)
        .bind(i64::from(limite.valor()))
        .fetch_all(&mut *tx)
        .await
        .map_err(error_almacen)?;
        leer_por_ids(&mut tx, empresa, &ordenados).await
    }

    /// Un evento por su producto.
    async fn evento(
        &self,
        empresa: EmpresaId,
        producto: ProductoId,
    ) -> Result<Option<EventoLeido>, ErrorAlmacen> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        Ok(leer_por_ids(&mut tx, empresa, &[producto.valor()])
            .await?
            .into_iter()
            .next())
    }

    /// Una fecha por su id.
    async fn fecha(
        &self,
        empresa: EmpresaId,
        fecha: FechaEventoId,
    ) -> Result<Option<FechaLeida>, ErrorAlmacen> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let producto: Option<Uuid> = sqlx::query_scalar(
            "SELECT producto_id FROM eventos.fechas_evento WHERE empresa_id = $1 AND id = $2",
        )
        .bind(empresa.valor())
        .bind(fecha.valor())
        .fetch_optional(&mut *tx)
        .await
        .map_err(error_almacen)?;
        let Some(producto) = producto else { return Ok(None) };
        Ok(fechas_de(&mut tx, empresa, &[producto])
            .await?
            .into_iter()
            .find(|f| f.id == fecha))
    }

    /// El porcentaje de separación de cada uno de esos eventos, en una consulta.
    async fn separaciones(
        &self,
        empresa: EmpresaId,
        productos: &[ProductoId],
    ) -> Result<Vec<(ProductoId, u8)>, ErrorAlmacen> {
        let ids: Vec<Uuid> = productos.iter().map(|p| p.valor()).collect();
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let filas: Vec<(Uuid, i16)> = sqlx::query_as(
            "SELECT producto_id, porcentaje_separacion FROM eventos.eventos WHERE empresa_id = $1 AND producto_id = ANY($2)",
        )
        .bind(empresa.valor())
        .bind(&ids)
        .fetch_all(&mut *tx)
        .await
        .map_err(error_almacen)?;
        filas
            .into_iter()
            .map(|(p, s)| {
                Ok((
                    ProductoId::desde(p),
                    u8::try_from(s).map_err(|e| ErrorAlmacen::Interno(e.to_string()))?,
                ))
            })
            .collect()
    }

    /// Los totales de esos eventos: registrados de los próximos y, de los realizados, registrados y asistentes.
    async fn resumen(
        &self,
        empresa: EmpresaId,
        productos: &[ProductoId],
        ahora: OffsetDateTime,
    ) -> Result<ResumenLeido, ErrorAlmacen> {
        let ids: Vec<Uuid> = productos.iter().map(|p| p.valor()).collect();
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let (proximos, realizados, asistieron): (i64, i64, i64) = sqlx::query_as(
            "WITH ev AS (
                 SELECT producto_id, BOOL_OR(inicia_en >= $3) AS proximo FROM eventos.fechas_evento
                 WHERE empresa_id = $1 AND producto_id = ANY($2) GROUP BY producto_id),
             ins AS (
                 SELECT f.producto_id, COUNT(*) FILTER (WHERE i.estado <> 'cancelada') AS registrados,
                        COUNT(*) FILTER (WHERE i.llegada_en IS NOT NULL AND i.estado <> 'cancelada') AS asistieron
                 FROM eventos.inscripciones i JOIN eventos.fechas_evento f ON f.empresa_id = i.empresa_id AND f.id = i.fecha_evento_id
                 WHERE i.empresa_id = $1 AND f.producto_id = ANY($2) GROUP BY f.producto_id)
             SELECT COALESCE(SUM(ins.registrados) FILTER (WHERE ev.proximo), 0)::bigint,
                    COALESCE(SUM(ins.registrados) FILTER (WHERE NOT ev.proximo), 0)::bigint,
                    COALESCE(SUM(ins.asistieron) FILTER (WHERE NOT ev.proximo), 0)::bigint
             FROM ev LEFT JOIN ins ON ins.producto_id = ev.producto_id",
        )
        .bind(empresa.valor())
        .bind(&ids)
        .bind(ahora)
        .fetch_one(&mut *tx)
        .await
        .map_err(error_almacen)?;
        Ok(ResumenLeido {
            registrados_proximos: contado(proximos),
            registrados_realizados: contado(realizados),
            asistieron_realizados: contado(asistieron),
        })
    }
}

impl ConsultaAuditoria for LecturaEventosPg {
    /// La auditoría de la empresa en `eventos.auditoria`, con [`plataforma::auditoria::leer`]: una página por cursor
    /// `(creado_en, id)` dentro de una transacción fijada a la empresa. Solo lee. La junta `apps/api` con la de los demás módulos.
    async fn auditoria(
        &self,
        empresa: EmpresaId,
        despues: Option<CursorAuditoria>,
        limite: Limite,
    ) -> Result<Vec<RegistroAuditoria>, ErrorAlmacen> {
        plataforma::auditoria::leer(&self.pool, SQL_LEER, empresa, despues, limite).await
    }
}

impl eventos_api::LeerSesiones for LecturaEventosPg {
    /// Solo entrega los datos que necesita la revisión, con orden estable para calcular la huella.
    async fn agendas(
        &self,
        empresa: EmpresaId,
        productos: &[Uuid],
    ) -> Result<Vec<(Uuid, Uuid, OffsetDateTime)>, ErrorAlmacen> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let filas = sqlx::query_as(
            "SELECT producto_id,id,inicia_en FROM eventos.fechas_evento
          WHERE empresa_id=$1 AND producto_id=ANY($2) AND inicia_en>now() ORDER BY producto_id,inicia_en,id",
        )
        .bind(empresa.valor())
        .bind(productos)
        .fetch_all(&mut *tx)
        .await
        .map_err(error_almacen)?;
        tx.commit().await.map_err(error_almacen)?;
        Ok(filas)
    }

    /// La fecha elegida debe pertenecer al producto y a la empresa incluso si se recibió por id.
    async fn sesiones(
        &self,
        empresa: EmpresaId,
        producto: Uuid,
        fecha: Option<Uuid>,
    ) -> Result<Vec<eventos_api::Sesion>, ErrorAlmacen> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let filas = sqlx::query_as::<
            _,
            (
                Uuid,
                OffsetDateTime,
                Option<OffsetDateTime>,
                String,
                Option<String>,
            ),
        >(
            "SELECT id,inicia_en,termina_en,modalidad,lugar FROM eventos.fechas_evento
             WHERE empresa_id=$1 AND producto_id=$2 AND ($3::uuid IS NULL OR id=$3) ORDER BY inicia_en,id",
        )
        .bind(empresa.valor())
        .bind(producto)
        .bind(fecha)
        .fetch_all(&mut *tx)
        .await
        .map_err(error_almacen)?;
        tx.commit().await.map_err(error_almacen)?;
        Ok(filas
            .into_iter()
            .map(
                |(id, inicia_en, termina_en, modalidad, lugar)| eventos_api::Sesion {
                    id,
                    inicia_en,
                    termina_en,
                    modalidad,
                    lugar,
                },
            )
            .collect())
    }
}
