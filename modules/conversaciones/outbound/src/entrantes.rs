//! Lado del bot del adaptador de chats: reconocer un mensaje entrante, guardarlo (con su chat), guardar lo que dijo el bot y
//! la calificación. Cada operación corre en una transacción fijada a su empresa y anota su fila de auditoría (como
//! `sistema`) en esa MISMA transacción. Ningún `cambios` lleva el texto del mensaje ni el teléfono.

use crate::auditoria::{self, ENTIDAD_MENSAJE};
use crate::escritura::EscrituraChatsPg;
use conversaciones_application::EntranteRegistrado;
use conversaciones_application::ports::outbound::{
    CuentasDelBot, EntranteAGuardar, ErrorGuardar, GuardarCalificacion, GuardarEntrante,
    GuardarMensajeDelBot, LineaDelBot, ReconocerEntrante,
};
use conversaciones_domain::{IdExterno, MensajeNuevo, NuevaCalificacion};
use kernel::{Autor, CanalId, ConversacionId, EmpresaId, ErrorAlmacen, MensajeId};
use plataforma::bd::{error_almacen, transaccion_de};
use serde_json::{Value, json};
use sqlx::PgConnection;
use time::OffsetDateTime;
use uuid::Uuid;

/// Abre el chat del contacto en ese número o, si ya hay uno abierto (el índice único parcial), le sube la fecha de su último
/// mensaje y le refresca la copia del nombre y el teléfono. `xmax = 0` dice si la fila se acaba de crear. La comparten el bot
/// (este archivo) y la cola de plantillas (`encolado.rs`). `$8` es la fecha del mensaje (nula: ahora) y `$9` dice si el mensaje
/// viene del contacto: con `true` abre o renueva la ventana de 24 h (`ultimo_mensaje_contacto_en`); con `false` (lo que manda el
/// sistema) la deja como estaba, y nula si el chat es nuevo (`GREATEST` ignora los nulos).
pub(crate) const SQL_CHAT: &str = "INSERT INTO conversaciones.conversaciones AS c
        (empresa_id, contacto_id, canal_id, tema, estado, contacto_nombre, contacto_telefono,
         ultimo_mensaje_en, ultimo_mensaje_contacto_en)
    VALUES ($1, $2, $3, $4, $5, $6, $7, COALESCE($8::timestamptz, now()),
            CASE WHEN $9 THEN COALESCE($8::timestamptz, now()) END)
    ON CONFLICT (empresa_id, contacto_id, canal_id) WHERE estado <> 'cerrada'
    DO UPDATE SET
        ultimo_mensaje_en = GREATEST(c.ultimo_mensaje_en, EXCLUDED.ultimo_mensaje_en),
        ultimo_mensaje_contacto_en = GREATEST(c.ultimo_mensaje_contacto_en, EXCLUDED.ultimo_mensaje_contacto_en),
        contacto_nombre = COALESCE(EXCLUDED.contacto_nombre, c.contacto_nombre),
        contacto_telefono = COALESCE(EXCLUDED.contacto_telefono, c.contacto_telefono)
    RETURNING c.id, (xmax = 0)";

/// Guarda el mensaje en su chat (con el número del chat); si ese `id_externo` ya existe en ese número, no hace nada y no
/// devuelve fila.
const SQL_MENSAJE_ENTRANTE: &str = "INSERT INTO conversaciones.mensajes
        (empresa_id, conversacion_id, canal_id, autor_tipo, tipo, contenido, id_externo, enviado_en)
    SELECT c.empresa_id, c.id, c.canal_id, 'contacto', $3, $4, $5, COALESCE($6::timestamptz, now())
    FROM conversaciones.conversaciones c WHERE c.empresa_id = $1 AND c.id = $2
    ON CONFLICT (empresa_id, canal_id, id_externo) DO NOTHING
    RETURNING id";

/// El mensaje de esa línea que ya tiene ese `id_externo`, con su chat. Uno de otra línea no cuenta: la cuenta de un número no
/// se entera de lo de otro.
const SQL_EXISTENTE: &str = "SELECT conversacion_id, id FROM conversaciones.mensajes
    WHERE empresa_id = $1 AND canal_id = $2 AND id_externo = $3";

