//! Lado de los comandos del adaptador de seguimiento: escribe en PostgreSQL con seguridad por fila. Toda operación corre en una
//! transacción fijada a su empresa ([`transaccion_de`]): las políticas solo dejan ver y escribir esa empresa. Implementa
//! [`GuardarOportunidad`], [`GuardarTarea`], [`GuardarInteraccion`] y [`RegistrarAuditoria`]; cada cambio anota su fila de
//! `seguimiento.auditoria` en esa MISMA transacción (018-R15). El [`Alcance`] se aplica dentro del SQL (`asesor_id = persona`):
//! lo ajeno no existe. Lo que solo lee está en `lectura.rs`.

use crate::auditoria;
use crate::filas::{FilaOportunidad, canal_de, etapa_de};
use kernel::{
    Autor, EmpresaId, ErrorAlmacen, EventoAuditoria, MarcasVisibles, OportunidadId, RegistrarAuditoria,
    TareaId, UsuarioId,
};
use plataforma::bd::{error_almacen, transaccion_de, viola_foranea, viola_unica};
use seguimiento_application::Alcance;
use seguimiento_application::ports::outbound::{
    CambioDeAsesor, ErrorGuardar, GuardarInteraccion, GuardarOportunidad, GuardarTarea, InteraccionGuardada,
    MovimientoDeEtapa, OportunidadGuardada, TareaGuardada, TareaHecha,
};
use seguimiento_domain::{NuevaInteraccion, NuevaOportunidad, Oportunidad, cadencia_de};
use sqlx::{FromRow, PgPool};
use time::OffsetDateTime;
use uuid::Uuid;

/// Escritura de seguimiento en PostgreSQL.
#[derive(Clone)]
pub struct EscrituraSeguimientoPg {
    pub(crate) pool: PgPool,
}

impl EscrituraSeguimientoPg {
    /// Arma el adaptador de escritura sobre el pool de `crm_app`; lo crea `apps/api` y lo recibe `ServicioComandosSeguimiento` como almacén.
    pub fn nuevo(pool: PgPool) -> Self {
        Self { pool }
    }
}

/// Traduce el error de escribir por el nombre de su restricción: un asesor o un responsable que no es de la empresa.
fn error_al_guardar(e: sqlx::Error) -> ErrorGuardar {
    if viola_foranea(&e, "oportunidades_asesor") || viola_foranea(&e, "tareas_responsable") {
        ErrorGuardar::AsesorNoExiste
    } else {
        ErrorGuardar::Almacen(error_almacen(e))
    }
}

/// Cuántas veces se intenta crear cuando otro pedido a la vez cerró la oportunidad abierta que chocó: la siguiente ya puede.
/// El tercero es solo margen.
const INTENTOS_DE_CREAR: usize = 3;

/// El índice único parcial que impide dos oportunidades abiertas del mismo contacto en la misma marca (0004).
const UNA_ABIERTA_POR_MARCA: &str = "oportunidades_una_abierta_por_marca";

/// ¿El error es que ya hay una oportunidad abierta de ese contacto en esa marca?
fn es_abierta_repetida(e: &sqlx::Error) -> bool {
    viola_unica(e, UNA_ABIERTA_POR_MARCA)
}

/// Lo que devuelve la sentencia de crear: la oportunidad y los ids de sus tareas, por orden de paso.
#[derive(FromRow)]
struct FilaCreada {
    #[sqlx(flatten)]
    fila: FilaOportunidad,
    tarea_ids: Vec<Uuid>,
}

/// Lo que devuelve la sentencia de mover de etapa: la oportunidad, su etapa de antes y lo que cambió en sus tareas.
#[derive(FromRow)]
struct FilaCambioDeEtapa {
    #[sqlx(flatten)]
    fila: FilaOportunidad,
    etapa_antes: String,
    /// Las tareas pendientes que se cancelaron (si se cerró) y las de la cadencia nueva (si se reabrió).
    canceladas: i64,
    armadas: i64,
}

