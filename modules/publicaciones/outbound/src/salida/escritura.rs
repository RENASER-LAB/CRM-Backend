//! El lado de los comandos de aprobar y publicar en PostgreSQL (spec 023): cargar la pieza, decidir (estado, revisión, destinos y
//! auditoría en UNA transacción corta, 023-R1, R2, R4 y R9), fijar y mover destinos, las reglas y si un comando ya se hizo en el
//! pedido en curso (023-R15). Cada transacción va fijada a su empresa ([`transaccion_de`]). Implementa [`CargarSalida`],
//! [`DecidirPublicacion`], [`GuardarDestinos`], [`GuardarReglasAprobacion`], [`ComandoRepetido`] y, por [`ReglasRedPg`],
//! [`CargarReglaRed`].

use super::filas::{FilaDestino, SQL_DESTINOS};
use crate::reglas_red::ReglasRedPg;
use kernel::{EmpresaId, ErrorAlmacen, EventoAuditoria, MarcaId};
use plataforma::auditoria::{id_de_pedido, id_del_cliente, insertar};
use plataforma::bd::{error_almacen, transaccion_de, viola_unica};
use plataforma::sql_insertar_auditoria;
use publicaciones_application::ports::outbound::{
    Aprobacion, CargarReglaRed, CargarSalida, ComandoRepetido, DecidirPublicacion, DestinoGuardado,
    Devolucion, ErrorDecidir, ErrorDestinos, FijarDestinos, GuardarDestinos, GuardarReglasAprobacion,
    Movimiento, PiezaParaDecidir, PublicacionId, RevisionNueva, vistos_coinciden,
};
use publicaciones_domain::{Decision, Estado, Formato, Plataforma, ReglaRed, ReglasAprobacion};
use sqlx::{PgPool, Postgres, Transaction};
use time::OffsetDateTime;
use uuid::Uuid;

/// La fila de auditoría de este módulo.
const SQL_AUDITORIA: &str = sql_insertar_auditoria!("publicaciones");

/// La pieza con lo que se valida para salir: cuántos hashtags y, por lámina, si tiene imagen.
const SQL_PIEZA: &str =
    "SELECT p.estado, p.autor_id, p.marca_id, p.formato, p.titulo, p.texto, p.enviada_a_aprobar_en,
        (SELECT count(*) FROM publicaciones.publicacion_hashtags h
          WHERE h.empresa_id = p.empresa_id AND h.publicacion_id = p.id) AS hashtags,
        (SELECT coalesce(array_agg(l.archivo_id IS NOT NULL ORDER BY l.orden), '{}')
           FROM publicaciones.publicacion_laminas l
          WHERE l.empresa_id = p.empresa_id AND l.publicacion_id = p.id) AS laminas
    FROM publicaciones.publicaciones p WHERE p.empresa_id = $1 AND p.id = $2";

/// Las reglas guardadas de la empresa.
const SQL_REVISAR_TODO: &str =
    "SELECT revisar_todo FROM publicaciones.aprobacion_reglas WHERE empresa_id = $1";
const SQL_FORMATOS: &str =
    "SELECT formato, requiere FROM publicaciones.aprobacion_formatos WHERE empresa_id = $1";

/// La decisión solo si seguía por aprobar: si no toca fila, otra decisión llegó antes.
const SQL_DECIDIR: &str = "UPDATE publicaciones.publicaciones SET estado = $3
    WHERE empresa_id = $1 AND id = $2 AND estado = 'por_aprobar'";

/// La revisión; una sola por envío (índice único por `enviada_en`).
const SQL_REVISION: &str = "INSERT INTO publicaciones.publicacion_revisiones
    (empresa_id, publicacion_id, revisor_id, decision, nota, enviada_en, decidida_en) VALUES ($1, $2, $3, $4, $5, $6, $7)";
const UNICA_POR_ENVIO: &str = "publicacion_revisiones_una_por_envio";

