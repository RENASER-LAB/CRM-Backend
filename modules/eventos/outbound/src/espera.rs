//! Lado de los comandos de la lista de espera: anotar a alguien al final de la cola y ofrecer el cupo. Ofrecer bloquea la fecha
//! (`FOR UPDATE`) igual que inscribir, así dos servicios a la vez no ofrecen el mismo cupo. El orden de la cola y las 12 horas son
//! del dominio (`ofrecer_cupo`). Una oferta vencida no se borra ni se mueve: la persona vuelve al final porque su turno sale de
//! `ofrecido_hasta`. Los que ya se inscribieron no cuentan (oferta cumplida).

use crate::auditoria::{self, ESPERA};
use crate::escritura::{EscrituraEventosPg, error_al_guardar};
use crate::filas::{corrupto, sin_cumplidas};
use crate::inscripciones::{bloquear_fecha, ofertas_vigentes, personas_ocupadas};
use eventos_api::{EsperaId, FechaEventoId};
use eventos_application::{ErrorGuardar, GuardarEspera, OfertaHecha};
use eventos_domain::{EsperaDeCupo, Oferta, cupos_libres_de_cifras, ofrecer_cupo};
use kernel::{Autor, ContactoId, EmpresaId};
use plataforma::bd::{error_almacen, transaccion_de, viola_unica};
use serde_json::json;
use time::OffsetDateTime;
use uuid::Uuid;

/// Una fila de la lista de espera: su id, el contacto, desde cuándo espera y su oferta (los dos extremos, o ninguno).
type FilaDeEspera = (
    Uuid,
    Uuid,
    OffsetDateTime,
    Option<OffsetDateTime>,
    Option<OffsetDateTime>,
);

impl<V: Send + Sync> GuardarEspera for EscrituraEventosPg<V> {
    /// Anota al contacto con `desde` (su lugar en la cola). Quien ya espera es `YaEnEspera` y quien ya está inscrito en esa fecha,
    /// `YaInscrito`. La clave única sigue ocupada aunque se haya cancelado la inscripción.
    async fn anotar(
        &self,
        empresa: EmpresaId,
        autor: &Autor,
        fecha: FechaEventoId,
        contacto: ContactoId,
        desde: OffsetDateTime,
    ) -> Result<EsperaId, ErrorGuardar> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let inscrito: Option<Uuid> = sqlx::query_scalar(
            "SELECT id FROM eventos.inscripciones
             WHERE empresa_id = $1 AND fecha_evento_id = $2 AND contacto_id = $3",
        )
        .bind(empresa.valor())
        .bind(fecha.valor())
        .bind(contacto.valor())
        .fetch_optional(&mut *tx)
        .await
        .map_err(error_almacen)?;
        if inscrito.is_some() {
            return Err(ErrorGuardar::YaInscrito);
        }
        let id: Uuid = sqlx::query_scalar(
            "INSERT INTO eventos.lista_espera (empresa_id, fecha_evento_id, contacto_id, desde)
             VALUES ($1, $2, $3, $4) RETURNING id",
        )
        .bind(empresa.valor())
        .bind(fecha.valor())
        .bind(contacto.valor())
        .bind(desde)
        .fetch_one(&mut *tx)
        .await
        .map_err(|e| {
            if viola_unica(&e, "lista_espera_una_por_contacto") {
                ErrorGuardar::YaEnEspera
            } else {
                error_al_guardar(e)
            }
        })?;
        let despues = json!({"fecha_id": fecha.valor(), "contacto_id": contacto.valor()});
        auditoria::al_crear(&mut tx, autor, empresa, ESPERA, id, despues).await?;
        tx.commit().await.map_err(error_almacen)?;
        Ok(EsperaId::desde(id))
    }

    /// Ofrece el cupo a quien toca por 12 horas, con la fecha bloqueada: calcula los cupos libres con las cifras de la base y
    /// deja que el dominio elija a quién. `None` si no hay cupo libre o nadie a quien ofrecer.
    async fn ofrecer_siguiente(
        &self,
        empresa: EmpresaId,
        autor: &Autor,
        fecha: FechaEventoId,
        ahora: OffsetDateTime,
    ) -> Result<Option<OfertaHecha>, ErrorGuardar> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let (_, cupos) = bloquear_fecha(&mut tx, empresa, fecha.valor()).await?;
        let ocupados = personas_ocupadas(&mut tx, empresa, fecha.valor()).await?;
        let ofertas = ofertas_vigentes(&mut tx, empresa, fecha.valor(), None, ahora).await?;
        let libres = cupos_libres_de_cifras(cupos, ocupados, ofertas)
            .map_err(|e| ErrorGuardar::Almacen(corrupto(e)))?;
        let Some(libres) = libres else { return Ok(None) };
        let filas: Vec<FilaDeEspera> = sqlx::query_as(concat!(
            "SELECT l.id, l.contacto_id, l.desde, l.ofrecido_en, l.ofrecido_hasta FROM eventos.lista_espera l
                 WHERE l.empresa_id = $1 AND l.fecha_evento_id = $2 AND ",
            sin_cumplidas!(),
            " ORDER BY l.desde, l.id"
        ))
        .bind(empresa.valor())
        .bind(fecha.valor())
        .fetch_all(&mut *tx)
        .await
        .map_err(error_almacen)?;
        let mut cola = Vec::with_capacity(filas.len());
        for (_, contacto, desde, en, hasta) in &filas {
            let oferta = match (en, hasta) {
                (Some(en), Some(hasta)) => {
                    Some(Oferta::restaurar(*en, *hasta).map_err(|e| ErrorGuardar::Almacen(corrupto(e)))?)
                }
                _ => None,
            };
            cola.push(EsperaDeCupo::restaurar(
                ContactoId::desde(*contacto),
                *desde,
                oferta,
            ));
        }
        let elegido =
            ofrecer_cupo(&mut cola, libres, ahora).map_err(|e| ErrorGuardar::Almacen(corrupto(e)))?;
        let Some(contacto) = elegido else { return Ok(None) };
        let Some(pos) = cola.iter().position(|c| c.contacto() == contacto) else {
            return Ok(None);
        };
        let (Some(oferta), Some((id, _, _, antes_en, antes_hasta))) = (cola[pos].oferta(), filas.get(pos))
        else {
            return Ok(None);
        };
        let cambiadas = sqlx::query(
            "UPDATE eventos.lista_espera SET ofrecido_en = $3, ofrecido_hasta = $4
             WHERE empresa_id = $1 AND id = $2 AND ofrecido_en IS NOT DISTINCT FROM $5 AND ofrecido_hasta IS NOT DISTINCT FROM $6",
        )
        .bind(empresa.valor())
        .bind(id)
        .bind(oferta.ofrecida_en())
        .bind(oferta.hasta())
        .bind(antes_en)
        .bind(antes_hasta)
        .execute(&mut *tx)
        .await
        .map_err(error_al_guardar)?
        .rows_affected();
        if cambiadas == 0 {
            return Err(ErrorGuardar::Conflicto);
        }
        let despues = json!({"fecha_id": fecha.valor(), "contacto_id": contacto.valor(), "hasta": oferta.hasta().unix_timestamp()});
        auditoria::al_crear(&mut tx, autor, empresa, "oferta_de_cupo", *id, despues).await?;
        tx.commit().await.map_err(error_almacen)?;
        Ok(Some(OfertaHecha {
            espera: EsperaId::desde(*id),
            contacto,
            oferta,
        }))
    }
}