/// Lo que devuelve la sentencia de cambiar el asesor: la oportunidad y su asesor de antes.
#[derive(FromRow)]
struct FilaCambioDeAsesor {
    #[sqlx(flatten)]
    fila: FilaOportunidad,
    asesor_antes: Option<Uuid>,
}

/// Lo que devuelve la sentencia de marcar una tarea: la tarea, la hora de antes y los intentos de su oportunidad.
#[derive(FromRow)]
struct FilaTareaHecha {
    id: Uuid,
    oportunidad_id: Uuid,
    paso_cadencia: Option<i16>,
    canal: String,
    texto: String,
    vence_en: OffsetDateTime,
    hecha_en: Option<OffsetDateTime>,
    hecha_antes: Option<OffsetDateTime>,
    intentos: i64,
}

/// Qué columnas de una oportunidad devuelve cada escritura con `RETURNING`.
macro_rules! columnas_de_oportunidad {
    () => {
        "id, contacto_id, marca_id, asesor_id, etapa, motivo_perdida, atendido_en, version, creado_en"
    };
}

impl EscrituraSeguimientoPg {
    /// El error que explica un choque con el índice de la 0004 al reabrir `oportunidad`: la otra abierta del mismo contacto y
    /// marca. Su id solo se da si cae dentro del `alcance` (018-R19). Si mientras tanto se cerró, es una falla pasajera (no
    /// disponible: se puede repetir).
    async fn otra_abierta(
        &self,
        empresa: EmpresaId,
        alcance: Alcance,
        oportunidad: OportunidadId,
    ) -> Result<ErrorGuardar, ErrorGuardar> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let otra: Option<(Uuid, bool)> = sqlx::query_as(concat!(
            "SELECT o2.id, ",
            alcance_sql!("o2.asesor_id", "$3", "$4"),
            " FROM seguimiento.oportunidades o
             JOIN seguimiento.oportunidades o2
               ON o2.empresa_id = o.empresa_id AND o2.contacto_id = o.contacto_id AND o2.marca_id = o.marca_id
              AND o2.id <> o.id AND o2.etapa NOT IN ('cliente', 'perdido')
             WHERE o.empresa_id = $1 AND o.id = $2"
        ))
        .bind(empresa.valor())
        .bind(oportunidad.valor())
        .bind(alcance.persona().map(UsuarioId::valor))
        .bind(alcance.incluye_libres())
        .fetch_optional(&mut *tx)
        .await
        .map_err(error_almacen)?;
        Ok(match otra {
            Some((id, visible)) => ErrorGuardar::YaHayUnaAbierta(visible.then(|| OportunidadId::desde(id))),
            None => ErrorGuardar::Almacen(ErrorAlmacen::NoDisponible),
        })
    }

    /// Un intento de crear: en una transacción fijada a la empresa, un solo `WITH` encadenado con el lead (si trae origen), la
    /// oportunidad en `nuevo` con su ingreso, su primera fila de historial y sus tareas de cadencia (con el responsable igual al
    /// asesor); después anota `crear`. Devuelve `None` si el índice único parcial de la 0004 dice que ese contacto ya tiene una
    /// abierta en esa marca (no deja nada); una clave foránea rota (el asesor no es de la empresa) también deshace todo.
    async fn crear_una_vez(
        &self,
        autor: &Autor,
        empresa: EmpresaId,
        nueva: &NuevaOportunidad,
    ) -> Result<Option<OportunidadGuardada>, ErrorGuardar> {
        let canales: Vec<&str> = nueva.tareas.iter().map(|t| t.paso.canal.como_texto()).collect();
        let pasos: Vec<i16> = nueva.tareas.iter().map(|t| i16::from(t.paso.dia)).collect();
        let textos: Vec<&str> = nueva.tareas.iter().map(|t| t.paso.texto).collect();
        let vencen: Vec<OffsetDateTime> = nueva.tareas.iter().map(|t| t.vence_en).collect();
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let creada: Result<FilaCreada, sqlx::Error> = sqlx::query_as(concat!(
            "WITH lead AS (
                 INSERT INTO seguimiento.leads (empresa_id, contacto_id, origen, recibido_en)
                 SELECT $1, $2, $3, $7 WHERE $3::text IS NOT NULL
                 RETURNING id),
             op AS (
                 INSERT INTO seguimiento.oportunidades
                     (empresa_id, contacto_id, marca_id, lead_id, asesor_id, creado_en, actualizado_en)
                 VALUES ($1, $2, $4, (SELECT id FROM lead), $5, $7, $7)
                 RETURNING ",
            columnas_de_oportunidad!(),
            "),
             etapa AS (
                 INSERT INTO seguimiento.oportunidad_etapas (empresa_id, oportunidad_id, etapa, cambiado_por, cambiado_en)
                 SELECT $1, id, 'nuevo', $6, $7 FROM op),
             tareas AS (
                 INSERT INTO seguimiento.tareas
                     (empresa_id, oportunidad_id, responsable_id, canal, paso_cadencia, texto, vence_en)
                 SELECT $1, op.id, $5, t.canal, t.paso, t.texto, t.vence
                 FROM op, unnest($8::text[], $9::smallint[], $10::text[], $11::timestamptz[]) AS t(canal, paso, texto, vence)
                 RETURNING id, paso_cadencia)
             SELECT op.*, ARRAY(SELECT id FROM tareas ORDER BY paso_cadencia) AS tarea_ids FROM op"
        ))
        .bind(empresa.valor())
        .bind(nueva.contacto.valor())
        .bind(nueva.origen.map(|o| o.como_texto()))
        .bind(nueva.marca.valor())
        .bind(nueva.asesor.map(UsuarioId::valor))
        .bind(autor.usuario().map(UsuarioId::valor))
        .bind(nueva.ingreso)
        .bind(canales)
        .bind(pasos)
        .bind(textos)
        .bind(vencen)
        .fetch_one(&mut *tx)
        .await;
        let creada = match creada {
            Ok(c) => c,
            // Ya hay una abierta de ese contacto en esa marca: la transacción se deshace al soltarla.
            Err(e) if es_abierta_repetida(&e) => return Ok(None),
            Err(e) => return Err(error_al_guardar(e)),
        };
        if creada.tarea_ids.len() != nueva.tareas.len() {
            return Err(ErrorGuardar::Almacen(ErrorAlmacen::Interno(
                "seguimiento: la cadencia no quedó completa".into(),
            )));
        }
        let oportunidad = creada.fila.a_oportunidad()?;
        auditoria::anotar(&mut tx, &auditoria::al_crear(autor, empresa, &oportunidad)?).await?;
        tx.commit().await.map_err(error_almacen)?;
        let tareas = nueva
            .tareas
            .iter()
            .zip(creada.tarea_ids)
            .map(|(t, id)| TareaGuardada {
                id: TareaId::desde(id),
                paso_cadencia: Some(t.paso.dia),
                canal: t.paso.canal,
                texto: t.paso.texto.to_owned(),
                vence_en: t.vence_en,
                hecha_en: None,
            })
            .collect();
        Ok(Some(OportunidadGuardada { oportunidad, tareas }))
    }
}