/// Al aprobar: los que se quitan, cancelados; los programados que quedan, a su hora y libres para salir desde la decisión (sin
/// revisión, al salir directo, desde ahora).
const SQL_QUITAR: &str =
    "UPDATE publicaciones.publicacion_destinos SET estado = 'cancelada', actualizado_en = now()
    WHERE empresa_id = $1 AND publicacion_id = $2 AND id = ANY($3) AND estado = 'programada'";
const SQL_LIBERAR: &str = "UPDATE publicaciones.publicacion_destinos
    SET programada_para = $3, aprobada_en = coalesce($4, now()), actualizado_en = now()
    WHERE empresa_id = $1 AND publicacion_id = $2 AND estado = 'programada'";

/// Al devolver: lo que no salió, cancelado.
const SQL_CANCELAR_PENDIENTES: &str =
    "UPDATE publicaciones.publicacion_destinos SET estado = 'cancelada', actualizado_en = now()
    WHERE empresa_id = $1 AND publicacion_id = $2 AND estado IN ('programada', 'reintento')";

/// El estado de la publicación, bloqueado hasta el final de la transacción.
const SQL_ESTADO: &str =
    "SELECT estado FROM publicaciones.publicaciones WHERE empresa_id = $1 AND id = $2 FOR UPDATE";

/// Fijar: los programados que ya no se piden, cancelados; los pedidos, programados a la hora (reutiliza la fila cancelada).
const SQL_CANCELAR_NO_PEDIDOS: &str =
    "UPDATE publicaciones.publicacion_destinos SET estado = 'cancelada', actualizado_en = now()
    WHERE empresa_id = $1 AND publicacion_id = $2 AND estado = 'programada'
      AND (canal_id, ubicacion) NOT IN (SELECT c, u FROM UNNEST($3::uuid[], $4::text[]) AS d (c, u))";
const SQL_FIJAR: &str = "INSERT INTO publicaciones.publicacion_destinos
        (empresa_id, publicacion_id, canal_id, ubicacion, estado, programada_para)
    SELECT $1, $2, c, u, 'programada', $5 FROM UNNEST($3::uuid[], $4::text[]) AS d (c, u)
    ON CONFLICT ON CONSTRAINT publicacion_destinos_unico DO UPDATE
        SET estado = 'programada', programada_para = EXCLUDED.programada_para, actualizado_en = now()
        WHERE publicacion_destinos.estado IN ('programada', 'cancelada')";

/// Mover un destino solo si seguía en `desde`. Volver a `programada` (reintento a mano) pone los intentos en cero y borra el error.
const SQL_MOVER: &str = "UPDATE publicaciones.publicacion_destinos
    SET estado = $5, programada_para = coalesce($6, programada_para), actualizado_en = now(),
        intentos = CASE WHEN $5 = 'programada' THEN 0 ELSE intentos END,
        error = CASE WHEN $5 = 'programada' THEN NULL ELSE error END,
        siguiente_intento_en = CASE WHEN $5 = 'programada' THEN NULL ELSE siguiente_intento_en END
    WHERE empresa_id = $1 AND publicacion_id = $2 AND id = $3 AND estado = $4
    RETURNING id, canal_id, ubicacion, estado, programada_para";

/// Las reglas: una fila por formato y una por empresa, que se crean o cambian.
const SQL_FORMATO: &str =
    "INSERT INTO publicaciones.aprobacion_formatos (empresa_id, formato, requiere) VALUES ($1, $2, $3)
    ON CONFLICT ON CONSTRAINT aprobacion_formatos_pk DO UPDATE SET requiere = EXCLUDED.requiere";
const SQL_REVISAR: &str =
    "INSERT INTO publicaciones.aprobacion_reglas (empresa_id, revisar_todo) VALUES ($1, $2)
    ON CONFLICT ON CONSTRAINT aprobacion_reglas_pk DO UPDATE SET revisar_todo = EXCLUDED.revisar_todo";

/// ¿Ya está esta acción sobre esta entidad con el id del pedido en curso?
const SQL_YA_HECHO: &str = "SELECT EXISTS (SELECT 1 FROM publicaciones.auditoria
    WHERE empresa_id = $1 AND accion = $2 AND entidad_id = $3 AND id_pedido = $4)";

