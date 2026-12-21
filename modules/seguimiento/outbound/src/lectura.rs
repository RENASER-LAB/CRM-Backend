//! Lado de las consultas del adaptador de seguimiento: SQL directo que arma las vistas, sin pasar por las entidades del
//! dominio. Cada lectura corre en una transacción fijada a su empresa ([`transaccion_de`]), con la misma seguridad por fila que
//! la escritura, y aplica el alcance (`asesor_id = persona`) y las marcas visibles (`marca_id = ANY(…)`, spec 028) dentro del SQL. Implementa [`LeerBandeja`], [`LeerKanban`],
//! [`LeerFicha`], [`LeerTareasDeHoy`], [`LeerIndicadores`] y [`ConsultaAuditoria`]. No escribe nada (lo vigila
//! `architecture-tests`); lo que cambia datos está en `escritura.rs`.

use crate::auditoria::SQL_LEER;
use crate::filas::{FilaLead, FilaOportunidad, canal_de, corrupto, etapa_de};
use kernel::{
    ConsultaAuditoria, ContactoId, CursorAuditoria, EmpresaId, ErrorAlmacen, Limite, MarcaId, MarcasVisibles,
    OportunidadId, RegistroAuditoria, TareaId, UsuarioId, Version,
};
use plataforma::bd::{error_almacen, transaccion_de};
use seguimiento_application::ports::outbound::{
    BandejaLeida, CriterioBandeja, CriterioKanban, EntradaLeida, FichaLeida, LeerBandeja, LeerFicha,
    LeerIndicadores, LeerKanban, LeerTareasDeHoy, Momento, TareaLeida,
};
use seguimiento_application::{
    Alcance, ColumnaVista, ContactoVista, PestanasVista, RendimientoVista, ResumenVista, TareaDeHoyVista,
};
use seguimiento_domain::{Etapa, Origen, TipoInteraccion, VentanaDelDia};
use sqlx::{FromRow, PgPool};
use time::OffsetDateTime;
use uuid::Uuid;

/// Cuántas entradas de la línea de tiempo trae la ficha, de las más nuevas.
const TOPE_DE_LINEA_DE_TIEMPO: i64 = 200;
/// Cuántas tareas trae «tareas de hoy», de las que vencen primero.
const TOPE_DE_TAREAS_DE_HOY: i64 = 200;

/// Lectura de seguimiento en PostgreSQL.
#[derive(Clone)]
pub struct LecturaSeguimientoPg {
    pool: PgPool,
}

impl LecturaSeguimientoPg {
    /// Arma el adaptador de lectura sobre el mismo pool de `crm_app`; lo crea `apps/api` y lo recibe `ServicioConsultasSeguimiento` como lectura.
    pub fn nuevo(pool: PgPool) -> Self {
        Self { pool }
    }
}

/// La persona a la que se limita la lectura, como la compara el SQL (nula si ve todo).
fn persona(alcance: Alcance) -> Option<Uuid> {
    alcance.persona().map(UsuarioId::valor)
}