impl GuardarOportunidad for EscrituraSeguimientoPg {
    /// Crea con [`EscrituraSeguimientoPg::crear_una_vez`]. Si ese contacto ya tiene una oportunidad abierta en esa marca (también
    /// la que otro pedido a la vez acaba de crear), responde [`ErrorGuardar::YaHayUnaAbierta`] con el id de la existente solo
    /// si cae dentro del `alcance` de quien pide (018-R19): la de otro asesor existe, pero no se dice cuál es.
    async fn crear(
        &self,
        autor: &Autor,
        empresa: EmpresaId,
        alcance: Alcance,
        nueva: &NuevaOportunidad,
    ) -> Result<OportunidadGuardada, ErrorGuardar> {
        for _ in 0..INTENTOS_DE_CREAR {
            if let Some(creada) = self.crear_una_vez(autor, empresa, nueva).await? {
                return Ok(creada);
            }
            // Ya había una abierta: se dice cuál. Si mientras tanto se cerró, se vuelve a intentar.
            let existente: Option<(Uuid, bool)> = sqlx::query_as(concat!(
                "SELECT id, ",
                alcance_sql!("asesor_id", "$4", "$5"),
                " FROM seguimiento.oportunidades
                 WHERE empresa_id = $1 AND contacto_id = $2 AND marca_id = $3 AND etapa NOT IN ('cliente', 'perdido')"
            ))
            .bind(empresa.valor())
            .bind(nueva.contacto.valor())
            .bind(nueva.marca.valor())
            .bind(alcance.persona().map(UsuarioId::valor))
            .bind(alcance.incluye_libres())
            .fetch_optional(&mut *transaccion_de(&self.pool, empresa).await?)
            .await
            .map_err(error_almacen)?;
            if let Some((id, visible)) = existente {
                return Err(ErrorGuardar::YaHayUnaAbierta(
                    visible.then(|| OportunidadId::desde(id)),
                ));
            }
        }
        Err(ErrorGuardar::Almacen(ErrorAlmacen::Interno(
            "seguimiento: crear no se resolvió tras varios intentos".into(),
        )))
    }

