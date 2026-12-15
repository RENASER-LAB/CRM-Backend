//! Lado del bot del adaptador de chats: reconocer un mensaje entrante, guardarlo (con su chat), guardar lo que dijo el bot y
//! la calificación. Cada operación corre en una transacción fijada a su empresa y anota su fila de auditoría (como
//! `sistema`) en esa MISMA transacción. Ningún `cambios` lleva el texto del mensaje ni el teléfono.

use crate::auditoria::{self, ENTIDAD_MENSAJE};
use crate::escritura::EscrituraChatsPg;
use conversaciones_application::EntranteRegistrado;
use conversaciones_application::ports::outbound::{
    EntranteAGuardar, ErrorGuardar, GuardarCalificacion, GuardarEntrante, GuardarMensajeDelBot,
    ReconocerEntrante, Reconocido,
};
use conversaciones_domain::{IdExterno, MensajeNuevo, NuevaCalificacion, TelefonoDeLinea};
use kernel::{Autor, CanalId, ConversacionId, EmpresaId, ErrorAlmacen, MensajeId};
use plataforma::bd::{error_almacen, transaccion_de};
use serde_json::{Value, json};
use sqlx::PgConnection;
use time::OffsetDateTime;
use uuid::Uuid;

/// Abre el chat del contacto en ese número o, si ya hay uno abierto (el índice único parcial), le sube la fecha de su último
/// mensaje y le refresca la copia del nombre y el teléfono. `xmax = 0` dice si la fila se acaba de crear.
const SQL_CHAT: &str = "INSERT INTO conversaciones.conversaciones AS c
        (empresa_id, contacto_id, canal_id, tema, estado, contacto_nombre, contacto_telefono,
         ultimo_mensaje_en, ultimo_mensaje_contacto_en)
    VALUES ($1, $2, $3, $4, $5, $6, $7, COALESCE($8::timestamptz, now()), COALESCE($8::timestamptz, now()))
    ON CONFLICT (empresa_id, contacto_id, canal_id) WHERE estado <> 'cerrada'
    DO UPDATE SET
        ultimo_mensaje_en = GREATEST(c.ultimo_mensaje_en, EXCLUDED.ultimo_mensaje_en),
        ultimo_mensaje_contacto_en = GREATEST(c.ultimo_mensaje_contacto_en, EXCLUDED.ultimo_mensaje_contacto_en),
        contacto_nombre = COALESCE(EXCLUDED.contacto_nombre, c.contacto_nombre),
        contacto_telefono = COALESCE(EXCLUDED.contacto_telefono, c.contacto_telefono)
    RETURNING c.id, (xmax = 0)";

/// Guarda el mensaje; si su `id_externo` ya existe, no hace nada y no devuelve fila.
const SQL_MENSAJE_ENTRANTE: &str = "INSERT INTO conversaciones.mensajes
        (empresa_id, conversacion_id, autor_tipo, tipo, contenido, id_externo, enviado_en)
    VALUES ($1, $2, 'contacto', $3, $4, $5, COALESCE($6::timestamptz, now()))
    ON CONFLICT (empresa_id, id_externo) DO NOTHING
    RETURNING id";

/// El mensaje que ya tiene ese `id_externo`, con su chat.
const SQL_EXISTENTE: &str =
    "SELECT conversacion_id, id FROM conversaciones.mensajes WHERE empresa_id = $1 AND id_externo = $2";

/// Guarda el mensaje del bot en el chat, solo si el chat es de la empresa, y le sube la fecha del último mensaje. Devuelve el
/// id nuevo (si no estaba), si el chat existe y el id que ya tenía ese `id_externo`.
const SQL_MENSAJE_DEL_BOT: &str = "WITH chat AS (
        SELECT id FROM conversaciones.conversaciones WHERE empresa_id = $1 AND id = $2),
    nuevo AS (
        INSERT INTO conversaciones.mensajes
            (empresa_id, conversacion_id, autor_tipo, tipo, contenido, id_externo, enviado_en)
        SELECT $1, chat.id, 'ia', $3, $4, $5, COALESCE($6::timestamptz, now()) FROM chat
        ON CONFLICT (empresa_id, id_externo) DO NOTHING
        RETURNING id, enviado_en),
    subir AS (
        UPDATE conversaciones.conversaciones c SET ultimo_mensaje_en = GREATEST(c.ultimo_mensaje_en, n.enviado_en)
        FROM nuevo n WHERE c.empresa_id = $1 AND c.id = $2 RETURNING c.id)
    SELECT (SELECT id FROM nuevo), EXISTS (SELECT 1 FROM chat),
           (SELECT id FROM conversaciones.mensajes WHERE empresa_id = $1 AND id_externo = $5)";