impl LeerBandeja for LecturaSeguimientoPg {
    /// Dos sentencias en una transacción fijada a la empresa, las dos sobre `espera_sql!` (el estado y la espera ya calculados
    /// en la base): las cuentas de las cuatro pestañas (con el filtro de marca, sin el de estado) y las filas de la pestaña
    /// pedida, por estado, mayor espera y vencimiento más cercano (sin tarea, al final), hasta `limite + 1` para saber si hay más.
    async fn bandeja(
        &self,
        empresa: EmpresaId,
        alcance: Alcance,
        marcas: &MarcasVisibles,
        criterio: CriterioBandeja,
        momento: Momento<'_>,
    ) -> Result<BandejaLeida, ErrorAlmacen> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let (sin_atender, vencida, hoy, todos, sin_asignar): (i64, i64, i64, i64, i64) = sqlx::query_as(concat!(
            espera_sql!(),
            " SELECT count(*) FILTER (WHERE estado = 'sin-atender'), count(*) FILTER (WHERE estado = 'vencida'),
                     count(*) FILTER (WHERE estado = 'hoy'), count(*),
                     count(*) FILTER (WHERE asesor_id IS NULL)
              FROM espera"
        ))
        .bind(empresa.valor())
        .bind(persona(alcance))
        .bind(momento.ahora)
        .bind(criterio.marca.map(MarcaId::valor))
        .bind(momento.zona)
        .bind(alcance.incluye_libres())
        .bind(false)
        .bind(marcas.como_filtro())
        .fetch_one(&mut *tx)
        .await
        .map_err(error_almacen)?;
        let filas: Vec<FilaLead> = sqlx::query_as(concat!(
            espera_sql!(),
            " SELECT ",
            columnas_de_lead!(),
            " FROM espera
              WHERE ($9::text IS NULL OR estado = $9)
              ORDER BY CASE estado WHEN 'sin-atender' THEN 0 WHEN 'vencida' THEN 1 WHEN 'hoy' THEN 2 ELSE 3 END,
                       minutos_espera DESC, tarea_vence ASC NULLS LAST, id
              LIMIT $10"
        ))
        .bind(empresa.valor())
        .bind(persona(alcance))
        .bind(momento.ahora)
        .bind(criterio.marca.map(MarcaId::valor))
        .bind(momento.zona)
        .bind(alcance.incluye_libres())
        .bind(criterio.sin_asignar)
        .bind(marcas.como_filtro())
        .bind(criterio.estado.map(|e| e.como_texto()))
        .bind(i64::from(criterio.limite.valor()) + 1)
        .fetch_all(&mut *tx)
        .await
        .map_err(error_almacen)?;
        tx.commit().await.map_err(error_almacen)?;
        let hay_mas = filas.len() > usize::from(criterio.limite.valor());
        let filas = filas
            .iter()
            .take(usize::from(criterio.limite.valor()))
            .map(FilaLead::a_lead)
            .collect::<Result<Vec<_>, _>>()?;
        Ok(BandejaLeida {
            pestanas: PestanasVista {
                sin_atender,
                hoy,
                vencida,
                todos,
                sin_asignar,
            },
            filas,
            hay_mas,
        })
    }
}

/// Una tarjeta del kanban con el total de su columna.
#[derive(FromRow)]
struct FilaKanban {
    #[sqlx(flatten)]
    lead: FilaLead,
    total: i64,
}

impl LeerKanban for LecturaSeguimientoPg {
    /// Una sentencia: las oportunidades visibles numeradas por etapa (de la más nueva a la más vieja) con el total de cada
    /// etapa, y se quedan las primeras `limite` de cada una. Las seis columnas salen siempre, aunque estén vacías.
    async fn kanban(
        &self,
        empresa: EmpresaId,
        alcance: Alcance,
        marcas: &MarcasVisibles,
        criterio: CriterioKanban,
        momento: Momento<'_>,
    ) -> Result<Vec<ColumnaVista>, ErrorAlmacen> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let filas: Vec<FilaKanban> = sqlx::query_as(concat!(
            espera_sql!(),
            ", numeradas AS (
                 SELECT e.*, row_number() OVER (PARTITION BY e.etapa ORDER BY e.creado_en DESC, e.id DESC) AS n,
                        count(*) OVER (PARTITION BY e.etapa) AS total
                 FROM espera e)
              SELECT ",
            columnas_de_lead!(),
            ", total FROM numeradas WHERE n <= $9 ORDER BY etapa, n"
        ))
        .bind(empresa.valor())
        .bind(persona(alcance))
        .bind(momento.ahora)
        .bind(criterio.marca.map(MarcaId::valor))
        .bind(momento.zona)
        .bind(alcance.incluye_libres())
        .bind(criterio.sin_asignar)
        .bind(marcas.como_filtro())
        .bind(i64::from(criterio.limite.valor()))
        .fetch_all(&mut *tx)
        .await
        .map_err(error_almacen)?;
        tx.commit().await.map_err(error_almacen)?;
        Etapa::TODAS
            .into_iter()
            .map(|etapa| {
                let de_la_etapa: Vec<&FilaKanban> = filas
                    .iter()
                    .filter(|f| f.lead.etapa() == etapa.como_texto())
                    .collect();
                Ok(ColumnaVista {
                    etapa: etapa.como_texto(),
                    total: de_la_etapa.first().map_or(0, |f| f.total),
                    oportunidades: de_la_etapa
                        .iter()
                        .map(|f| f.lead.a_lead())
                        .collect::<Result<Vec<_>, ErrorAlmacen>>()?,
                })
            })
            .collect()
    }
}