    /// Un solo `UPDATE … RETURNING` que exige la versión y el alcance, y escribe en el mismo `WITH` la fila de historial y lo que
    /// pide cerrar o reabrir: al pasar de abierta a cerrada cancela las tareas pendientes, y al pasar de cerrada a abierta sube
    /// el `ciclo` e inserta la cadencia nueva desde `ahora`. La versión y el motivo solo se tocan si la etapa de verdad cambia
    /// (`CASE WHEN etapa <> $3`; en un `UPDATE`, el lado derecho ve la fila de antes): pedir la misma etapa devuelve lo mismo,
    /// sin historial ni auditoría. Si no toca filas, una lectura dice si no existe (o es ajena) o si la versión cambió. Si
    /// cambió, anota `cambiar_etapa` y, si corresponde, `cancelar_tareas` o `armar_cadencia`.
    async fn mover_de_etapa(
        &self,
        autor: &Autor,
        empresa: EmpresaId,
        alcance: Alcance,
        marcas: &MarcasVisibles,
        oportunidad: OportunidadId,
        movimiento: MovimientoDeEtapa<'_>,
    ) -> Result<Oportunidad, ErrorGuardar> {
        let MovimientoDeEtapa {
            cambio,
            version,
            ahora,
        } = movimiento;
        let persona = alcance.persona().map(UsuarioId::valor);
        let cadencia = cadencia_de(ahora);
        let canales: Vec<&str> = cadencia.iter().map(|t| t.paso.canal.como_texto()).collect();
        let pasos: Vec<i16> = cadencia.iter().map(|t| i16::from(t.paso.dia)).collect();
        let textos: Vec<&str> = cadencia.iter().map(|t| t.paso.texto).collect();
        let vencen: Vec<OffsetDateTime> = cadencia.iter().map(|t| t.vence_en).collect();
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let cambiada: Result<Option<FilaCambioDeEtapa>, sqlx::Error> = sqlx::query_as(concat!(
            "WITH cambiada AS (
                 UPDATE seguimiento.oportunidades SET
                     etapa = $3,
                     motivo_perdida = CASE WHEN etapa = $3 THEN motivo_perdida ELSE $4 END,
                     version = CASE WHEN etapa <> $3 THEN version + 1 ELSE version END,
                     ciclo = CASE WHEN etapa IN ('cliente', 'perdido') AND $3 NOT IN ('cliente', 'perdido')
                                  THEN ciclo + 1 ELSE ciclo END,
                     actualizado_en = CASE WHEN etapa <> $3 THEN now() ELSE actualizado_en END
                 WHERE empresa_id = $1 AND id = $2 AND version = $5 AND ($6::uuid IS NULL OR asesor_id = $6)
                   AND ", marcas_sql!("marca_id", "$13"), "
                 RETURNING ",
            columnas_de_oportunidad!(),
            ", ciclo, old.etapa AS etapa_antes),
             historial AS (
                 INSERT INTO seguimiento.oportunidad_etapas (empresa_id, oportunidad_id, etapa, cambiado_por)
                 SELECT $1, id, etapa, $7 FROM cambiada WHERE etapa <> etapa_antes),
             cancelada AS (
                 UPDATE seguimiento.tareas t SET cancelada_en = $12
                 FROM cambiada c
                 WHERE t.empresa_id = $1 AND t.oportunidad_id = c.id AND t.hecha_en IS NULL AND t.cancelada_en IS NULL
                   AND c.etapa IN ('cliente', 'perdido') AND c.etapa_antes NOT IN ('cliente', 'perdido')
                 RETURNING t.id),
             rearmada AS (
                 INSERT INTO seguimiento.tareas
                     (empresa_id, oportunidad_id, responsable_id, canal, paso_cadencia, texto, vence_en, ciclo)
                 SELECT $1, c.id, c.asesor_id, t.canal, t.paso, t.texto, t.vence, c.ciclo
                 FROM cambiada c,
                      unnest($8::text[], $9::smallint[], $10::text[], $11::timestamptz[]) AS t(canal, paso, texto, vence)
                 WHERE c.etapa NOT IN ('cliente', 'perdido') AND c.etapa_antes IN ('cliente', 'perdido')
                 RETURNING id)
             SELECT c.*, (SELECT count(*) FROM cancelada) AS canceladas, (SELECT count(*) FROM rearmada) AS armadas
             FROM cambiada c"
        ))
        .bind(empresa.valor())
        .bind(oportunidad.valor())
        .bind(cambio.etapa().como_texto())
        .bind(cambio.motivo())
        .bind(version.0)
        .bind(persona)
        .bind(autor.usuario().map(UsuarioId::valor))
        .bind(canales)
        .bind(pasos)
        .bind(textos)
        .bind(vencen)
        .bind(ahora)
        .bind(marcas.como_filtro())
        .fetch_optional(&mut *tx)
        .await;
        let cambiada = match cambiada {
            Ok(c) => c,
            // Reabrir una cerrada choca si ya hay otra abierta de ese contacto en esa marca (0004).
            Err(e) if es_abierta_repetida(&e) => {
                drop(tx);
                return Err(self.otra_abierta(empresa, alcance, oportunidad).await?);
            }
            Err(e) => return Err(error_al_guardar(e)),
        };
        let Some(c) = cambiada else {
            let existe = existe_visible(&mut tx, empresa, oportunidad, persona, false, marcas).await?;
            tx.commit().await.map_err(error_almacen)?;
            return Err(if existe {
                ErrorGuardar::ConflictoVersion
            } else {
                ErrorGuardar::NoExiste
            });
        };
        let nueva = c.fila.a_oportunidad()?;
        let antes = etapa_de(&c.etapa_antes)?;
        if let Some(evento) = auditoria::al_mover_de_etapa(autor, empresa, &nueva, antes)? {
            auditoria::anotar(&mut tx, &evento).await?;
        }
        if c.canceladas > 0 {
            let evento = auditoria::al_cancelar_tareas(autor, empresa, &nueva, c.canceladas)?;
            auditoria::anotar(&mut tx, &evento).await?;
        }
        if c.armadas > 0 {
            let evento = auditoria::al_armar_cadencia(autor, empresa, &nueva, c.armadas)?;
            auditoria::anotar(&mut tx, &evento).await?;
        }
        tx.commit().await.map_err(error_almacen)?;
        Ok(nueva)
    }

