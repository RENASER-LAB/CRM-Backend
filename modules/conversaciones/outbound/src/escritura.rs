//! Lado de los comandos del equipo del adaptador de chats: cargar un chat, guardar sus transiciones, la respuesta (con su
//! salida) y las notas, todo en PostgreSQL con seguridad por fila. Toda operación corre en una transacción fijada a su
//! empresa ([`transaccion_de`]) y anota su fila de `conversaciones.auditoria` en esa MISMA transacción (017-R16). La recepción de
//! mensajes está en `entrantes.rs`; lo que solo lee, en `lectura.rs`.

use crate::auditoria::{self, ENTIDAD_CHAT, ENTIDAD_MENSAJE};
use crate::filas::{FilaCarga, FilaMensaje, SQL_CARGAR, corrupto};
use conversaciones_application::ports::outbound::{
    CargarChat, CargarMensaje, CargarPlantilla, ChatCargado, ErrorGuardar, GuardarCambio, GuardarLectura,
    GuardarNota, GuardarReenvio, GuardarRespuesta, MensajeCargado, MensajeGuardado, NotaGuardada,
};
use conversaciones_domain::{
    Cambio, Conversacion, EstadoEntrega, MensajeDelEquipo, Nota, Plantilla, TipoMensaje,
};
use kernel::{
    Autor, Cambios, CanalId, ContactoId, ConversacionId, EmpresaId, ErrorAlmacen, MarcasVisibles, MensajeId,
    PlantillaId, RegistrarAuditoria, UsuarioId, Version,
};
use plataforma::bd::{error_almacen, transaccion_de};
use serde_json::{Value, json};
use sqlx::PgPool;
use time::OffsetDateTime;
use uuid::Uuid;

/// Cambia el chat solo si su versión es la que se leyó y, en la misma sentencia, anota el pase si lo hay. Devuelve la versión
/// nueva y el estado y el asesor de ANTES (`old.`, PostgreSQL 18), que alimentan la fila de auditoría sin lecturas de más.
/// Solo `tomar` marca el chat como leído: quien lo recibe de otra persona no ha leído lo nuevo.
const SQL_CAMBIO: &str = "WITH cambiada AS (
        UPDATE conversaciones.conversaciones SET
            estado = $4::text, asesor_id = $5::uuid, motivo_cierre = $6::text,
            cerrada_en = CASE WHEN $4::text = 'cerrada' THEN now() ELSE NULL END,
            leida_hasta = CASE WHEN $11::boolean THEN now() ELSE leida_hasta END,
            version = version + 1
        WHERE empresa_id = $1 AND id = $2 AND version = $3
        RETURNING version, old.estado AS estado_antes, old.asesor_id AS asesor_antes),
    pase AS (
        INSERT INTO conversaciones.conversacion_pases (empresa_id, conversacion_id, de_id, a_id, destino, motivo)
        SELECT $1, $2, $7::uuid, $8::uuid, $9::text, $10::text FROM cambiada WHERE $9::text IS NOT NULL
        RETURNING id)
    SELECT version, estado_antes, asesor_antes FROM cambiada";

/// Guarda el mensaje del equipo, su salida pendiente y la fecha del último mensaje en una sola sentencia, solo si el chat
/// sigue con esa persona. Si no, no devuelve filas.
const SQL_RESPUESTA: &str = "WITH mensaje AS (
        INSERT INTO conversaciones.mensajes
            (empresa_id, conversacion_id, canal_id, autor_tipo, autor_id, desde, plantilla_id, tipo, contenido)
        SELECT c.empresa_id, c.id, c.canal_id, 'equipo', $3::uuid, 'crm', $4::uuid, $5::text, $6::text
        FROM conversaciones.conversaciones c
        WHERE c.empresa_id = $1 AND c.id = $2 AND c.estado = 'equipo' AND c.asesor_id = $3::uuid
        RETURNING id, enviado_en),
    salida AS (
        INSERT INTO conversaciones.salidas (empresa_id, mensaje_id) SELECT $1, id FROM mensaje RETURNING mensaje_id),
    chat AS (
        UPDATE conversaciones.conversaciones c SET
            ultimo_mensaje_en = GREATEST(c.ultimo_mensaje_en, m.enviado_en), leida_hasta = m.enviado_en
        FROM mensaje m WHERE c.empresa_id = $1 AND c.id = $2 RETURNING c.id)
    SELECT id, enviado_en FROM mensaje";

