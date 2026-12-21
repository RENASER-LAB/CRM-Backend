//! Turno exclusivo de las páginas y fotos de campaña sobre la misma tabla que publicaciones: se separan por `para = 'campana'`
//! (el trabajo de publicación es `para = 'publicacion'`).
use super::{EmpresaId, ErrorAlmacen, EscrituraTrabajosPg, Uuid, error_almacen, transaccion_de};
use ia_api::landings::{Cambio, ColaPaginas, Pedido, Trabajo};

#[derive(sqlx::FromRow)]
struct Fila {
    imagen: bool,
    id: Uuid,
    empresa_id: Uuid,
    campana_id: Uuid,
    solicitado_por: Uuid,
    entrada: String,
    estado: String,
    resultado: Option<String>,
    intentos: i16,
    abandonos: i16,
}

impl From<Fila> for Trabajo {
    /// Tanto la consulta como la toma devuelven los mismos datos.
    fn from(f: Fila) -> Self {
        Self {
            imagen: f.imagen,
            id: f.id,
            empresa: EmpresaId::desde(f.empresa_id),
            campana: f.campana_id,
            usuario: f.solicitado_por,
            entrada: f.entrada,
            estado: f.estado,
            resultado: f.resultado,
            intento: f.intentos,
            abandonos: f.abandonos,
        }
    }
}

/// Separa reintentos de foto y página. Solo las páginas reconocen la clave histórica.
fn claves(campana: Uuid, usuario: Uuid, clave: Uuid, imagen: bool) -> (String, String) {
    if imagen {
        let id = format!("foto:{campana}:{usuario}:{clave}");
        (id.clone(), id)
    } else {
        (
            format!("landing:{campana}:{usuario}:{clave}"),
            format!("landing:{campana}:{clave}"),
        )
    }
}