/// Los comandos de salida sobre PostgreSQL.
#[derive(Clone)]
pub struct EscrituraSalidaPg {
    pool: PgPool,
    reglas_red: ReglasRedPg,
}

impl EscrituraSalidaPg {
    /// Comparte el pool con ReglasRedPg para validar y guardar cada decisión.
    pub fn nuevo(pool: PgPool) -> Self {
        Self {
            reglas_red: ReglasRedPg::nuevo(pool.clone()),
            pool,
        }
    }
}

/// La pieza tal como sale de [`SQL_PIEZA`].
#[derive(sqlx::FromRow)]
struct FilaPieza {
    estado: String,
    autor_id: Uuid,
    marca_id: Uuid,
    formato: String,
    titulo: String,
    texto: String,
    enviada_a_aprobar_en: Option<OffsetDateTime>,
    hashtags: i64,
    laminas: Vec<bool>,
}

/// Un texto de la base que no es un estado conocido: la base lo impide con su CHECK.
fn corrupto(que: &str) -> ErrorAlmacen {
    ErrorAlmacen::Interno(format!("{que} desconocido en la base"))
}

/// Los destinos de la publicación, dentro de la transacción.
async fn destinos_en(
    tx: &mut Transaction<'static, Postgres>,
    empresa: EmpresaId,
    publicacion: PublicacionId,
) -> Result<Vec<DestinoGuardado>, ErrorAlmacen> {
    let filas: Vec<FilaDestino> = sqlx::query_as(SQL_DESTINOS)
        .bind(empresa.valor())
        .bind(publicacion.valor())
        .fetch_all(&mut **tx)
        .await
        .map_err(error_almacen)?;
    filas.into_iter().map(FilaDestino::a_guardado).collect()
}

/// Guarda la revisión; si ya hay una de ese envío, otra decisión ganó.
async fn guardar_revision(
    tx: &mut Transaction<'static, Postgres>,
    empresa: EmpresaId,
    publicacion: PublicacionId,
    r: &RevisionNueva,
    decision: Decision,
    nota: Option<&str>,
) -> Result<(), ErrorDecidir> {
    sqlx::query(SQL_REVISION)
        .bind(empresa.valor())
        .bind(publicacion.valor())
        .bind(r.revisor.valor())
        .bind(decision.como_texto())
        .bind(nota)
        .bind(r.enviada_en)
        .bind(r.decidida_en)
        .execute(&mut **tx)
        .await
        .map_err(|e| {
            if viola_unica(&e, UNICA_POR_ENVIO) {
                ErrorDecidir::YaDecidida
            } else {
                ErrorDecidir::Almacen(error_almacen(e))
            }
        })?;
    Ok(())
}

/// Cambia el estado de la publicación solo si seguía por aprobar; si no, otra decisión ganó.
async fn decidir_estado(
    tx: &mut Transaction<'static, Postgres>,
    empresa: EmpresaId,
    publicacion: PublicacionId,
    hacia: Estado,
) -> Result<(), ErrorDecidir> {
    let n = sqlx::query(SQL_DECIDIR)
        .bind(empresa.valor())
        .bind(publicacion.valor())
        .bind(hacia.como_texto())
        .execute(&mut **tx)
        .await
        .map_err(error_almacen)?
        .rows_affected();
    if n == 0 {
        Err(ErrorDecidir::YaDecidida)
    } else {
        Ok(())
    }
}

/// Deja la auditoría del comando dentro de la transacción.
async fn auditar(
    tx: &mut Transaction<'static, Postgres>,
    evento: &EventoAuditoria,
) -> Result<(), ErrorAlmacen> {
    insertar(tx, SQL_AUDITORIA, evento).await
}

