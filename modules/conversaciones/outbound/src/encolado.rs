//! Lado de la cola de plantillas del adaptador de chats (spec 026): elige el número y la plantilla de una marca y deja en la cola
//! de salida un mensaje del `sistema`. `destino` es una lectura; `encolar` es UNA transacción fijada a la empresa con su fila de
//! auditoría (como `sistema`) en esa MISMA transacción. En lo auditado van ids y cantidades; nunca el teléfono ni las variables.

use crate::auditoria::{self, ENTIDAD_MENSAJE};
use crate::entrantes::SQL_CHAT;
use crate::escritura::EscrituraChatsPg;
use conversaciones_api::ErrorEncolarPlantilla;
use conversaciones_application::ports::outbound::{ColaDePlantillas, ContactoDelChat, DestinoDePlantilla};
use conversaciones_domain::{ClaveDeEncolado, PlantillaAEnviar, Tema};
use kernel::{Autor, CanalId, EmpresaId, MarcaId, MensajeId, PlantillaId};
use plataforma::bd::{error_almacen, transaccion_de};
use serde_json::{Value, json};
use time::OffsetDateTime;
use uuid::Uuid;

/// El canal de WhatsApp conectado más antiguo de la marca con su número, y en él la plantilla aprobada de ese nombre (la de idioma
/// primero si hay varios). Siempre devuelve la fila del canal si lo hay; la plantilla va vacía si no está aprobada. Una lectura.
const SQL_DESTINO: &str = "SELECT c.id, p.id
    FROM conversaciones.canales c
    JOIN conversaciones.lineas_whatsapp l ON l.empresa_id = c.empresa_id AND l.canal_id = c.id
    LEFT JOIN LATERAL (
        SELECT p.id FROM conversaciones.plantillas p
        WHERE p.empresa_id = c.empresa_id AND p.canal_id = c.id AND p.nombre = $3 AND p.estado_meta = 'aprobada'
        ORDER BY p.idioma, p.id LIMIT 1) p ON true
    WHERE c.empresa_id = $1 AND c.marca_id = $2 AND c.plataforma = 'whatsapp' AND c.estado = 'conectado'
    ORDER BY c.creado_en, c.id LIMIT 1";

/// Guarda el mensaje del sistema con el cuerpo de la plantilla, sus variables (`$5`, un arreglo JSON como texto) y su clave de
/// idempotencia (`$6`, nula si no hay), solo si la plantilla sigue aprobada en ese número; si no, no devuelve fila. Si ya hay un
/// mensaje con esa clave en la empresa (el índice único parcial `mensajes_clave_sistema_unica`, también cuando otro pedido igual va
/// a la vez), tampoco devuelve fila: el llamador lee el id con [`SQL_POR_CLAVE`].
const SQL_MENSAJE: &str = "INSERT INTO conversaciones.mensajes
        (empresa_id, conversacion_id, canal_id, autor_tipo, plantilla_id, tipo, contenido, variables, clave_sistema)
    SELECT p.empresa_id, $4, p.canal_id, 'sistema', p.id, 'plantilla', p.cuerpo, $5::text::jsonb, $6
    FROM conversaciones.plantillas p
    WHERE p.empresa_id = $1 AND p.id = $3 AND p.canal_id = $2 AND p.estado_meta = 'aprobada'
    ON CONFLICT (empresa_id, clave_sistema) WHERE clave_sistema IS NOT NULL DO NOTHING
    RETURNING id";

/// El mensaje de la empresa que lleva esa clave (`$2`). Una lectura.
const SQL_POR_CLAVE: &str =
    "SELECT id FROM conversaciones.mensajes WHERE empresa_id = $1 AND clave_sistema = $2";