    /// Un solo `UPDATE … RETURNING` que exige la versión, el alcance y que el asesor nuevo vea la marca de la oportunidad
    /// (`$8`, nulo si ve todas; 028-R7), y en el mismo `WITH` pasa las tareas pendientes al nuevo asesor. La versión solo sube si
    /// el asesor de verdad cambia. Si no toca filas, lecturas dicen por qué: no existe o es de una marca que quien actúa no ve
    /// (404), la ve quien actúa pero no el asesor nuevo ([`ErrorGuardar::AsesorNoVeLaMarca`], 422) o cambió la versión (409).
    /// Si cambió, anota `cambiar_asesor`; una clave foránea rota (no es de la empresa) deshace todo.
    async fn cambiar_asesor(
        &self,
        autor: &Autor,
        empresa: EmpresaId,
        alcance: Alcance,
        marcas: &MarcasVisibles,
        oportunidad: OportunidadId,
        cambio: CambioDeAsesor,
    ) -> Result<Oportunidad, ErrorGuardar> {
        let CambioDeAsesor {
            asesor,
            marcas_del_asesor,
            version,
        } = cambio;
        let persona = alcance.persona().map(UsuarioId::valor);
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let cambiada: Option<FilaCambioDeAsesor> = sqlx::query_as(concat!(
            "WITH cambiada AS (
                 UPDATE seguimiento.oportunidades SET
                     asesor_id = $3,
                     version = CASE WHEN asesor_id IS DISTINCT FROM $3 THEN version + 1 ELSE version END,
                     actualizado_en = CASE WHEN asesor_id IS DISTINCT FROM $3 THEN now() ELSE actualizado_en END
                 WHERE empresa_id = $1 AND id = $2 AND version = $4
                   AND ", alcance_sql!("asesor_id", "$5", "$6"), "
                   AND ", marcas_sql!("marca_id", "$7"), "
                   AND ", marcas_sql!("marca_id", "$8"), "
                 RETURNING ",
            columnas_de_oportunidad!(),
            ", old.asesor_id AS asesor_antes),
             tareas AS (
                 UPDATE seguimiento.tareas t SET responsable_id = $3
                 FROM cambiada c
                 WHERE t.empresa_id = $1 AND t.oportunidad_id = c.id AND t.hecha_en IS NULL AND t.cancelada_en IS NULL
                   AND c.asesor_id IS DISTINCT FROM c.asesor_antes)
             SELECT * FROM cambiada"
        ))
        .bind(empresa.valor())
        .bind(oportunidad.valor())
        .bind(asesor.map(UsuarioId::valor))
        .bind(version.0)
        .bind(persona)
        .bind(alcance.incluye_libres())
        .bind(marcas.como_filtro())
        .bind(marcas_del_asesor.como_filtro())
        .fetch_optional(&mut *tx)
        .await
        .map_err(error_al_guardar)?;
        let Some(c) = cambiada else {
            let libres = alcance.incluye_libres();
            let existe = existe_visible(&mut tx, empresa, oportunidad, persona, libres, marcas).await?;
            let la_ve_el_asesor = existe
                && existe_visible(&mut tx, empresa, oportunidad, persona, libres, &marcas_del_asesor).await?;
            tx.commit().await.map_err(error_almacen)?;
            return Err(match (existe, la_ve_el_asesor) {
                (false, _) => ErrorGuardar::NoExiste,
                (true, false) => ErrorGuardar::AsesorNoVeLaMarca,
                (true, true) => ErrorGuardar::ConflictoVersion,
            });
        };
        let nueva = c.fila.a_oportunidad()?;
        if let Some(evento) =
            auditoria::al_cambiar_asesor(autor, empresa, &nueva, c.asesor_antes.map(UsuarioId::desde))?
        {
            auditoria::anotar(&mut tx, &evento).await?;
        }
        tx.commit().await.map_err(error_almacen)?;
        Ok(nueva)
    }
}