/// El texto de un mensaje, a lo que guarda la base (`NULL` si no trae).
fn contenido(m: &MensajeNuevo) -> Option<&str> {
    m.contenido.as_ref().map(|c| c.como_texto())
}

/// Lee el mensaje que ya tiene ese `id_externo` dentro de la transacción en curso.
async fn existente(
    con: &mut PgConnection,
    empresa: EmpresaId,
    id_externo: &str,
) -> Result<Option<(ConversacionId, MensajeId)>, ErrorAlmacen> {
    let fila: Option<(Uuid, Uuid)> = sqlx::query_as(SQL_EXISTENTE)
        .bind(empresa.valor())
        .bind(id_externo)
        .fetch_optional(con)
        .await
        .map_err(error_almacen)?;
    Ok(fila.map(|(c, m)| (ConversacionId::desde(c), MensajeId::desde(m))))
}

impl ReconocerEntrante for EscrituraChatsPg {
    /// Una sola lectura: la línea con ese teléfono y el mensaje con ese `id_externo`, en la transacción de la empresa.
    async fn reconocer(
        &self,
        empresa: EmpresaId,
        linea: &TelefonoDeLinea,
        id_externo: &IdExterno,
    ) -> Result<Reconocido, ErrorAlmacen> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let (canal, chat, mensaje): (Option<Uuid>, Option<Uuid>, Option<Uuid>) = sqlx::query_as(
            "SELECT (SELECT canal_id FROM conversaciones.lineas_whatsapp WHERE empresa_id = $1 AND telefono_e164 = $2),
                    (SELECT conversacion_id FROM conversaciones.mensajes WHERE empresa_id = $1 AND id_externo = $3),
                    (SELECT id FROM conversaciones.mensajes WHERE empresa_id = $1 AND id_externo = $3)",
        )
        .bind(empresa.valor())
        .bind(linea.como_texto())
        .bind(id_externo.como_texto())
        .fetch_one(&mut *tx)
        .await
        .map_err(error_almacen)?;
        tx.commit().await.map_err(error_almacen)?;
        Ok(Reconocido {
            linea: canal.map(CanalId::desde),
            existente: chat
                .zip(mensaje)
                .map(|(c, m)| (ConversacionId::desde(c), MensajeId::desde(m))),
        })
    }
}

impl GuardarEntrante for EscrituraChatsPg {
    /// En una transacción: abre o reutiliza el chat ([`SQL_CHAT`]) y guarda el mensaje ([`SQL_MENSAJE_ENTRANTE`]). Si otro
    /// pedido igual lo guardó antes (mismo `id_externo`), deshace todo —también un chat recién abierto— y responde con lo que
    /// ya había. Anota `recibir_mensaje` con el id del chat y si fue nuevo.
    async fn guardar_entrante(
        &self,
        autor: &Autor,
        empresa: EmpresaId,
        e: &EntranteAGuardar,
    ) -> Result<EntranteRegistrado, ErrorGuardar> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let enviado_en: Option<OffsetDateTime> = e.mensaje.enviado_en;
        let (chat, nuevo): (Uuid, bool) = sqlx::query_as(SQL_CHAT)
            .bind(empresa.valor())
            .bind(e.contacto.valor())
            .bind(e.linea.valor())
            .bind(e.tema.codigo())
            .bind(e.tema.estado_inicial().codigo())
            .bind(e.contacto_nombre.as_deref())
            .bind(e.contacto_telefono.as_deref())
            .bind(enviado_en)
            .fetch_one(&mut *tx)
            .await
            .map_err(error_almacen)?;
        let mensaje: Option<Uuid> = sqlx::query_scalar(SQL_MENSAJE_ENTRANTE)
            .bind(empresa.valor())
            .bind(chat)
            .bind(e.mensaje.tipo.codigo())
            .bind(contenido(&e.mensaje))
            .bind(e.mensaje.id_externo.como_texto())
            .bind(enviado_en)
            .fetch_optional(&mut *tx)
            .await
            .map_err(error_almacen)?;
        let Some(mensaje) = mensaje else {
            tx.rollback().await.map_err(error_almacen)?;
            let mut tx = transaccion_de(&self.pool, empresa).await?;
            let (conversacion, mensaje) = existente(&mut tx, empresa, e.mensaje.id_externo.como_texto())
                .await?
                .ok_or_else(|| ErrorAlmacen::Interno("el mensaje repetido ya no aparece".into()))?;
            tx.commit().await.map_err(error_almacen)?;
            return Ok(EntranteRegistrado {
                conversacion,
                mensaje,
                duplicado: true,
                chat_nuevo: false,
            });
        };
        let despues = json!({"conversacion_id": chat, "tipo": e.mensaje.tipo.codigo(), "chat_nuevo": nuevo});
        let cambios = auditoria::cambios(Value::Null, despues)?;
        let evento = auditoria::evento(
            empresa,
            autor,
            "recibir_mensaje",
            ENTIDAD_MENSAJE,
            Some(mensaje),
            cambios,
        );
        auditoria::anotar(&mut tx, &evento).await?;
        tx.commit().await.map_err(error_almacen)?;
        Ok(EntranteRegistrado {
            conversacion: ConversacionId::desde(chat),
            mensaje: MensajeId::desde(mensaje),
            duplicado: false,
            chat_nuevo: nuevo,
        })
    }
}