impl ColaDePlantillas for EscrituraChatsPg {
    /// Una lectura ([`SQL_DESTINO`]) en la transacción de la empresa: sin fila, `SinNumero`; con fila sin plantilla,
    /// `PlantillaNoDisponible`.
    async fn destino(
        &self,
        empresa: EmpresaId,
        marca: MarcaId,
        plantilla: &PlantillaAEnviar,
    ) -> Result<DestinoDePlantilla, ErrorEncolarPlantilla> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let fila: Option<(Uuid, Option<Uuid>)> = sqlx::query_as(SQL_DESTINO)
            .bind(empresa.valor())
            .bind(marca.valor())
            .bind(plantilla.nombre.como_texto())
            .fetch_optional(&mut *tx)
            .await
            .map_err(error_almacen)?;
        tx.commit().await.map_err(error_almacen)?;
        match fila {
            None => Err(ErrorEncolarPlantilla::SinNumero),
            Some((_, None)) => Err(ErrorEncolarPlantilla::PlantillaNoDisponible),
            Some((canal, Some(p))) => Ok(DestinoDePlantilla {
                canal: CanalId::desde(canal),
                plantilla: PlantillaId::desde(p),
            }),
        }
    }

    /// El mensaje que ya lleva esa clave ([`SQL_POR_CLAVE`]), en la transacción de la empresa.
    async fn ya_encolado(
        &self,
        empresa: EmpresaId,
        clave: &ClaveDeEncolado,
    ) -> Result<Option<MensajeId>, ErrorEncolarPlantilla> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let id: Option<Uuid> = sqlx::query_scalar(SQL_POR_CLAVE)
            .bind(empresa.valor())
            .bind(clave.como_texto())
            .fetch_optional(&mut *tx)
            .await
            .map_err(error_almacen)?;
        tx.commit().await.map_err(error_almacen)?;
        Ok(id.map(MensajeId::desde))
    }

    /// El chat ([`SQL_CHAT`], con `false`: no abre la ventana de 24 h), el mensaje ([`SQL_MENSAJE`]), su fila en la cola de salida y la auditoría `encolar_plantilla`, en
    /// una transacción. Si la plantilla dejó de estar aprobada entre `destino` y aquí, deshace todo.
    async fn encolar(
        &self,
        autor: &Autor,
        empresa: EmpresaId,
        destino: &DestinoDePlantilla,
        contacto: &ContactoDelChat,
        plantilla: &PlantillaAEnviar,
    ) -> Result<MensajeId, ErrorEncolarPlantilla> {
        let variables =
            serde_json::to_string(&plantilla.variables_como_texto()).map_err(|e| interno(&e.to_string()))?;
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let (chat, nuevo): (Uuid, bool) = sqlx::query_as(SQL_CHAT)
            .bind(empresa.valor())
            .bind(contacto.id.valor())
            .bind(destino.canal.valor())
            .bind(Tema::Cliente.codigo())
            .bind(Tema::Cliente.estado_inicial().codigo())
            .bind(contacto.nombre.as_deref())
            .bind(contacto.telefono.as_deref())
            .bind(None::<OffsetDateTime>) // fecha del mensaje: ahora
            .bind(false) // lo manda el sistema: no abre la ventana de 24 h
            .fetch_one(&mut *tx)
            .await
            .map_err(error_almacen)?;
        let mensaje: Option<Uuid> = sqlx::query_scalar(SQL_MENSAJE)
            .bind(empresa.valor())
            .bind(destino.canal.valor())
            .bind(destino.plantilla.valor())
            .bind(chat)
            .bind(&variables)
            .bind(plantilla.clave.as_ref().map(|c| c.como_texto()))
            .fetch_optional(&mut *tx)
            .await
            .map_err(error_almacen)?;
        let Some(mensaje) = mensaje else {
            // Sin fila: o la plantilla dejó de estar aprobada, o la clave ya la tiene otro pedido (quizá a la vez, ya confirmado).
            // En los dos casos se deshace el chat; con clave se busca el mensaje que ganó.
            tx.rollback().await.map_err(error_almacen)?;
            return match &plantilla.clave {
                Some(clave) => self
                    .ya_encolado(empresa, clave)
                    .await?
                    .ok_or(ErrorEncolarPlantilla::PlantillaNoDisponible),
                None => Err(ErrorEncolarPlantilla::PlantillaNoDisponible),
            };
        };
        sqlx::query("INSERT INTO conversaciones.salidas (empresa_id, mensaje_id) VALUES ($1, $2)")
            .bind(empresa.valor())
            .bind(mensaje)
            .execute(&mut *tx)
            .await
            .map_err(error_almacen)?;
        let despues = json!({
            "conversacion_id": chat, "canal_id": destino.canal.valor(), "plantilla_id": destino.plantilla.valor(),
            "variables": plantilla.variables.len(), "chat_nuevo": nuevo, "con_clave": plantilla.clave.is_some(),
        });
        let evento = auditoria::evento(
            empresa,
            autor,
            "encolar_plantilla",
            ENTIDAD_MENSAJE,
            Some(mensaje),
            auditoria::cambios(Value::Null, despues)?,
        );
        auditoria::anotar(&mut tx, &evento).await?;
        tx.commit().await.map_err(error_almacen)?;
        Ok(MensajeId::desde(mensaje))
    }
}

/// Un error nuestro (no del dato) al preparar el mensaje: interno.
fn interno(motivo: &str) -> ErrorEncolarPlantilla {
    ErrorEncolarPlantilla::Almacen(kernel::ErrorAlmacen::Interno(format!(
        "no se pudo preparar la plantilla: {motivo}"
    )))
}
