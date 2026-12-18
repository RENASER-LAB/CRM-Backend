//! Lado de los comandos de los recordatorios: cargarlos, anotar a quién se le mandó cada aviso (una sola vez por inscripción, por
//! la clave de la tabla) y guardar un cambio de estado solo si siguen como se leyeron. El envío real es del módulo de chats.

use crate::auditoria::{self, RECORDATORIO};
use crate::escritura::{EscrituraEventosPg, error_al_guardar};
use crate::filas::FilaRecordatorio;
use eventos_api::{FechaEventoId, InscripcionId, ProductoId, RecordatorioId};
use eventos_application::{CargarRecordatorio, ErrorGuardar, GuardarRecordatorio, RecordatorioCargado};
use eventos_domain::Recordatorio;
use kernel::{Autor, EmpresaId, ErrorAlmacen, MensajeId};
use plataforma::bd::{error_almacen, transaccion_de};
use serde_json::json;

impl<V: Send + Sync> CargarRecordatorio for EscrituraEventosPg<V> {
    /// El recordatorio por su id, con la seguridad por fila de la empresa.
    async fn por_id(
        &self,
        empresa: EmpresaId,
        id: RecordatorioId,
    ) -> Result<Option<RecordatorioCargado>, ErrorAlmacen> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let fila: Option<FilaRecordatorio> = sqlx::query_as(
            "SELECT r.id, r.fecha_evento_id, f.producto_id, r.momento, r.programado_para, r.estado
             FROM eventos.recordatorios r JOIN eventos.fechas_evento f ON f.empresa_id = r.empresa_id AND f.id = r.fecha_evento_id
             WHERE r.empresa_id = $1 AND r.id = $2",
        )
        .bind(empresa.valor())
        .bind(id.valor())
        .fetch_optional(&mut *tx)
        .await
        .map_err(error_almacen)?;
        fila.map(|f| cargado(&f)).transpose()
    }

    /// Todos los recordatorios de una fecha, por hora.
    async fn de_fecha(
        &self,
        empresa: EmpresaId,
        fecha: FechaEventoId,
    ) -> Result<Vec<RecordatorioCargado>, ErrorAlmacen> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let filas: Vec<FilaRecordatorio> = sqlx::query_as(
            "SELECT r.id, r.fecha_evento_id, f.producto_id, r.momento, r.programado_para, r.estado
             FROM eventos.recordatorios r JOIN eventos.fechas_evento f ON f.empresa_id = r.empresa_id AND f.id = r.fecha_evento_id
             WHERE r.empresa_id = $1 AND r.fecha_evento_id = $2 ORDER BY r.programado_para, r.id",
        )
        .bind(empresa.valor())
        .bind(fecha.valor())
        .fetch_all(&mut *tx)
        .await
        .map_err(error_almacen)?;
        filas.iter().map(cargado).collect()
    }
}

/// Arma el recordatorio cargado desde su fila.
fn cargado(f: &FilaRecordatorio) -> Result<RecordatorioCargado, ErrorAlmacen> {
    Ok(RecordatorioCargado {
        id: RecordatorioId::desde(f.id),
        fecha: FechaEventoId::desde(f.fecha_evento_id),
        producto: ProductoId::desde(f.producto_id),
        recordatorio: f.a_dominio()?,
    })
}

impl<V: Send + Sync> GuardarRecordatorio for EscrituraEventosPg<V> {
    /// Anota el envío con `ON CONFLICT DO NOTHING`: `true` si lo anotó y `false` si esa inscripción ya lo tenía.
    async fn registrar_envio(
        &self,
        empresa: EmpresaId,
        autor: &Autor,
        recordatorio: RecordatorioId,
        inscripcion: InscripcionId,
        mensaje: Option<MensajeId>,
    ) -> Result<bool, ErrorGuardar> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let nuevas = sqlx::query(
            "INSERT INTO eventos.recordatorio_envios (empresa_id, recordatorio_id, inscripcion_id, mensaje_id)
             VALUES ($1, $2, $3, $4) ON CONFLICT (empresa_id, recordatorio_id, inscripcion_id) DO NOTHING",
        )
        .bind(empresa.valor())
        .bind(recordatorio.valor())
        .bind(inscripcion.valor())
        .bind(mensaje.map(MensajeId::valor))
        .execute(&mut *tx)
        .await
        .map_err(error_al_guardar)?
        .rows_affected();
        if nuevas == 0 {
            return Ok(false);
        }
        let despues = json!({"recordatorio_id": recordatorio.valor(), "inscripcion_id": inscripcion.valor()});
        auditoria::al_crear(
            &mut tx,
            autor,
            empresa,
            "envio_de_recordatorio",
            recordatorio.valor(),
            despues,
        )
        .await?;
        tx.commit().await.map_err(error_almacen)?;
        Ok(true)
    }

    /// Cambia el estado o la hora solo si el recordatorio sigue como `antes`.
    async fn guardar_cambio(
        &self,
        empresa: EmpresaId,
        autor: &Autor,
        id: RecordatorioId,
        antes: &Recordatorio,
        despues: &Recordatorio,
    ) -> Result<(), ErrorGuardar> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let cambiadas = sqlx::query(
            "UPDATE eventos.recordatorios SET programado_para = $3, estado = $4
             WHERE empresa_id = $1 AND id = $2 AND programado_para = $5 AND estado = $6",
        )
        .bind(empresa.valor())
        .bind(id.valor())
        .bind(despues.programado_para())
        .bind(despues.estado().como_texto())
        .bind(antes.programado_para())
        .bind(antes.estado().como_texto())
        .execute(&mut *tx)
        .await
        .map_err(error_al_guardar)?
        .rows_affected();
        if cambiadas == 0 {
            return Err(ErrorGuardar::Conflicto);
        }
        let diferencias = vec![(
            "estado",
            json!(antes.estado().como_texto()),
            json!(despues.estado().como_texto()),
        )];
        auditoria::al_cambiar(
            &mut tx,
            autor,
            empresa,
            "cambiar",
            RECORDATORIO,
            id.valor(),
            diferencias,
        )
        .await?;
        tx.commit().await.map_err(error_almacen)?;
        Ok(())
    }
}