/// Escritura de chats en PostgreSQL. También recibe los mensajes de los contactos (`entrantes.rs`) y encola plantillas (`encolado.rs`).
#[derive(Clone)]
pub struct EscrituraChatsPg {
    pub(crate) pool: PgPool,
}

impl EscrituraChatsPg {
    pub fn nuevo(pool: PgPool) -> Self {
        Self { pool }
    }
}

/// Los campos que cambiaron entre el chat de antes y el de ahora, para la auditoría: el estado, el asesor y, si se resolvió,
/// el motivo. Nada de nombres, teléfonos ni mensajes.
fn cambios_del_chat(
    estado_antes: &str,
    asesor_antes: Option<Uuid>,
    ahora: &Conversacion,
) -> Result<Cambios, ErrorAlmacen> {
    Cambios::diferencias([
        ("estado", json!(estado_antes), json!(ahora.estado().codigo())),
        (
            "asesor_id",
            json!(asesor_antes),
            json!(ahora.asesor().map(UsuarioId::valor)),
        ),
        (
            "motivo_cierre",
            Value::Null,
            json!(ahora.motivo_cierre().map(|m| m.codigo())),
        ),
    ])
    .map_err(|e| ErrorAlmacen::Interno(format!("auditoría de chats inválida: {e}")))
}

impl CargarChat for EscrituraChatsPg {
    /// Lee el chat y el responsable de su número con [`SQL_CARGAR`], en una transacción fijada a la empresa.
    async fn cargar(
        &self,
        empresa: EmpresaId,
        chat: ConversacionId,
    ) -> Result<Option<ChatCargado>, ErrorAlmacen> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let fila: Option<FilaCarga> = sqlx::query_as(SQL_CARGAR)
            .bind(empresa.valor())
            .bind(chat.valor())
            .fetch_optional(&mut *tx)
            .await
            .map_err(error_almacen)?;
        tx.commit().await.map_err(error_almacen)?;
        fila.map(FilaCarga::a_cargado).transpose()
    }
}

impl CargarPlantilla for EscrituraChatsPg {
    /// Lee la plantilla de la empresa; «aprobada» es `estado_meta = 'aprobada'`.
    async fn plantilla(
        &self,
        empresa: EmpresaId,
        plantilla: PlantillaId,
    ) -> Result<Option<Plantilla>, ErrorAlmacen> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let fila: Option<(Uuid, Uuid, String, bool)> = sqlx::query_as(
            "SELECT id, canal_id, cuerpo, estado_meta = 'aprobada' FROM conversaciones.plantillas
             WHERE empresa_id = $1 AND id = $2",
        )
        .bind(empresa.valor())
        .bind(plantilla.valor())
        .fetch_optional(&mut *tx)
        .await
        .map_err(error_almacen)?;
        tx.commit().await.map_err(error_almacen)?;
        Ok(fila.map(|(id, canal, cuerpo, aprobada)| Plantilla {
            id: PlantillaId::desde(id),
            canal: CanalId::desde(canal),
            cuerpo,
            aprobada,
        }))
    }
}

impl GuardarCambio for EscrituraChatsPg {
    /// Una sola sentencia ([`SQL_CAMBIO`]) que exige la versión leída, guarda el chat y su pase, más la fila de auditoría de
    /// la acción con lo que cambió, todo en una transacción. Si no toca ninguna fila, el chat cambió desde que se leyó.
    async fn guardar_cambio(
        &self,
        autor: &Autor,
        empresa: EmpresaId,
        c: &Conversacion,
        cambio: &Cambio,
    ) -> Result<Version, ErrorGuardar> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let pase = cambio.pase.as_ref();
        let fila: Option<(i32, String, Option<Uuid>)> = sqlx::query_as(SQL_CAMBIO)
            .bind(empresa.valor())
            .bind(c.id().valor())
            .bind(c.version().0)
            .bind(c.estado().codigo())
            .bind(c.asesor().map(UsuarioId::valor))
            .bind(c.motivo_cierre().map(|m| m.codigo()))
            .bind(pase.and_then(|p| p.de).map(UsuarioId::valor))
            .bind(pase.and_then(|p| p.a).map(UsuarioId::valor))
            .bind(pase.map(|p| p.destino.codigo()))
            .bind(pase.map(|p| p.motivo.as_str()))
            .bind(cambio.accion == conversaciones_domain::Accion::Tomar)
            .fetch_optional(&mut *tx)
            .await
            .map_err(error_almacen)?;
        let (version, estado_antes, asesor_antes) = fila.ok_or(ErrorGuardar::ConflictoVersion)?;
        let cambios = cambios_del_chat(&estado_antes, asesor_antes, c)?;
        let evento = auditoria::evento(
            empresa,
            autor,
            cambio.accion.codigo(),
            ENTIDAD_CHAT,
            Some(c.id().valor()),
            cambios,
        );
        auditoria::anotar(&mut tx, &evento).await?;
        tx.commit().await.map_err(error_almacen)?;
        Ok(Version(version))
    }
}