/// Guarda el mensaje del bot en el chat, solo si el chat es de la empresa y de ese número (`$7`), y le sube la fecha del último
/// mensaje. Devuelve el id nuevo (si no estaba), si el chat existe y el id y el chat del mensaje que ya tenía ese `id_externo`
/// en ese número (para que el caso de uso distinga un reintento del mismo chat de un id que es de otro chat).
const SQL_MENSAJE_DEL_BOT: &str = "WITH chat AS (
        SELECT id, canal_id FROM conversaciones.conversaciones WHERE empresa_id = $1 AND id = $2 AND canal_id = $7),
    nuevo AS (
        INSERT INTO conversaciones.mensajes
            (empresa_id, conversacion_id, canal_id, autor_tipo, tipo, contenido, id_externo, enviado_en)
        SELECT $1, chat.id, chat.canal_id, 'ia', $3, $4, $5, COALESCE($6::timestamptz, now()) FROM chat
        ON CONFLICT (empresa_id, canal_id, id_externo) DO NOTHING
        RETURNING id, enviado_en),
    subir AS (
        UPDATE conversaciones.conversaciones c SET ultimo_mensaje_en = GREATEST(c.ultimo_mensaje_en, n.enviado_en)
        FROM nuevo n WHERE c.empresa_id = $1 AND c.id = $2 RETURNING c.id)
    SELECT (SELECT id FROM nuevo), EXISTS (SELECT 1 FROM chat),
           (SELECT m.id FROM conversaciones.mensajes m
            WHERE m.empresa_id = $1 AND m.canal_id = $7 AND m.id_externo = $5),
           (SELECT m.conversacion_id FROM conversaciones.mensajes m
            WHERE m.empresa_id = $1 AND m.canal_id = $7 AND m.id_externo = $5)";

/// El texto de un mensaje, a lo que guarda la base (`NULL` si no trae).
fn contenido(m: &MensajeNuevo) -> Option<&str> {
    m.contenido.as_ref().map(|c| c.como_texto())
}

/// Lee el mensaje que ya tiene ese `id_externo` dentro de la transacción en curso.
async fn existente(
    con: &mut PgConnection,
    empresa: EmpresaId,
    linea: CanalId,
    id_externo: &str,
) -> Result<Option<(ConversacionId, MensajeId)>, ErrorAlmacen> {
    let fila: Option<(Uuid, Uuid)> = sqlx::query_as(SQL_EXISTENTE)
        .bind(empresa.valor())
        .bind(linea.valor())
        .bind(id_externo)
        .fetch_optional(con)
        .await
        .map_err(error_almacen)?;
    Ok(fila.map(|(c, m)| (ConversacionId::desde(c), MensajeId::desde(m))))
}

impl ReconocerEntrante for EscrituraChatsPg {
    /// Una sola lectura ([`SQL_EXISTENTE`]) en la transacción de la empresa: el mensaje de esa línea con ese `id_externo`.
    async fn reconocer(
        &self,
        empresa: EmpresaId,
        linea: CanalId,
        id_externo: &IdExterno,
    ) -> Result<Option<(ConversacionId, MensajeId)>, ErrorAlmacen> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let r = existente(&mut tx, empresa, linea, id_externo.como_texto()).await?;
        tx.commit().await.map_err(error_almacen)?;
        Ok(r)
    }
}