impl GuardarMensajeDelBot for EscrituraChatsPg {
    /// Una sola sentencia ([`SQL_MENSAJE_DEL_BOT`]). Si el chat no es de la empresa, no existe; si el `id_externo` ya estaba,
    /// devuelve ese mensaje y no anota nada; si dos pedidos iguales compiten, el que pierde lo busca con otra lectura.
    async fn guardar_mensaje_del_bot(
        &self,
        autor: &Autor,
        empresa: EmpresaId,
        conversacion: ConversacionId,
        m: &MensajeNuevo,
    ) -> Result<(MensajeId, bool), ErrorGuardar> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let (nuevo, hay_chat, ya): (Option<Uuid>, bool, Option<Uuid>) = sqlx::query_as(SQL_MENSAJE_DEL_BOT)
            .bind(empresa.valor())
            .bind(conversacion.valor())
            .bind(m.tipo.codigo())
            .bind(contenido(m))
            .bind(m.id_externo.como_texto())
            .bind(m.enviado_en)
            .fetch_one(&mut *tx)
            .await
            .map_err(error_almacen)?;
        if !hay_chat {
            return Err(ErrorGuardar::NoExiste);
        }
        if let Some(id) = nuevo {
            let despues = json!({"conversacion_id": conversacion.valor(), "tipo": m.tipo.codigo()});
            let cambios = auditoria::cambios(Value::Null, despues)?;
            let evento = auditoria::evento(
                empresa,
                autor,
                "registrar_mensaje_del_bot",
                ENTIDAD_MENSAJE,
                Some(id),
                cambios,
            );
            auditoria::anotar(&mut tx, &evento).await?;
            tx.commit().await.map_err(error_almacen)?;
            return Ok((MensajeId::desde(id), false));
        }
        let id = match ya {
            Some(id) => id,
            None => existente(&mut tx, empresa, m.id_externo.como_texto())
                .await?
                .map(|(_, m)| m.valor())
                .ok_or_else(|| ErrorAlmacen::Interno("el mensaje repetido ya no aparece".into()))?,
        };
        tx.commit().await.map_err(error_almacen)?;
        Ok((MensajeId::desde(id), true))
    }
}

impl GuardarCalificacion for EscrituraChatsPg {
    /// Agrega la fila; la clave foránea compuesta con `empresa_id` rechaza un chat de otra empresa (no existe). Anota
    /// `calificar` con la temperatura, sin la razón (puede nombrar a la persona).
    async fn guardar_calificacion(
        &self,
        autor: &Autor,
        empresa: EmpresaId,
        conversacion: ConversacionId,
        c: &NuevaCalificacion,
    ) -> Result<(), ErrorGuardar> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let id: Uuid = sqlx::query_scalar(
            "INSERT INTO conversaciones.calificaciones (empresa_id, conversacion_id, temperatura, razon)
             VALUES ($1, $2, $3, $4) RETURNING id",
        )
        .bind(empresa.valor())
        .bind(conversacion.valor())
        .bind(c.temperatura.codigo())
        .bind(c.razon.como_texto())
        .fetch_one(&mut *tx)
        .await
        .map_err(|e| match e {
            sqlx::Error::Database(ref d) if d.is_foreign_key_violation() => ErrorGuardar::NoExiste,
            otro => ErrorGuardar::Almacen(error_almacen(otro)),
        })?;
        let despues = json!({"conversacion_id": conversacion.valor(), "temperatura": c.temperatura.codigo()});
        let cambios = auditoria::cambios(Value::Null, despues)?;
        let evento = auditoria::evento(empresa, autor, "calificar", "calificacion", Some(id), cambios);
        auditoria::anotar(&mut tx, &evento).await?;
        tx.commit().await.map_err(error_almacen)?;
        Ok(())
    }
}
