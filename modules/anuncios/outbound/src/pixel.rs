//! Una reserva por Pixel. La transacción de cierre compara el vencimiento antes de tocar datos.
use crate::{EscrituraAnunciosPg, LecturaAnunciosPg, auditoria::anotar};
use anuncios_api::{CuentaAnunciosId, PedidoPixel, RecursoId};
use anuncios_application::pixel::{
    Conteo, CuentaMeta, FalloPixel, GuardarPixel, HistorialPixel, Lectura, ReservaPixel,
};
use anuncios_domain::inicio_de_lectura;
use kernel::{Autor, EmpresaId, ErrorAlmacen};
use plataforma::bd::{error_almacen, transaccion_de};
use serde_json::json;
use sqlx::PgConnection;
use std::time::Duration;

impl GuardarPixel for EscrituraAnunciosPg {
    /// Toma el cerrojo en una sentencia. Tras obtener la fila vuelve a ver los conteos ya confirmados.
    async fn reservar(
        &self,
        empresa: EmpresaId,
        pixel: RecursoId,
        espera: Duration,
    ) -> Result<Option<ReservaPixel>, ErrorAlmacen> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let fila = sqlx::query_as::<_, (i64, i64)>(
            "UPDATE anuncios.recursos SET leyendo_hasta=now()+interval '5 minutes'
             WHERE empresa_id=$1 AND id=$2 AND tipo='pixel_meta'
               AND (leyendo_hasta IS NULL OR leyendo_hasta<=now())
               AND (ultima_lectura_vacia_en IS NULL
                    OR ultima_lectura_vacia_en<=now()-$3::double precision*interval '1 second')
             RETURNING (extract(epoch FROM leyendo_hasta)*1000000)::bigint,
                       floor(extract(epoch FROM now()))::bigint",
        )
        .bind(empresa.valor())
        .bind(pixel.valor())
        .bind(espera.as_secs_f64())
        .fetch_optional(&mut *tx)
        .await
        .map_err(error_almacen)?;
        let Some((vence_us, hasta)) = fila else {
            return Ok(None);
        };
        let (ultima, reciente) = sqlx::query_as::<_, (Option<i64>, bool)>(
            "SELECT extract(epoch FROM max(hora))::bigint,
                coalesce(max(leido_en)>now()-$3::double precision*interval '1 second',false)
             FROM anuncios.pixel_conteos WHERE empresa_id=$1 AND pixel_recurso_id=$2",
        )
        .bind(empresa.valor())
        .bind(pixel.valor())
        .bind(espera.as_secs_f64())
        .fetch_one(&mut *tx)
        .await
        .map_err(error_almacen)?;
        if reciente {
            tx.rollback().await.map_err(error_almacen)?;
            return Ok(None);
        }
        tx.commit().await.map_err(error_almacen)?;
        Ok(Some(ReservaPixel {
            empresa,
            pixel,
            vence_us,
            desde: inicio_de_lectura(hasta, ultima),
            hasta,
        }))
    }

    /// Al liberar el cerrojo bloquea la fila hasta confirmar tanto las correcciones como la auditoría.
    async fn cerrar(
        &self,
        reserva: &ReservaPixel,
        resultado: Result<Vec<Conteo>, FalloPixel>,
    ) -> Result<bool, ErrorAlmacen> {
        let mut tx = transaccion_de(&self.pool, reserva.empresa).await?;
        let cambio = sqlx::query(
            "UPDATE anuncios.recursos SET leyendo_hasta=NULL,
                 ultima_lectura_vacia_en=CASE WHEN $4 THEN now() ELSE ultima_lectura_vacia_en END
             WHERE empresa_id=$1 AND id=$2 AND leyendo_hasta>clock_timestamp()
               AND (extract(epoch FROM leyendo_hasta)*1000000)::bigint=$3",
        )
        .bind(reserva.empresa.valor())
        .bind(reserva.pixel.valor())
        .bind(reserva.vence_us)
        .bind(resultado.as_ref().is_ok_and(Vec::is_empty))
        .execute(&mut *tx)
        .await
        .map_err(error_almacen)?;
        if cambio.rows_affected() == 0 {
            return Ok(false);
        }
        let motivo = match resultado {
            Ok(datos) if datos.is_empty() => "ok",
            Ok(datos) => {
                guardar_horas(&mut tx, reserva, datos).await?;
                "ok"
            }
            Err(error) => error.motivo(),
        };
        cambio_de_resultado(&mut tx, reserva, motivo).await?;
        tx.commit().await.map_err(error_almacen)?;
        Ok(true)
    }
}