/// Las tareas de una oportunidad como arreglos que se corresponden posición por posición (`$col` es la columna), en el orden
/// de la cadencia. Es una macro para armar el SQL con `concat!`.
macro_rules! tareas_sql {
    ($col:literal) => {
        concat!(
            "ARRAY(SELECT ",
            $col,
            " FROM seguimiento.tareas t
                    WHERE t.empresa_id = o.empresa_id AND t.oportunidad_id = o.id AND t.ciclo = o.ciclo
                    ORDER BY t.paso_cadencia NULLS LAST, t.vence_en, t.id)"
        )
    };
}

/// La ficha como la devuelve su sentencia: la oportunidad, su origen, el día de hoy y las tareas en arreglos paralelos.
#[derive(FromRow)]
struct FilaFicha {
    #[sqlx(flatten)]
    fila: FilaOportunidad,
    origen: Option<String>,
    desde: OffsetDateTime,
    hasta: OffsetDateTime,
    tarea_ids: Vec<Uuid>,
    tarea_pasos: Vec<Option<i32>>,
    tarea_canales: Vec<String>,
    tarea_textos: Vec<String>,
    tarea_vencen: Vec<OffsetDateTime>,
    tarea_hechas: Vec<Option<OffsetDateTime>>,
    tarea_canceladas: Vec<Option<OffsetDateTime>>,
}

/// Una entrada de la línea de tiempo como la devuelve su sentencia.
#[derive(FromRow)]
struct FilaEntrada {
    fecha: OffsetDateTime,
    es_interaccion: bool,
    tipo_o_etapa: String,
    texto: Option<String>,
    autor_id: Option<Uuid>,
}

impl FilaEntrada {
    /// Pasa la fila a la entrada de la ficha; el tipo o la etapa tienen que ser de la lista (la base lo exige).
    fn a_entrada(self) -> Result<EntradaLeida, ErrorAlmacen> {
        let tipo_o_etapa = if self.es_interaccion {
            TipoInteraccion::desde_texto(&self.tipo_o_etapa)
                .map_err(|_| corrupto("tipo de interacción"))?
                .como_texto()
        } else {
            etapa_de(&self.tipo_o_etapa)?.como_texto()
        };
        Ok(EntradaLeida {
            fecha: self.fecha,
            tipo_o_etapa,
            es_interaccion: self.es_interaccion,
            texto: self.texto,
            autor_id: self.autor_id.map(UsuarioId::desde),
        })
    }
}

impl FilaFicha {
    /// Las tareas como entidades de lectura, comprobando que los seis arreglos casen.
    fn tareas(&self) -> Result<Vec<TareaLeida>, ErrorAlmacen> {
        let n = self.tarea_ids.len();
        if [
            self.tarea_pasos.len(),
            self.tarea_canales.len(),
            self.tarea_textos.len(),
            self.tarea_vencen.len(),
            self.tarea_hechas.len(),
            self.tarea_canceladas.len(),
        ]
        .iter()
        .any(|l| *l != n)
        {
            return Err(ErrorAlmacen::Interno(
                "seguimiento: tareas con arreglos de distinto largo".into(),
            ));
        }
        (0..n)
            .map(|i| {
                Ok(TareaLeida {
                    id: TareaId::desde(self.tarea_ids[i]),
                    paso_cadencia: self.tarea_pasos[i].and_then(|p| u8::try_from(p).ok()),
                    canal: canal_de(&self.tarea_canales[i])?,
                    texto: self.tarea_textos[i].clone(),
                    vence_en: self.tarea_vencen[i],
                    hecha_en: self.tarea_hechas[i],
                    cancelada_en: self.tarea_canceladas[i],
                })
            })
            .collect()
    }
}