impl GuardarRespuesta for EscrituraChatsPg {
    /// Una sola sentencia ([`SQL_RESPUESTA`]): el mensaje del equipo (`desde = crm`), su fila pendiente en la cola de salida y
    /// el último mensaje del chat, todo o nada, y solo si el chat sigue con esa persona (si no, conflicto). Después anota
    /// `responder` en la misma transacción, con el id del chat y el tipo, sin el texto.
    async fn guardar_respuesta(
        &self,
        autor: &Autor,
        empresa: EmpresaId,
        c: &Conversacion,
        m: &MensajeDelEquipo,
    ) -> Result<MensajeGuardado, ErrorGuardar> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let fila: Option<(Uuid, OffsetDateTime)> = sqlx::query_as(SQL_RESPUESTA)
            .bind(empresa.valor())
            .bind(c.id().valor())
            .bind(m.autor.valor())
            .bind(m.plantilla.map(PlantillaId::valor))
            .bind(m.tipo.codigo())
            .bind(m.contenido.as_str())
            .fetch_optional(&mut *tx)
            .await
            .map_err(error_almacen)?;
        let (id, enviado_en) = fila.ok_or(ErrorGuardar::ConflictoVersion)?;
        let despues = json!({"conversacion_id": c.id().valor(), "tipo": m.tipo.codigo()});
        let evento = auditoria::evento(
            empresa,
            autor,
            "responder",
            ENTIDAD_MENSAJE,
            Some(id),
            auditoria::cambios(Value::Null, despues)?,
        );
        auditoria::anotar(&mut tx, &evento).await?;
        tx.commit().await.map_err(error_almacen)?;
        Ok(MensajeGuardado {
            id: MensajeId::desde(id),
            enviado_en,
        })
    }
}

impl GuardarNota for EscrituraChatsPg {
    /// Inserta la nota con su autor y devuelve su id y su fecha; las claves foráneas compuestas con `empresa_id` rechazan un
    /// chat, un contacto o un autor de otra empresa (no existe). Anota `anotar` sin el texto de la nota.
    async fn guardar_nota(
        &self,
        autor: &Autor,
        empresa: EmpresaId,
        conversacion: ConversacionId,
        contacto: ContactoId,
        por: UsuarioId,
        nota: &Nota,
    ) -> Result<NotaGuardada, ErrorGuardar> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let fila: (Uuid, OffsetDateTime) = sqlx::query_as(
            "INSERT INTO conversaciones.notas (empresa_id, conversacion_id, contacto_id, autor_id, texto)
             VALUES ($1, $2, $3, $4, $5) RETURNING id, creado_en",
        )
        .bind(empresa.valor())
        .bind(conversacion.valor())
        .bind(contacto.valor())
        .bind(por.valor())
        .bind(nota.como_texto())
        .fetch_one(&mut *tx)
        .await
        .map_err(|e| match e {
            sqlx::Error::Database(ref d) if d.is_foreign_key_violation() => ErrorGuardar::NoExiste,
            otro => ErrorGuardar::Almacen(error_almacen(otro)),
        })?;
        let despues = json!({"conversacion_id": conversacion.valor()});
        let evento = auditoria::evento(
            empresa,
            autor,
            "anotar",
            "nota",
            Some(fila.0),
            auditoria::cambios(Value::Null, despues)?,
        );
        auditoria::anotar(&mut tx, &evento).await?;
        tx.commit().await.map_err(error_almacen)?;
        Ok(NotaGuardada {
            id: fila.0,
            creado_en: fila.1,
        })
    }
}