impl CargarSalida for EscrituraSalidaPg {
    /// La pieza con [`SQL_PIEZA`] y sus destinos, en una transacción fijada a la empresa.
    async fn pieza(
        &self,
        empresa: EmpresaId,
        publicacion: PublicacionId,
    ) -> Result<Option<PiezaParaDecidir>, ErrorAlmacen> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let fila: Option<FilaPieza> = sqlx::query_as(SQL_PIEZA)
            .bind(empresa.valor())
            .bind(publicacion.valor())
            .fetch_optional(&mut *tx)
            .await
            .map_err(error_almacen)?;
        let Some(f) = fila else {
            return Ok(None);
        };
        let destinos = destinos_en(&mut tx, empresa, publicacion).await?;
        tx.commit().await.map_err(error_almacen)?;
        Ok(Some(PiezaParaDecidir {
            estado: Estado::desde_texto(&f.estado).map_err(|_| corrupto("estado"))?,
            autor: kernel::UsuarioId::desde(f.autor_id),
            marca: MarcaId::desde(f.marca_id),
            formato: f.formato,
            titulo: f.titulo,
            texto: f.texto,
            hashtags: usize::try_from(f.hashtags).unwrap_or(0),
            laminas_con_imagen: f.laminas,
            enviada_a_aprobar_en: f.enviada_a_aprobar_en,
            destinos,
        }))
    }

    /// Las reglas con lo guardado; sin filas, las iniciales.
    async fn reglas(&self, empresa: EmpresaId) -> Result<ReglasAprobacion, ErrorAlmacen> {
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
        ReglasAprobacion::desde_guardado(revisar, filas.iter().map(|(f, r)| (f.as_str(), *r)))
            .map_err(|_| corrupto("formato"))
    }
}

impl DecidirPublicacion for EscrituraSalidaPg {
    /// En una transacción: el estado (solo si seguía por aprobar), la revisión, lo que vio la persona, los destinos quitados y los que quedan a su
    /// hora, y la auditoría. Si algo falla, nada queda.
    async fn aprobar(&self, a: Aprobacion) -> Result<Vec<DestinoGuardado>, ErrorDecidir> {
        let mut tx = transaccion_de(&self.pool, a.empresa).await?;
        decidir_estado(&mut tx, a.empresa, a.publicacion, Estado::Aprobada).await?;
        if let Some(r) = &a.revision {
            guardar_revision(&mut tx, a.empresa, a.publicacion, r, Decision::Aprobada, None).await?;
        }
        if a.vistos.is_some() {
            let actuales = destinos_en(&mut tx, a.empresa, a.publicacion).await?;
            if !vistos_coinciden(a.vistos.as_deref(), &actuales) {
                return Err(ErrorDecidir::DestinosCambiados);
            }
        }
        let quitar: Vec<Uuid> = a.quitar.iter().map(|d| d.valor()).collect();
        sqlx::query(SQL_QUITAR)
            .bind(a.empresa.valor())
            .bind(a.publicacion.valor())
            .bind(&quitar)
            .execute(&mut *tx)
            .await
            .map_err(error_almacen)?;
        let decidida = a.revision.as_ref().map(|r| r.decidida_en);
        sqlx::query(SQL_LIBERAR)
            .bind(a.empresa.valor())
            .bind(a.publicacion.valor())
            .bind(a.programada_para)
            .bind(decidida)
            .execute(&mut *tx)
            .await
            .map_err(error_almacen)?;
        let destinos = destinos_en(&mut tx, a.empresa, a.publicacion).await?;
        if !a.destinos_coinciden(&destinos) {
            return Err(ErrorDecidir::DestinosCambiados);
        }
        auditar(&mut tx, &a.auditoria).await?;
        tx.commit().await.map_err(error_almacen)?;
        Ok(destinos)
    }

    /// En una transacción: el estado (solo si seguía por aprobar), la revisión con su nota, lo que no salió cancelado y la
    /// auditoría.
    async fn devolver(&self, d: Devolucion) -> Result<Vec<DestinoGuardado>, ErrorDecidir> {
        let mut tx = transaccion_de(&self.pool, d.empresa).await?;
        decidir_estado(&mut tx, d.empresa, d.publicacion, Estado::ConCambios).await?;
        guardar_revision(
            &mut tx,
            d.empresa,
            d.publicacion,
            &d.revision,
            Decision::Devuelta,
            Some(d.nota.como_texto()),
        )
        .await?;
        sqlx::query(SQL_CANCELAR_PENDIENTES)
            .bind(d.empresa.valor())
            .bind(d.publicacion.valor())
            .execute(&mut *tx)
            .await
            .map_err(error_almacen)?;
        auditar(&mut tx, &d.auditoria).await?;
        let destinos = destinos_en(&mut tx, d.empresa, d.publicacion).await?;
        tx.commit().await.map_err(error_almacen)?;
        Ok(destinos)
    }
}