impl LeerFicha for LecturaSeguimientoPg {
    /// Hasta dos sentencias en una transacción fijada a la empresa: la oportunidad visible con su origen, el día de hoy y sus
    /// tareas (si no hay, termina aquí) y su línea de tiempo (interacciones y cambios de etapa, de lo más nuevo a lo más
    /// viejo, hasta [`TOPE_DE_LINEA_DE_TIEMPO`]).
    async fn ficha(
        &self,
        empresa: EmpresaId,
        alcance: Alcance,
        marcas: &MarcasVisibles,
        oportunidad: OportunidadId,
        momento: Momento<'_>,
    ) -> Result<Option<FichaLeida>, ErrorAlmacen> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let ficha: Option<FilaFicha> = sqlx::query_as(concat!(
            "WITH ",
            hoy_sql!(),
            " SELECT o.id, o.contacto_id, o.marca_id, o.asesor_id, o.etapa, o.motivo_perdida, o.atendido_en, o.version,
                     o.creado_en, l.origen, hoy.desde, hoy.hasta, ",
            tareas_sql!("t.id"),
            " AS tarea_ids, ",
            tareas_sql!("t.paso_cadencia::int"),
            " AS tarea_pasos, ",
            tareas_sql!("t.canal"),
            " AS tarea_canales, ",
            tareas_sql!("t.texto"),
            " AS tarea_textos, ",
            tareas_sql!("t.vence_en"),
            " AS tarea_vencen, ",
            tareas_sql!("t.hecha_en"),
            " AS tarea_hechas, ",
            tareas_sql!("t.cancelada_en"),
            " AS tarea_canceladas
              FROM seguimiento.oportunidades o
              CROSS JOIN hoy
              LEFT JOIN seguimiento.leads l ON l.empresa_id = o.empresa_id AND l.id = o.lead_id
              WHERE o.empresa_id = $1 AND o.id = $4
                AND ",
            alcance_sql!("o.asesor_id", "$2", "$6"),
            " AND ",
            marcas_sql!("o.marca_id", "$7")
        ))
        .bind(empresa.valor())
        .bind(persona(alcance))
        .bind(momento.ahora)
        .bind(oportunidad.valor())
        .bind(momento.zona)
        .bind(alcance.incluye_libres())
        .bind(marcas.como_filtro())
        .fetch_optional(&mut *tx)
        .await
        .map_err(error_almacen)?;
        let Some(f) = ficha else {
            tx.commit().await.map_err(error_almacen)?;
            return Ok(None);
        };
        let entradas: Vec<FilaEntrada> = sqlx::query_as(
            "SELECT fecha, es_interaccion, tipo_o_etapa, texto, autor_id FROM (
                 SELECT i.creado_en AS fecha, i.id, true AS es_interaccion, i.tipo AS tipo_o_etapa, i.texto, i.autor_id
                 FROM seguimiento.interacciones i WHERE i.empresa_id = $1 AND i.oportunidad_id = $2
                 UNION ALL
                 SELECT e.cambiado_en, e.id, false, e.etapa, NULL, e.cambiado_por
                 FROM seguimiento.oportunidad_etapas e WHERE e.empresa_id = $1 AND e.oportunidad_id = $2) t
             ORDER BY fecha DESC, id DESC LIMIT $3",
        )
        .bind(empresa.valor())
        .bind(oportunidad.valor())
        .bind(TOPE_DE_LINEA_DE_TIEMPO)
        .fetch_all(&mut *tx)
        .await
        .map_err(error_almacen)?;
        tx.commit().await.map_err(error_almacen)?;
        let tareas = f.tareas()?;
        let origen = f
            .origen
            .as_deref()
            .map(Origen::desde_texto)
            .transpose()
            .map_err(|_| corrupto("origen"))?;
        let o = &f.fila;
        let datos = o.a_oportunidad()?;
        Ok(Some(FichaLeida {
            id: datos.id,
            contacto: ContactoVista::solo_id(datos.contacto),
            marca_id: datos.marca,
            asesor_id: datos.asesor,
            etapa: datos.etapa,
            motivo_perdida: datos.motivo_perdida,
            origen,
            ingreso: datos.creado_en,
            atendido_en: datos.atendido_en,
            version: Version(datos.version.0),
            tareas,
            linea_de_tiempo: entradas
                .into_iter()
                .map(FilaEntrada::a_entrada)
                .collect::<Result<_, _>>()?,
            hoy: VentanaDelDia {
                desde: f.desde,
                hasta: f.hasta,
            },
        }))
    }
}