impl RegistrarAuditoria for EscrituraChatsPg {
    /// Guarda un evento suelto de una empresa en `conversaciones.auditoria`, en su propia transacción, con
    /// [`plataforma::auditoria::registrar_suelto`].
    async fn registrar(&self, evento: &kernel::EventoAuditoria) -> Result<(), ErrorAlmacen> {
        plataforma::auditoria::registrar_suelto(&self.pool, auditoria::SQL_INSERTAR, evento).await
    }
}

/// La fila de la salida de un mensaje, bloqueada hasta terminar la transacción. Es SIEMPRE lo primero que se bloquea (antes que el
/// mensaje): así el reenvío y quien envíe y confirme los mensajes los toman en el mismo orden y no se interbloquean (40P01).
const SQL_BLOQUEAR_SALIDA: &str =
    "SELECT 1 FROM conversaciones.salidas WHERE empresa_id = $1 AND mensaje_id = $2 FOR UPDATE";

/// Bloquea la fila de la salida del mensaje (si la hay) con [`SQL_BLOQUEAR_SALIDA`], en la transacción en curso. La llama el reenvío.
async fn bloquear_salida(
    con: &mut sqlx::PgConnection,
    empresa: EmpresaId,
    mensaje: MensajeId,
) -> Result<(), ErrorAlmacen> {
    sqlx::query(SQL_BLOQUEAR_SALIDA)
        .bind(empresa.valor())
        .bind(mensaje.valor())
        .fetch_optional(con)
        .await
        .map_err(error_almacen)?;
    Ok(())
}

/// Un mensaje del equipo, para reenviarlo.
const SQL_MENSAJE: &str =
    "SELECT id, conversacion_id, autor_id, tipo, contenido, plantilla_id, estado_entrega, enviado_en
    FROM conversaciones.mensajes WHERE empresa_id = $1 AND id = $2 AND autor_tipo = 'equipo'";

/// Deja el mensaje sin estado de entrega y su salida pendiente con los intentos en cero, solo si sigue fallido, su chat sigue en
/// `equipo` con `$3` como asesor (como [`SQL_RESPUESTA`]: quien reenvía tiene que seguir siendo quien tiene el chat) y, si es una
/// plantilla, sigue aprobada y es del número del chat. Devuelve cuántos mensajes cambió (0 o 1). Va después de bloquear la salida.
const SQL_REENVIAR: &str = "WITH m AS (
        UPDATE conversaciones.mensajes m SET estado_entrega = NULL
        FROM conversaciones.conversaciones c
        WHERE m.empresa_id = $1 AND m.id = $2 AND m.autor_tipo = 'equipo' AND m.estado_entrega = 'fallido'
          AND c.empresa_id = m.empresa_id AND c.id = m.conversacion_id AND c.estado = 'equipo' AND c.asesor_id = $3::uuid
          AND (m.plantilla_id IS NULL OR EXISTS (
                SELECT 1 FROM conversaciones.plantillas p
                WHERE p.empresa_id = m.empresa_id AND p.id = m.plantilla_id AND p.canal_id = m.canal_id
                  AND p.estado_meta = 'aprobada'))
        RETURNING m.id),
    s AS (
        UPDATE conversaciones.salidas SET estado = 'pendiente', intentos = 0, arrendada_hasta = NULL, actualizado_en = now()
        WHERE empresa_id = $1 AND mensaje_id = $2 AND EXISTS (SELECT 1 FROM m) RETURNING 1)
    SELECT count(*) FROM m";

impl CargarMensaje for EscrituraChatsPg {
    /// Lee el mensaje del equipo con [`SQL_MENSAJE`], en la transacción de la empresa.
    async fn mensaje(
        &self,
        empresa: EmpresaId,
        mensaje: MensajeId,
    ) -> Result<Option<MensajeCargado>, ErrorAlmacen> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let fila: Option<FilaMensaje> = sqlx::query_as(SQL_MENSAJE)
            .bind(empresa.valor())
            .bind(mensaje.valor())
            .fetch_optional(&mut *tx)
            .await
            .map_err(error_almacen)?;
        tx.commit().await.map_err(error_almacen)?;
        fila.map(
            |(id, chat, autor, tipo, contenido, plantilla, entrega, enviado_en)| {
                Ok(MensajeCargado {
                    id: MensajeId::desde(id),
                    conversacion: ConversacionId::desde(chat),
                    autor: autor.map(UsuarioId::desde),
                    tipo: TipoMensaje::desde_texto(&tipo).map_err(corrupto)?,
                    contenido,
                    plantilla: plantilla.map(PlantillaId::desde),
                    entrega: entrega
                        .as_deref()
                        .map(EstadoEntrega::desde_texto)
                        .transpose()
                        .map_err(corrupto)?,
                    enviado_en,
                })
            },
        )
        .transpose()
    }
}

