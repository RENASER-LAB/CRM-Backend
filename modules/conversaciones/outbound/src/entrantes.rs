//! Lado de la recepción del adaptador de chats: reconocer un mensaje entrante y guardarlo (con su chat). Cada operación corre en
//! una transacción fijada a su empresa y anota su fila de auditoría (como `sistema`) en esa MISMA transacción. Ningún `cambios`
//! lleva el texto del mensaje ni el teléfono.

use crate::auditoria::{self, ENTIDAD_MENSAJE};
use crate::escritura::EscrituraChatsPg;
use conversaciones_application::EntranteRegistrado;
use conversaciones_application::ports::outbound::{
    EntranteAGuardar, ErrorGuardar, ExisteLinea, GuardarEntrante, ReconocerEntrante,
};
use conversaciones_domain::{IdExterno, MensajeNuevo};
use kernel::{Autor, CanalId, ConversacionId, EmpresaId, ErrorAlmacen, MensajeId};
use plataforma::bd::{error_almacen, transaccion_de, viola_foranea};
use serde_json::{Value, json};
use sqlx::PgConnection;
use time::OffsetDateTime;
use uuid::Uuid;

/// Abre el chat del contacto en ese número o, si ya hay uno abierto (el índice único parcial), le sube la fecha de su último
/// mensaje y le refresca la copia del nombre y el teléfono. Todo chat nuevo nace `esperando`. `xmax = 0` dice si la fila se acaba
/// de crear. La comparten la recepción (este archivo) y la cola de plantillas (`encolado.rs`). `$7` es la fecha del mensaje (nula:
/// ahora) y `$8` dice si el mensaje viene del contacto: con `true` abre o renueva la ventana de 24 h (`ultimo_mensaje_contacto_en`); con `false` (lo que manda el
/// sistema) la deja como estaba, y nula si el chat es nuevo (`GREATEST` ignora los nulos).
pub(crate) const SQL_CHAT: &str = "INSERT INTO conversaciones.conversaciones AS c
        (empresa_id, contacto_id, canal_id, tema, estado, contacto_nombre, contacto_telefono,
         ultimo_mensaje_en, ultimo_mensaje_contacto_en)
    VALUES ($1, $2, $3, $4, 'esperando', $5, $6, COALESCE($7::timestamptz, now()),
            CASE WHEN $8 THEN COALESCE($7::timestamptz, now()) END)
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

impl ExisteLinea for EscrituraChatsPg {
    /// Una lectura en la transacción de la empresa: hay fila en `lineas_whatsapp` con ese canal. La seguridad por fila esconde las
    /// de otra empresa y un canal de otra red no tiene fila.
    async fn existe_linea(&self, empresa: EmpresaId, linea: CanalId) -> Result<bool, ErrorAlmacen> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let existe: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM conversaciones.lineas_whatsapp WHERE empresa_id = $1 AND canal_id = $2)",
        )
        .bind(empresa.valor())
        .bind(linea.valor())
        .fetch_one(&mut *tx)
        .await
        .map_err(error_almacen)?;
        tx.commit().await.map_err(error_almacen)?;
        Ok(existe)
    }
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

impl GuardarEntrante for EscrituraChatsPg {
    /// En una transacción: abre o reutiliza el chat ([`SQL_CHAT`]) y guarda el mensaje ([`SQL_MENSAJE_ENTRANTE`]). Si otro
    /// pedido igual lo guardó antes (mismo `id_externo`), deshace todo —también un chat recién abierto— y responde con lo que
    /// ya había; un número que no es de la empresa es [`ErrorGuardar::LineaNoExiste`]. Anota `recibir_mensaje` con el id del chat y si fue nuevo.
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
            .bind(e.contacto_nombre.as_deref())
            .bind(e.contacto_telefono.as_deref())
            .bind(enviado_en)
            .bind(true)
            .fetch_one(&mut *tx)
            .await
            .map_err(|fallo| {
                // Un número que no es de la empresa rompe la clave foránea del chat.
                if viola_foranea(&fallo, "conversaciones_canal") {
                    ErrorGuardar::LineaNoExiste
                } else {
                    ErrorGuardar::Almacen(error_almacen(fallo))
                }
            })?;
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