impl CuentasDelBot for EscrituraChatsPg {
    /// Una sola sentencia: la función `conversaciones.linea_del_cliente` (migración 0001) fija `app.cliente_bot` y lee el
    /// número cuyo `client_id` es ese; la política `del_cliente_bot` deja ver solo ese. Sin empresa fijada: de aquí sale.
    async fn de_cliente(&self, cliente: &str) -> Result<Option<LineaDelBot>, ErrorAlmacen> {
        let fila: Option<(Uuid, Uuid, String)> = sqlx::query_as(
            "SELECT empresa_id, canal_id, telefono_e164 FROM conversaciones.linea_del_cliente($1)",
        )
        .bind(cliente)
        .fetch_optional(&self.pool)
        .await
        .map_err(error_almacen)?;
        Ok(fila.map(|(empresa, linea, telefono)| LineaDelBot {
            empresa: EmpresaId::desde(empresa),
            linea: CanalId::desde(linea),
            telefono,
        }))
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
            .bind(true)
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
            // El id es único por número: lo que choca es de este mismo número (si no, es una carrera y se busca de nuevo).
            let (conversacion, mensaje) =
                existente(&mut tx, empresa, e.linea, e.mensaje.id_externo.como_texto())
                    .await?
                    .ok_or(ErrorGuardar::IdExternoRepetido)?;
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
    /// Una sola sentencia ([`SQL_MENSAJE_DEL_BOT`]). Si el chat no es de la empresa, no existe; si el `id_externo` ya estaba en
    /// ese chat, devuelve ese mensaje y no anota nada; si era de otro chat del número, es un conflicto (no un duplicado); si dos
    /// pedidos iguales compiten, el que pierde lo busca con otra lectura.
    async fn guardar_mensaje_del_bot(
        &self,
        autor: &Autor,
        empresa: EmpresaId,
        linea: CanalId,
        conversacion: ConversacionId,
        m: &MensajeNuevo,
    ) -> Result<(MensajeId, bool), ErrorGuardar> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let (nuevo, hay_chat, ya, ya_en): (Option<Uuid>, bool, Option<Uuid>, Option<Uuid>) =
            sqlx::query_as(SQL_MENSAJE_DEL_BOT)
                .bind(empresa.valor())
                .bind(conversacion.valor())
                .bind(m.tipo.codigo())
                .bind(contenido(m))
                .bind(m.id_externo.como_texto())
                .bind(m.enviado_en)
                .bind(linea.valor())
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
        // Ya estaba: es un reintento solo si es de ESTE chat. Si otro pedido igual lo guardó entre la lectura y el insert, se
        // busca con otra lectura. Un id que es de otro chat del número no es un duplicado de este: conflicto.
        let (en_chat, id) = match (ya_en, ya) {
            (Some(chat), Some(id)) => (chat, id),
            _ => existente(&mut tx, empresa, linea, m.id_externo.como_texto())
                .await?
                .map(|(c, m)| (c.valor(), m.valor()))
                .ok_or(ErrorGuardar::IdExternoRepetido)?,
        };
        if en_chat != conversacion.valor() {
            return Err(ErrorGuardar::IdExternoRepetido);
        }
        tx.commit().await.map_err(error_almacen)?;
        Ok((MensajeId::desde(id), true))
    }
}

impl GuardarCalificacion for EscrituraChatsPg {
    /// Agrega la fila solo si el chat es de la empresa y de esa línea (`INSERT … SELECT` del chat); si no, no existe. Anota
    /// `calificar` con la temperatura, sin la razón (puede nombrar a la persona).
    async fn guardar_calificacion(
        &self,
        autor: &Autor,
        empresa: EmpresaId,
        linea: CanalId,
        conversacion: ConversacionId,
        c: &NuevaCalificacion,
    ) -> Result<(), ErrorGuardar> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let id: Option<Uuid> = sqlx::query_scalar(
            "INSERT INTO conversaciones.calificaciones (empresa_id, conversacion_id, temperatura, razon)
             SELECT c.empresa_id, c.id, $4, $5 FROM conversaciones.conversaciones c
             WHERE c.empresa_id = $1 AND c.id = $2 AND c.canal_id = $3
             RETURNING id",
        )
        .bind(empresa.valor())
        .bind(conversacion.valor())
        .bind(linea.valor())
        .bind(c.temperatura.codigo())
        .bind(c.razon.como_texto())
        .fetch_optional(&mut *tx)
        .await
        .map_err(error_almacen)?;
        let id = id.ok_or(ErrorGuardar::NoExiste)?;
        let despues = json!({"conversacion_id": conversacion.valor(), "temperatura": c.temperatura.codigo()});
        let cambios = auditoria::cambios(Value::Null, despues)?;
        let evento = auditoria::evento(empresa, autor, "calificar", "calificacion", Some(id), cambios);
        auditoria::anotar(&mut tx, &evento).await?;
        tx.commit().await.map_err(error_almacen)?;
        Ok(())
    }
}