impl ColaPaginas for EscrituraTrabajosPg {
    /// La restricción serializa solicitudes simultáneas y el segundo SELECT ve la ganadora.
    async fn pedir(&self, pedido: Pedido) -> Result<Uuid, ErrorAlmacen> {
        let mut tx = transaccion_de(&self.pool, pedido.empresa).await?;
        let (clave, previa) = claves(pedido.campana, pedido.usuario, pedido.clave, pedido.imagen);
        let tarea = if pedido.imagen { "imagen" } else { "texto" };
        sqlx::query("INSERT INTO ia.ia_trabajos (empresa_id, para, campana_id, solicitado_por, clave, tarea, entrada)
            SELECT $1,'campana',$2,$3,$4,$7,$5::text::jsonb WHERE NOT EXISTS (
                SELECT 1 FROM ia.ia_trabajos WHERE empresa_id=$1 AND campana_id=$2 AND solicitado_por=$3 AND clave=$6
            ) ON CONFLICT ON CONSTRAINT ia_trabajos_clave_unica DO NOTHING")
            .bind(pedido.empresa.valor()).bind(pedido.campana).bind(pedido.usuario).bind(&clave).bind(&pedido.entrada).bind(&previa).bind(tarea)
            .execute(&mut *tx).await.map_err(error_almacen)?;
        let id = sqlx::query_scalar(
            "SELECT id FROM ia.ia_trabajos WHERE empresa_id=$1 AND campana_id=$2 AND solicitado_por=$3
            AND clave IN ($4,$5) ORDER BY clave=$4 DESC LIMIT 1",
        )
        .bind(pedido.empresa.valor())
        .bind(pedido.campana)
        .bind(pedido.usuario)
        .bind(clave)
        .bind(previa)
        .fetch_one(&mut *tx)
        .await
        .map_err(error_almacen)?;
        tx.commit().await.map_err(error_almacen)?;
        Ok(id)
    }

    /// No expone la ficha de otro destino.
    async fn ver(
        &self,
        empresa: EmpresaId,
        campana: Uuid,
        id: Uuid,
    ) -> Result<Option<Trabajo>, ErrorAlmacen> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let fila = sqlx::query_as::<_, Fila>(
            "SELECT tarea='imagen' AS imagen,id,empresa_id,campana_id,solicitado_por,entrada::text,estado,resultado::text,intentos,abandonos
            FROM ia.ia_trabajos WHERE empresa_id=$1 AND campana_id=$2 AND id=$3",
        )
        .bind(empresa.valor())
        .bind(campana)
        .bind(id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(error_almacen)?;
        tx.commit().await.map_err(error_almacen)?;
        Ok(fila.map(Trabajo::from))
    }

    /// La clave de idempotencia nunca basta sin la cuenta y la campaña que la originaron.
    async fn recuperar(
        &self,
        empresa: EmpresaId,
        campana: Uuid,
        usuario: Uuid,
        clave: Uuid,
        imagen: bool,
    ) -> Result<Option<Trabajo>, ErrorAlmacen> {
        let (clave, previa) = claves(campana, usuario, clave, imagen);
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let fila = sqlx::query_as::<_, Fila>(
            "SELECT tarea='imagen' AS imagen,id,empresa_id,campana_id,solicitado_por,entrada::text,estado,resultado::text,intentos,abandonos
             FROM ia.ia_trabajos WHERE empresa_id=$1 AND campana_id=$2 AND solicitado_por=$3
             AND clave IN ($4,$5) ORDER BY clave=$4 DESC LIMIT 1",
        )
        .bind(empresa.valor())
        .bind(campana)
        .bind(usuario)
        .bind(clave)
        .bind(previa)
        .fetch_optional(&mut *tx)
        .await
        .map_err(error_almacen)?;
        tx.commit().await.map_err(error_almacen)?;
        Ok(fila.map(Trabajo::from))
    }

    /// Registrar la etapa de exportación y cancelar compiten por la misma fila.
    async fn cancelar(&self, empresa: EmpresaId, campana: Uuid, id: Uuid) -> Result<bool, ErrorAlmacen> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let r=sqlx::query("UPDATE ia.ia_trabajos SET estado='cancelado', terminado_en=now(), actualizado_en=now(),
            arrendado_hasta=NULL, siguiente_intento_en=NULL, resultado=NULL WHERE empresa_id=$1 AND campana_id=$2 AND id=$3
            AND estado IN ('en_cola','en_curso','espera_cupo') AND (resultado->>'etapa') IS DISTINCT FROM 'exportando'")
            .bind(empresa.valor()).bind(campana).bind(id).execute(&mut *tx).await.map_err(error_almacen)?;
        tx.commit().await.map_err(error_almacen)?;
        Ok(r.rows_affected() == 1)
    }

    /// Las reservas caducadas se retoman hasta tres veces. Nunca toca una publicación.
    async fn tomar(&self) -> Result<Option<Trabajo>, ErrorAlmacen> {
        let mut tx = self.transaccion_del_trabajador().await?;
        // La última reserva solo reconcilia la entrega. La aplicación comprueba el recibo antes de fallar.
        let fila = sqlx::query_as::<_, Fila>(
            "WITH siguiente AS (
            SELECT id FROM ia.ia_trabajos WHERE para='campana' AND
            (estado='en_cola' OR (estado='espera_cupo' AND siguiente_intento_en<=now())
              OR (estado='en_curso' AND arrendado_hasta<=now()))
            ORDER BY creado_en,id LIMIT 1 FOR UPDATE SKIP LOCKED)
            UPDATE ia.ia_trabajos t SET estado='en_curso', intentos=t.intentos+1,
            abandonos=t.abandonos + CASE WHEN t.estado='en_curso' THEN 1 ELSE 0 END,
            arrendado_hasta=now()+interval '5 minutes', siguiente_intento_en=NULL, actualizado_en=now()
            FROM siguiente s WHERE t.id=s.id RETURNING t.tarea='imagen' AS imagen,t.id,t.empresa_id,t.campana_id,t.solicitado_por,
            t.entrada::text,t.estado,t.resultado::text,t.intentos,t.abandonos",
        )
        .fetch_optional(&mut *tx)
        .await
        .map_err(error_almacen)?;
        tx.commit().await.map_err(error_almacen)?;
        Ok(fila.map(Trabajo::from))
    }

    /// El intento y la fecha protegen la entrega frente a vencimiento y cancelación.
    async fn registrar(
        &self,
        trabajo: &Trabajo,
        cambio: Cambio,
        resultado: String,
    ) -> Result<bool, ErrorAlmacen> {
        let (estado, hasta) = match cambio {
            Cambio::Avance => ("en_curso", None),
            Cambio::Terminado => ("terminado", None),
            Cambio::Fallido => ("fallido", None),
            Cambio::Espera(hasta) => ("espera_cupo", Some(hasta)),
        };
        let mut tx = transaccion_de(&self.pool, trabajo.empresa).await?;
        let r=sqlx::query("UPDATE ia.ia_trabajos SET estado=$5, resultado=$6::text::jsonb, actualizado_en=now(),
            arrendado_hasta=CASE WHEN $5='en_curso' THEN now()+interval '5 minutes' END,
            siguiente_intento_en=$7, motivo_fallo=CASE WHEN $5='fallido' THEN CASE WHEN abandonos>3 THEN 'tiempo' ELSE 'otro' END END,
            terminado_en=CASE WHEN $5 IN ('terminado','fallido') THEN now() END
            WHERE empresa_id=$1 AND campana_id=$2 AND id=$3 AND intentos=$4 AND estado='en_curso' AND arrendado_hasta>now()")
            .bind(trabajo.empresa.valor()).bind(trabajo.campana).bind(trabajo.id).bind(trabajo.intento)
            .bind(estado).bind(resultado).bind(hasta).execute(&mut *tx).await.map_err(error_almacen)?;
        tx.commit().await.map_err(error_almacen)?;
        Ok(r.rows_affected() == 1)
    }
}