/// Una tarea de hoy como la devuelve su sentencia.
#[derive(FromRow)]
struct FilaTareaDeHoy {
    tarea_id: Uuid,
    id: Uuid,
    contacto_id: Uuid,
    asesor_id: Option<Uuid>,
    tarea_canal: String,
    tarea_texto: String,
    tarea_vence: OffsetDateTime,
    vencida: bool,
}

impl LeerTareasDeHoy for LecturaSeguimientoPg {
    /// Una sentencia sobre `espera_sql!`: la próxima tarea de cada oportunidad que está `hoy` o `vencida` (como en el
    /// frontend), por hora de vencimiento, hasta [`TOPE_DE_TAREAS_DE_HOY`].
    async fn tareas_de_hoy(
        &self,
        empresa: EmpresaId,
        alcance: Alcance,
        marcas: &MarcasVisibles,
        momento: Momento<'_>,
    ) -> Result<Vec<TareaDeHoyVista>, ErrorAlmacen> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let filas: Vec<FilaTareaDeHoy> = sqlx::query_as(concat!(
            espera_sql!(),
            " SELECT tarea_id, id, contacto_id, asesor_id, tarea_canal, tarea_texto, tarea_vence,
                     (estado = 'vencida') AS vencida
              FROM espera WHERE estado IN ('vencida', 'hoy') AND tarea_id IS NOT NULL
              ORDER BY tarea_vence, id LIMIT $9"
        ))
        .bind(empresa.valor())
        .bind(persona(alcance))
        .bind(momento.ahora)
        .bind(None::<Uuid>)
        .bind(momento.zona)
        .bind(alcance.incluye_libres())
        .bind(false)
        .bind(marcas.como_filtro())
        .bind(TOPE_DE_TAREAS_DE_HOY)
        .fetch_all(&mut *tx)
        .await
        .map_err(error_almacen)?;
        tx.commit().await.map_err(error_almacen)?;
        filas
            .into_iter()
            .map(|f| {
                Ok(TareaDeHoyVista {
                    tarea_id: TareaId::desde(f.tarea_id),
                    oportunidad_id: OportunidadId::desde(f.id),
                    contacto: ContactoVista::solo_id(ContactoId::desde(f.contacto_id)),
                    asesor_id: f.asesor_id.map(UsuarioId::desde),
                    canal: canal_de(&f.tarea_canal)?.como_texto(),
                    texto: f.tarea_texto,
                    vence_en: f.tarea_vence,
                    vencida: f.vencida,
                })
            })
            .collect()
    }
}