impl GuardarDestinos for EscrituraSalidaPg {
    /// Con la publicación bloqueada y solo si espera (por aprobar o con cambios): comprueba lo que vio la persona, cancela lo
    /// que ya no se pide y programa lo pedido, con su auditoría.
    async fn fijar(&self, f: FijarDestinos) -> Result<Vec<DestinoGuardado>, ErrorDestinos> {
        let mut tx = transaccion_de(&self.pool, f.empresa).await?;
        let estado: Option<String> = sqlx::query_scalar(SQL_ESTADO)
            .bind(f.empresa.valor())
            .bind(f.publicacion.valor())
            .fetch_optional(&mut *tx)
            .await
            .map_err(error_almacen)?;
        let estado = Estado::desde_texto(estado.as_deref().unwrap_or("")).map_err(|_| corrupto("estado"))?;
        if ya_hecho_en(&mut tx, f.empresa, f.auditoria.accion(), f.publicacion.valor()).await? {
            let destinos = destinos_en(&mut tx, f.empresa, f.publicacion).await?;
            tx.commit().await.map_err(error_almacen)?;
            return Ok(destinos);
        }
        if !matches!(estado, Estado::PorAprobar | Estado::ConCambios) {
            return Err(ErrorDestinos::EstadoDePublicacion(estado.como_texto()));
        }
        if f.vistos.is_some() {
            let actuales = destinos_en(&mut tx, f.empresa, f.publicacion).await?;
            if !vistos_coinciden(f.vistos.as_deref(), &actuales) {
                return Err(ErrorDestinos::DestinosCambiados);
            }
        }
        let canales: Vec<Uuid> = f.destinos.iter().map(|d| d.canal.valor()).collect();
        let ubicaciones: Vec<&str> = f.destinos.iter().map(|d| d.ubicacion.como_texto()).collect();
        sqlx::query(SQL_CANCELAR_NO_PEDIDOS)
            .bind(f.empresa.valor())
            .bind(f.publicacion.valor())
            .bind(&canales)
            .bind(&ubicaciones)
            .execute(&mut *tx)
            .await
            .map_err(error_almacen)?;
        sqlx::query(SQL_FIJAR)
            .bind(f.empresa.valor())
            .bind(f.publicacion.valor())
            .bind(&canales)
            .bind(&ubicaciones)
            .bind(f.programada_para)
            .execute(&mut *tx)
            .await
            .map_err(error_almacen)?;
        auditar(&mut tx, &f.auditoria).await?;
        let destinos = destinos_en(&mut tx, f.empresa, f.publicacion).await?;
        tx.commit().await.map_err(error_almacen)?;
        Ok(destinos)
    }

    /// Mueve el destino solo si seguía en `desde`, con su auditoría; si no, `Cambiado`.
    async fn mover(&self, m: Movimiento) -> Result<DestinoGuardado, ErrorDestinos> {
        let mut tx = transaccion_de(&self.pool, m.empresa).await?;
        let fila: Option<FilaDestino> = sqlx::query_as(SQL_MOVER)
            .bind(m.empresa.valor())
            .bind(m.publicacion.valor())
            .bind(m.destino.valor())
            .bind(m.desde.como_texto())
            .bind(m.hacia.como_texto())
            .bind(m.programada_para)
            .fetch_optional(&mut *tx)
            .await
            .map_err(error_almacen)?;
        let movido = fila.ok_or(ErrorDestinos::Cambiado)?.a_guardado()?;
        auditar(&mut tx, &m.auditoria).await?;
        tx.commit().await.map_err(error_almacen)?;
        Ok(movido)
    }
}