/// ¿La oportunidad existe en la empresa y la ven ese alcance y esas marcas? Se usa solo cuando un `UPDATE` no tocó filas, para
/// decir si fue porque no existe, o es de otra marca (404), o porque la versión cambió (409).
async fn existe_visible(
    tx: &mut sqlx::PgConnection,
    empresa: EmpresaId,
    oportunidad: OportunidadId,
    persona: Option<Uuid>,
    incluye_libres: bool,
    marcas: &MarcasVisibles,
) -> Result<bool, ErrorAlmacen> {
    sqlx::query_scalar(concat!(
        "SELECT EXISTS (SELECT 1 FROM seguimiento.oportunidades
                        WHERE empresa_id = $1 AND id = $2 AND ",
        alcance_sql!("asesor_id", "$3", "$4"),
        " AND ",
        marcas_sql!("marca_id", "$5"),
        ")"
    ))
    .bind(empresa.valor())
    .bind(oportunidad.valor())
    .bind(persona)
    .bind(incluye_libres)
    .bind(marcas.como_filtro())
    .fetch_one(tx)
    .await
    .map_err(error_almacen)
}

impl GuardarTarea for EscrituraSeguimientoPg {
    /// Un solo `UPDATE … RETURNING` que pone `hecha_en` solo si todavía no la tiene y no está cancelada (`COALESCE`: dos a la vez dejan la hora de
    /// la primera) y exige que la oportunidad de la tarea sea visible para ese alcance. Devuelve también la hora de antes y los
    /// pasos de cadencia hechos de la oportunidad. Si no hay fila, la tarea no existe. Anota `hacer_tarea` solo si cambió.
    async fn marcar_hecha(
        &self,
        autor: &Autor,
        empresa: EmpresaId,
        alcance: Alcance,
        marcas: &MarcasVisibles,
        tarea: TareaId,
        ahora: OffsetDateTime,
    ) -> Result<TareaHecha, ErrorGuardar> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let hecha: Option<FilaTareaHecha> = sqlx::query_as(concat!(
            "WITH hecha AS (
                 UPDATE seguimiento.tareas t SET hecha_en = COALESCE(t.hecha_en, $3)
                 FROM seguimiento.oportunidades o
                 WHERE t.empresa_id = $1 AND t.id = $2 AND o.empresa_id = t.empresa_id AND o.id = t.oportunidad_id
                   AND ($4::uuid IS NULL OR o.asesor_id = $4) AND t.cancelada_en IS NULL
                   AND ", marcas_sql!("o.marca_id", "$5"), "
                 RETURNING t.id, t.oportunidad_id, t.ciclo, t.paso_cadencia, t.canal, t.texto, t.vence_en, t.hecha_en,
                           old.hecha_en AS hecha_antes)
             SELECT h.*,
                    (SELECT count(*) FROM seguimiento.tareas x
                     WHERE x.empresa_id = $1 AND x.oportunidad_id = h.oportunidad_id AND x.paso_cadencia IS NOT NULL
                       AND x.ciclo = h.ciclo AND (x.hecha_en IS NOT NULL OR x.id = h.id)) AS intentos
             FROM hecha h"
        ))
        .bind(empresa.valor())
        .bind(tarea.valor())
        .bind(ahora)
        .bind(alcance.persona().map(UsuarioId::valor))
        .bind(marcas.como_filtro())
        .fetch_optional(&mut *tx)
        .await
        .map_err(error_al_guardar)?;
        let Some(h) = hecha else {
            // No hay fila: o no existe (o es ajena), o está cancelada porque se cerró su oportunidad.
            let cancelada: bool = sqlx::query_scalar(concat!(
                "SELECT EXISTS (
                     SELECT 1 FROM seguimiento.tareas t
                     JOIN seguimiento.oportunidades o ON o.empresa_id = t.empresa_id AND o.id = t.oportunidad_id
                     WHERE t.empresa_id = $1 AND t.id = $2 AND t.cancelada_en IS NOT NULL
                       AND ($3::uuid IS NULL OR o.asesor_id = $3) AND ",
                marcas_sql!("o.marca_id", "$4"),
                ")"
            ))
            .bind(empresa.valor())
            .bind(tarea.valor())
            .bind(alcance.persona().map(UsuarioId::valor))
            .bind(marcas.como_filtro())
            .fetch_one(&mut *tx)
            .await
            .map_err(error_almacen)?;
            tx.commit().await.map_err(error_almacen)?;
            return Err(if cancelada {
                ErrorGuardar::TareaCancelada
            } else {
                ErrorGuardar::NoExiste
            });
        };
        if h.hecha_antes.is_none() {
            auditoria::anotar(&mut tx, &auditoria::al_hacer_tarea(autor, empresa, h.id)?).await?;
        }
        tx.commit().await.map_err(error_almacen)?;
        Ok(TareaHecha {
            tarea: TareaGuardada {
                id: TareaId::desde(h.id),
                paso_cadencia: h.paso_cadencia.and_then(|p| u8::try_from(p).ok()),
                canal: canal_de(&h.canal)?,
                texto: h.texto,
                vence_en: h.vence_en,
                hecha_en: h.hecha_en,
            },
            oportunidad: OportunidadId::desde(h.oportunidad_id),
            intentos: h.intentos,
        })
    }
}