impl LeerIndicadores for LecturaSeguimientoPg {
    /// Una sentencia sobre `espera_sql!` con los cinco números del frontend: sin atender, vencidas, inscritas de la última
    /// semana, minutos promedio de la primera respuesta (redondeado) y porcentaje de contactadas (redondeado; 0 si no hay).
    async fn resumen(
        &self,
        empresa: EmpresaId,
        alcance: Alcance,
        marcas: &MarcasVisibles,
        momento: Momento<'_>,
    ) -> Result<ResumenVista, ErrorAlmacen> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let (sin_atender, vencidas, inscritos_semana, minutos, porcentaje): (i64, i64, i64, i64, i64) =
            sqlx::query_as(concat!(
                espera_sql!(),
                " SELECT count(*) FILTER (WHERE estado = 'sin-atender'),
                         count(*) FILTER (WHERE estado = 'vencida'),
                         count(*) FILTER (WHERE etapa IN ('inscrito', 'asistio', 'cliente')
                                            AND creado_en >= $3::timestamptz - interval '7 days'),
                         COALESCE(round((avg(extract(epoch FROM (atendido_en - creado_en)) / 60)
                                         FILTER (WHERE atendido_en IS NOT NULL))::numeric), 0)::bigint,
                         CASE WHEN count(*) = 0 THEN 0 ELSE round(100.0 * count(atendido_en) / count(*))::bigint END
                  FROM espera"
            ))
            .bind(empresa.valor())
            .bind(persona(alcance))
            .bind(momento.ahora)
        .bind(None::<Uuid>)
            .bind(momento.zona)
            .bind(alcance.incluye_libres())
            .bind(false)
            .bind(marcas.como_filtro())
            .fetch_one(&mut *tx)
            .await
            .map_err(error_almacen)?;
        tx.commit().await.map_err(error_almacen)?;
        Ok(ResumenVista {
            sin_atender,
            vencidas,
            inscritos_semana,
            minutos_primera_respuesta: minutos,
            porcentaje_contactados: porcentaje,
        })
    }

    /// Una sentencia sobre `espera_sql!`, agrupada por asesor: asignadas, contactadas (con `atendido_en`), inscritas y
    /// vencidas. Solo salen los asesores con al menos una oportunidad visible.
    async fn rendimiento(
        &self,
        empresa: EmpresaId,
        alcance: Alcance,
        marcas: &MarcasVisibles,
        momento: Momento<'_>,
    ) -> Result<Vec<RendimientoVista>, ErrorAlmacen> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let filas: Vec<(Uuid, i64, i64, i64, i64)> = sqlx::query_as(concat!(
            espera_sql!(),
            " SELECT asesor_id, count(*), count(atendido_en),
                     count(*) FILTER (WHERE etapa IN ('inscrito', 'asistio', 'cliente')),
                     count(*) FILTER (WHERE estado = 'vencida')
              FROM espera WHERE asesor_id IS NOT NULL
              GROUP BY asesor_id ORDER BY count(*) DESC, asesor_id"
        ))
        .bind(empresa.valor())
        .bind(persona(alcance))
        .bind(momento.ahora)
        .bind(None::<Uuid>)
        .bind(momento.zona)
        .bind(alcance.incluye_libres())
        .bind(false)
        .bind(marcas.como_filtro())
        .fetch_all(&mut *tx)
        .await
        .map_err(error_almacen)?;
        tx.commit().await.map_err(error_almacen)?;
        Ok(filas
            .into_iter()
            .map(
                |(asesor, asignados, contactados, inscritos, vencidas)| RendimientoVista {
                    asesor_id: UsuarioId::desde(asesor),
                    nombre: None,
                    asignados,
                    contactados,
                    inscritos,
                    vencidas,
                },
            )
            .collect())
    }
}

impl ConsultaAuditoria for LecturaSeguimientoPg {
    /// La auditoría de la empresa en `seguimiento.auditoria`, con [`plataforma::auditoria::leer`]: una página por cursor
    /// `(creado_en, id)` dentro de una transacción fijada a la empresa. Solo lee.
    async fn auditoria(
        &self,
        empresa: EmpresaId,
        despues: Option<CursorAuditoria>,
        limite: Limite,
    ) -> Result<Vec<RegistroAuditoria>, ErrorAlmacen> {
        plataforma::auditoria::leer(&self.pool, SQL_LEER, empresa, despues, limite).await
    }
}

impl seguimiento_application::ports::outbound::LeerAtribucion for LecturaSeguimientoPg {
    /// Agrupa las llegadas de la misma persona sin sacar los datos de contacto del módulo.
    async fn contactos_unicos(
        &self,
        empresa: EmpresaId,
        marca: MarcaId,
        campana: kernel::CampanaId,
    ) -> Result<i64, ErrorAlmacen> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let total = sqlx::query_scalar(
            "SELECT count(DISTINCT contacto_id) FROM seguimiento.leads
             WHERE empresa_id = $1 AND campana_id = $2 AND marca_id = $3",
        )
        .bind(empresa.valor())
        .bind(campana.valor())
        .bind(marca.valor())
        .fetch_one(&mut *tx)
        .await
        .map_err(error_almacen)?;
        tx.commit().await.map_err(error_almacen)?;
        Ok(total)
    }
}