impl GuardarReglasAprobacion for EscrituraSalidaPg {
    /// Conserva el pedido identificado sin crear filas de reglas para los valores iniciales.
    async fn registrar_sin_cambio(&self, evento: EventoAuditoria) -> Result<(), ErrorAlmacen> {
        if id_del_cliente().is_none() {
            return Ok(());
        }
        let tx = transaccion_de(&self.pool, evento.empresa()).await?;
        confirmar_regla(tx, &evento).await
    }

    /// Crea o cambia la fila del formato, con su auditoría.
    async fn fijar_formato(
        &self,
        empresa: EmpresaId,
        formato: &'static str,
        requiere: bool,
        auditoria: EventoAuditoria,
    ) -> Result<(), ErrorAlmacen> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        sqlx::query(SQL_FORMATO)
            .bind(empresa.valor())
            .bind(formato)
            .bind(requiere)
            .execute(&mut *tx)
            .await
            .map_err(error_almacen)?;
        confirmar_regla(tx, &auditoria).await
    }

    /// Crea o cambia el interruptor «Revisar todo», con su auditoría.
    async fn fijar_revisar_todo(
        &self,
        empresa: EmpresaId,
        activo: bool,
        auditoria: EventoAuditoria,
    ) -> Result<(), ErrorAlmacen> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        sqlx::query(SQL_REVISAR)
            .bind(empresa.valor())
            .bind(activo)
            .execute(&mut *tx)
            .await
            .map_err(error_almacen)?;
        confirmar_regla(tx, &auditoria).await
    }
}

/// Comprueba el pedido dentro de la transacción que bloqueó la publicación o la regla. Así dos copias se ven en orden.
async fn ya_hecho_en(
    tx: &mut Transaction<'static, Postgres>,
    empresa: EmpresaId,
    accion: &'static str,
    entidad: Uuid,
) -> Result<bool, ErrorAlmacen> {
    let Some(pedido) = id_de_pedido() else {
        return Ok(false);
    };
    sqlx::query_scalar(SQL_YA_HECHO)
        .bind(empresa.valor())
        .bind(accion)
        .bind(entidad)
        .bind(pedido)
        .fetch_one(&mut **tx)
        .await
        .map_err(error_almacen)
}

/// Serializa copias del mismo pedido incluso sin una fila de regla. Una repetición conserva la última edición.
async fn confirmar_regla(
    mut tx: Transaction<'static, Postgres>,
    evento: &EventoAuditoria,
) -> Result<(), ErrorAlmacen> {
    let empresa = evento.empresa();
    if let Some(id) = id_del_cliente() {
        sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1, 0))")
            .bind(format!("publicaciones:{empresa}:{}:{id}", evento.accion()))
            .execute(&mut *tx)
            .await
            .map_err(error_almacen)?;
    }
    if ya_hecho_en(&mut tx, empresa, evento.accion(), empresa.valor()).await? {
        return tx.rollback().await.map_err(error_almacen);
    }
    auditar(&mut tx, evento).await?;
    tx.commit().await.map_err(error_almacen)
}

impl ComandoRepetido for EscrituraSalidaPg {
    /// Busca en la auditoría la acción sobre la entidad con el `x-request-id` del pedido en curso.
    async fn ya_hecho(
        &self,
        empresa: EmpresaId,
        accion: &'static str,
        entidad: Uuid,
    ) -> Result<bool, ErrorAlmacen> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let hecho = ya_hecho_en(&mut tx, empresa, accion, entidad).await?;
        tx.commit().await.map_err(error_almacen)?;
        Ok(hecho)
    }
}

impl CargarReglaRed for EscrituraSalidaPg {
    /// La regla de la red de la marca, con [`ReglasRedPg`].
    async fn regla(
        &self,
        empresa: EmpresaId,
        marca: MarcaId,
        plataforma: Plataforma,
        formato: Formato,
    ) -> Result<Option<ReglaRed>, ErrorAlmacen> {
        self.reglas_red.regla(empresa, marca, plataforma, formato).await
    }
}