impl GuardarReenvio for EscrituraChatsPg {
    /// Bloquea primero la salida ([`bloquear_salida`]: siempre antes que el mensaje, para que quien la vacíe algún día no se interbloquee con el reenvío) y corre [`SQL_REENVIAR`], más la fila de
    /// auditoría `reenviar` (con el estado de antes y de ahora, sin el texto). Si ya no estaba fallido (otro lo reenvió o
    /// quien envía lo confirmó), el chat ya no es de `persona` o la plantilla dejó de estar aprobada, es un conflicto.
    async fn guardar_reenvio(
        &self,
        autor: &Autor,
        empresa: EmpresaId,
        persona: UsuarioId,
        mensaje: MensajeId,
    ) -> Result<(), ErrorGuardar> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        bloquear_salida(&mut tx, empresa, mensaje).await?;
        let (cambiados,): (i64,) = sqlx::query_as(SQL_REENVIAR)
            .bind(empresa.valor())
            .bind(mensaje.valor())
            .bind(persona.valor())
            .fetch_one(&mut *tx)
            .await
            .map_err(error_almacen)?;
        if cambiados == 0 {
            return Err(ErrorGuardar::ConflictoVersion);
        }
        let cambios = auditoria::cambios(
            json!({"estado_entrega": "fallido"}),
            json!({"estado_entrega": null}),
        )?;
        let evento = auditoria::evento(
            empresa,
            autor,
            "reenviar",
            ENTIDAD_MENSAJE,
            Some(mensaje.valor()),
            cambios,
        );
        auditoria::anotar(&mut tx, &evento).await?;
        tx.commit().await.map_err(error_almacen)?;
        Ok(())
    }
}

/// Sube `leida_hasta` del chat `$2` de la empresa `$1`, solo si su canal es de una marca que ve quien actúa o no tiene (`$3`, nulo si
/// ve todas; spec 028). La marca se lee del canal en la misma sentencia: no hay otro viaje.
const SQL_LEIDO: &str = concat!(
    "UPDATE conversaciones.conversaciones c SET leida_hasta = now() WHERE c.empresa_id = $1 AND c.id = $2 AND ",
    marcas_sql!(
        "(SELECT ca.marca_id FROM conversaciones.canales ca WHERE ca.empresa_id = c.empresa_id AND ca.id = c.canal_id)",
        "$3"
    ),
    " RETURNING c.id"
);

impl GuardarLectura for EscrituraChatsPg {
    /// `UPDATE` de `leida_hasta` del chat ([`SQL_LEIDO`]; si no es de la empresa o es de una marca que no se ve, no toca nada y no
    /// existe) y la fila de auditoría `marcar_leido`, en una transacción.
    async fn marcar_leido(
        &self,
        autor: &Autor,
        empresa: EmpresaId,
        marcas: &MarcasVisibles,
        conversacion: ConversacionId,
    ) -> Result<(), ErrorGuardar> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let id: Option<Uuid> = sqlx::query_scalar(SQL_LEIDO)
            .bind(empresa.valor())
            .bind(conversacion.valor())
            .bind(marcas.como_filtro())
            .fetch_optional(&mut *tx)
            .await
            .map_err(error_almacen)?;
        let id = id.ok_or(ErrorGuardar::NoExiste)?;
        let cambios = auditoria::cambios(Value::Null, json!({"leido": true}))?;
        let evento = auditoria::evento(empresa, autor, "marcar_leido", ENTIDAD_CHAT, Some(id), cambios);
        auditoria::anotar(&mut tx, &evento).await?;
        tx.commit().await.map_err(error_almacen)?;
        Ok(())
    }
}