impl GuardarInteraccion for EscrituraSeguimientoPg {
    /// Un solo `WITH`: lee la oportunidad visible, marca `atendido_en` solo si es de una persona y todavía no lo tiene
    /// (`atendido_en IS NULL`: dos primeras a la vez dejan una sola ganadora, la otra espera el candado de la fila y ya
    /// no lo encuentra vacío) e inserta la interacción. Si no hay oportunidad visible, no devuelve filas. Anota `registrar` y,
    /// si marcó la atención, `atender`.
    async fn registrar(
        &self,
        autor: &Autor,
        empresa: EmpresaId,
        alcance: Alcance,
        marcas: &MarcasVisibles,
        nueva: &NuevaInteraccion,
        ahora: OffsetDateTime,
    ) -> Result<InteraccionGuardada, ErrorGuardar> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let escrita: Option<(Uuid, OffsetDateTime, bool)> = sqlx::query_as(concat!(
            "WITH op AS (
                 SELECT id, contacto_id FROM seguimiento.oportunidades
                 WHERE empresa_id = $1 AND id = $2 AND ($3::uuid IS NULL OR asesor_id = $3)
                   AND ", marcas_sql!("marca_id", "$10"), "),
             atendida AS (
                 UPDATE seguimiento.oportunidades SET atendido_en = $9, actualizado_en = $9
                 WHERE empresa_id = $1 AND id = $2 AND atendido_en IS NULL AND $8 AND EXISTS (SELECT 1 FROM op)
                 RETURNING id),
             nueva AS (
                 INSERT INTO seguimiento.interacciones
                     (empresa_id, contacto_id, oportunidad_id, autor_tipo, autor_id, tipo, texto, creado_en)
                 SELECT $1, op.contacto_id, op.id, $4, $5, $6, $7, $9 FROM op
                 RETURNING id, creado_en)
             SELECT nueva.id, nueva.creado_en, EXISTS (SELECT 1 FROM atendida) AS marco FROM nueva"
        ))
        .bind(empresa.valor())
        .bind(nueva.oportunidad.valor())
        .bind(alcance.persona().map(UsuarioId::valor))
        .bind(nueva.autor.como_texto())
        .bind(nueva.autor.persona().map(UsuarioId::valor))
        .bind(nueva.tipo.como_texto())
        .bind(nueva.texto.como_texto())
        .bind(nueva.marca_atencion())
        .bind(ahora)
        .bind(marcas.como_filtro())
        .fetch_optional(&mut *tx)
        .await
        .map_err(error_al_guardar)?;
        let (id, creado_en, marco_atencion) = escrita.ok_or(ErrorGuardar::NoExiste)?;
        let evento =
            auditoria::al_registrar_interaccion(autor, empresa, id, nueva.oportunidad.valor(), nueva.tipo)?;
        auditoria::anotar(&mut tx, &evento).await?;
        if marco_atencion {
            auditoria::anotar(
                &mut tx,
                &auditoria::al_atender(autor, empresa, nueva.oportunidad.valor())?,
            )
            .await?;
        }
        tx.commit().await.map_err(error_almacen)?;
        Ok(InteraccionGuardada {
            creado_en,
            marco_atencion,
        })
    }
}

impl RegistrarAuditoria for EscrituraSeguimientoPg {
    /// Guarda un evento suelto de una empresa en `seguimiento.auditoria`, en su propia transacción, con
    /// [`plataforma::auditoria::registrar_suelto`].
    async fn registrar(&self, evento: &EventoAuditoria) -> Result<(), ErrorAlmacen> {
        plataforma::auditoria::registrar_suelto(&self.pool, auditoria::SQL_INSERTAR, evento).await
    }
}