/// Inserta el lote en un solo viaje y corrige únicamente el conteo y la hora de lectura.
async fn guardar_horas(
    tx: &mut PgConnection,
    reserva: &ReservaPixel,
    datos: Vec<Conteo>,
) -> Result<(), ErrorAlmacen> {
    let mut eventos = Vec::with_capacity(datos.len());
    let mut horas = Vec::with_capacity(datos.len());
    let mut conteos = Vec::with_capacity(datos.len());
    for dato in datos {
        eventos.push(dato.evento);
        horas.push(dato.hora);
        conteos.push(dato.conteo);
    }
    sqlx::query(
        "INSERT INTO anuncios.pixel_conteos(empresa_id,pixel_recurso_id,evento,hora,conteo,leido_en)
        SELECT $1,$2,evento,to_timestamp(hora),conteo,now()
        FROM unnest($3::text[],$4::bigint[],$5::bigint[]) AS lote(evento,hora,conteo)
        ON CONFLICT (empresa_id,pixel_recurso_id,evento,hora)
        DO UPDATE SET conteo=EXCLUDED.conteo, leido_en=EXCLUDED.leido_en",
    )
    .bind(reserva.empresa.valor())
    .bind(reserva.pixel.valor())
    .bind(eventos)
    .bind(horas)
    .bind(conteos)
    .execute(tx)
    .await
    .map_err(error_almacen)?;
    Ok(())
}

/// El cerrojo sigue tomado mientras se compara con el último resultado de este recurso.
async fn cambio_de_resultado(
    tx: &mut PgConnection,
    reserva: &ReservaPixel,
    motivo: &str,
) -> Result<(), ErrorAlmacen> {
    let anterior: Option<String> = sqlx::query_scalar(
        "SELECT cambios->'despues'->>'resultado' FROM anuncios.auditoria
         WHERE empresa_id=$1 AND entidad_id=$2 AND accion='lectura_pixel'
         ORDER BY creado_en DESC,id DESC LIMIT 1",
    )
    .bind(reserva.empresa.valor())
    .bind(reserva.pixel.valor())
    .fetch_optional(&mut *tx)
    .await
    .map_err(error_almacen)?;
    if anterior.as_deref() != Some(motivo) {
        anotar(
            tx,
            &Autor::sistema(),
            reserva.empresa,
            "lectura_pixel",
            ("recurso", reserva.pixel.valor()),
            json!({"resultado":anterior}),
            json!({"resultado":motivo}),
        )
        .await?;
    }
    Ok(())
}

impl HistorialPixel for LecturaAnunciosPg {
    /// La integración se comprueba incluso para una lista que sigue en caché.
    async fn integrada(
        &self,
        empresa: EmpresaId,
        cuenta: CuentaAnunciosId,
    ) -> Result<Option<CuentaMeta>, ErrorAlmacen> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let fila = sqlx::query_as::<_, (String, String)>(
            "SELECT c.id_externo,i.secreto_ref FROM anuncios.cuentas_anuncios c
             JOIN anuncios.integraciones i ON i.empresa_id=c.empresa_id AND i.id=c.integracion_id
             WHERE c.empresa_id=$1 AND c.id=$2 AND c.estado='conectada' AND c.plataforma='meta'
               AND i.proveedor='meta' AND i.estado='activa' AND (i.expira_en IS NULL OR i.expira_en>now())",
        )
        .bind(empresa.valor())
        .bind(cuenta.valor())
        .fetch_optional(&mut *tx)
        .await
        .map_err(error_almacen)?;
        tx.commit().await.map_err(error_almacen)?;
        Ok(fila.map(|(id_externo, secreto_ref)| CuentaMeta {
            empresa,
            cuenta,
            id_externo,
            secreto_ref,
        }))
    }

    /// La vista HTTP se acota a una semana de horas y a los cien eventos por hora de Graph.
    async fn historial(&self, empresa: EmpresaId, pixel: RecursoId) -> Result<Vec<Lectura>, ErrorAlmacen> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let filas=sqlx::query_as::<_,(String,i64,i64,i64)>(
            "SELECT evento,extract(epoch FROM hora)::bigint,conteo,floor(extract(epoch FROM leido_en))::bigint
             FROM anuncios.pixel_conteos WHERE empresa_id=$1 AND pixel_recurso_id=$2
               AND hora BETWEEN now()-interval '168 hours' AND now()
             ORDER BY hora DESC,evento LIMIT 16900")
            .bind(empresa.valor()).bind(pixel.valor()).fetch_all(&mut *tx).await.map_err(error_almacen)?;
        tx.commit().await.map_err(error_almacen)?;
        Ok(filas
            .into_iter()
            .map(|(evento, hora, conteo, leido_en)| Lectura {
                dato: Conteo { evento, hora, conteo },
                leido_en,
            })
            .collect())
    }

    /// El agregado de la hora anterior a la aprobación no prueba que se haya entrado después.
    async fn entro(&self, pedido: &PedidoPixel, pixel: RecursoId) -> Result<bool, ErrorAlmacen> {
        let mut tx = transaccion_de(&self.pool, pedido.empresa).await?;
        let visto = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM anuncios.pixel_conteos
            WHERE empresa_id=$1 AND pixel_recurso_id=$2 AND evento=ANY($3)
              AND hora >= to_timestamp($4::bigint/1000000.0) AND conteo>0)",
        )
        .bind(pedido.empresa.valor())
        .bind(pixel.valor())
        .bind(&pedido.entradas)
        .bind(pedido.aprobado_us)
        .fetch_one(&mut *tx)
        .await
        .map_err(error_almacen)?;
        tx.commit().await.map_err(error_almacen)?;
        Ok(visto)
    }
}
