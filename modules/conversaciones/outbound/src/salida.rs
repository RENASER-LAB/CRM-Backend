//! La cola de salida en PostgreSQL (D4): quien envíe por WhatsApp (todavía no existe) arrienda los mensajes del equipo por enviar y confirma su
//! entrega. Cada operación es una transacción corta (ARCH-06) fijada a su empresa, con su fila de auditoría como `sistema`.
//! Implementa [`ColaDeSalida`] sobre la misma [`EscrituraChatsPg`].
//!
//! **Orden de bloqueos (evita el interbloqueo 40P01):** todo lo que toca a la vez la fila de la salida y la del mensaje las bloquea
//! en el mismo orden, primero la SALIDA y después el MENSAJE. [`SQL_ARRENDAR`] lo hace por su forma (`vencidos` antes de
//! `fallidos`); [`ColaDeSalida::confirmar`] y el reenvío (`escritura.rs`) empiezan con [`bloquear_salida`].

use crate::auditoria::{self, ENTIDAD_MENSAJE};
use crate::escritura::EscrituraChatsPg;
use conversaciones_api::{ARRIENDO, ARRIENDOS_MAXIMOS, ConfirmacionDeEntrega, Entrega, MensajeParaEnviar};
use conversaciones_application::ports::outbound::{ColaDeSalida, ErrorGuardar};
use conversaciones_application::{a_la_api, al_dominio};
use conversaciones_domain::EstadoEntrega;
use kernel::{Autor, CanalId, ConversacionId, EmpresaId, ErrorAlmacen, MensajeId};
use plataforma::bd::{error_almacen, transaccion_de, viola_unica};
use serde_json::{Value, json};
use uuid::Uuid;

/// Arrienda el lote de UNA línea (`$5`; nunca toca mensajes de otro número) en UNA sentencia: da por fallidos los mensajes cuyo arriendo venció habiendo agotado sus intentos
/// (`vencidos`, y su mensaje queda `fallido`), toma los más antiguos pendientes o de arriendo vencido que no hayan agotado los
/// suyos (`FOR UPDATE SKIP LOCKED`: dos lectores a la vez no reciben el mismo), sube sus intentos y corre su arriendo. Devuelve
/// una fila por mensaje arrendado (`clase = 'arrendado'`, con lo necesario para enviarlo) y una por cada uno que se agotó.
/// También reserva las agotadas sin esperar a otros lectores. La siguiente pasada recoge las que queden libres.
const SQL_ARRENDAR: &str = "WITH propias AS (
        SELECT m.id FROM conversaciones.mensajes m WHERE m.empresa_id = $1 AND m.canal_id = $5),
    agotadas AS (
        SELECT mensaje_id FROM conversaciones.salidas
        WHERE empresa_id = $1 AND estado = 'arrendada' AND arrendada_hasta < now() AND intentos >= $3
          AND mensaje_id IN (SELECT id FROM propias)
        ORDER BY creado_en, mensaje_id FOR UPDATE SKIP LOCKED),
    vencidos AS (
        UPDATE conversaciones.salidas s SET estado = 'terminada', arrendada_hasta = NULL, actualizado_en = now()
        FROM agotadas a WHERE s.empresa_id = $1 AND s.mensaje_id = a.mensaje_id RETURNING s.mensaje_id),
    fallidos AS (
        UPDATE conversaciones.mensajes m SET estado_entrega = 'fallido'
        FROM vencidos v WHERE m.empresa_id = $1 AND m.id = v.mensaje_id AND m.estado_entrega IS NULL RETURNING m.id),
    tomados AS (
        SELECT mensaje_id FROM conversaciones.salidas
        WHERE empresa_id = $1 AND intentos < $3
          AND (estado = 'pendiente' OR (estado = 'arrendada' AND arrendada_hasta < now()))
          AND mensaje_id IN (SELECT id FROM propias)
        ORDER BY creado_en, mensaje_id LIMIT $2 FOR UPDATE SKIP LOCKED),
    arrendados AS (
        UPDATE conversaciones.salidas s SET
            estado = 'arrendada', intentos = s.intentos + 1,
            arrendada_hasta = now() + make_interval(secs => $4), actualizado_en = now()
        FROM tomados t WHERE s.empresa_id = $1 AND s.mensaje_id = t.mensaje_id RETURNING s.mensaje_id)
    SELECT 'arrendado' AS clase, m.id, m.conversacion_id, l.telefono_e164 AS desde_linea, c.contacto_telefono AS para,
           m.tipo, m.contenido, p.nombre AS plantilla_nombre, p.idioma AS plantilla_idioma, m.enviado_en,
           m.variables::text AS variables
    FROM arrendados a
    JOIN conversaciones.mensajes m ON m.empresa_id = $1 AND m.id = a.mensaje_id
    JOIN conversaciones.conversaciones c ON c.empresa_id = m.empresa_id AND c.id = m.conversacion_id
    LEFT JOIN conversaciones.lineas_whatsapp l ON l.empresa_id = c.empresa_id AND l.canal_id = c.canal_id
    LEFT JOIN conversaciones.plantillas p ON p.empresa_id = m.empresa_id AND p.id = m.plantilla_id
    UNION ALL
    SELECT 'agotado', v.mensaje_id, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL FROM vencidos v
    ORDER BY 1, 10, 2";

/// La fila de la salida de un mensaje, bloqueada hasta terminar la transacción. Es SIEMPRE lo primero que se bloquea (antes que el
/// mensaje): ver el orden de bloqueos al inicio del archivo.
const SQL_BLOQUEAR_SALIDA: &str =
    "SELECT 1 FROM conversaciones.salidas WHERE empresa_id = $1 AND mensaje_id = $2 FOR UPDATE";

/// El mensaje del equipo (o del sistema, una plantilla encolada) de esa línea con su estado de entrega, bloqueado hasta terminar
/// la transacción: dos confirmaciones a la vez se ordenan y cada una ve lo que dejó la otra. Va después de [`SQL_BLOQUEAR_SALIDA`].
const SQL_BLOQUEAR: &str = "SELECT estado_entrega FROM conversaciones.mensajes
    WHERE empresa_id = $1 AND id = $2 AND autor_tipo IN ('equipo', 'sistema') AND canal_id = $3 FOR UPDATE";

/// Bloquea la fila de la salida del mensaje (si la hay) con [`SQL_BLOQUEAR_SALIDA`], en la transacción en curso. La llaman
/// [`ColaDeSalida::confirmar`] y el reenvío, para bloquear salida y mensaje en el mismo orden que [`SQL_ARRENDAR`].
pub(crate) async fn bloquear_salida(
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

/// Cambia el estado del mensaje si la transición se permite (`$5`) y cierra su salida en la misma sentencia.
const SQL_CONFIRMAR: &str = "WITH m AS (
        UPDATE conversaciones.mensajes SET estado_entrega = $3, id_externo = COALESCE(id_externo, $4)
        WHERE empresa_id = $1 AND id = $2 AND $5::boolean RETURNING id)
    UPDATE conversaciones.salidas SET estado = 'terminada', arrendada_hasta = NULL, actualizado_en = now()
    WHERE empresa_id = $1 AND mensaje_id = $2 AND estado <> 'terminada'";

/// Una fila de [`SQL_ARRENDAR`].
#[derive(sqlx::FromRow)]
struct FilaSalida {
    clase: String,
    id: Uuid,
    conversacion_id: Option<Uuid>,
    desde_linea: Option<String>,
    para: Option<String>,
    tipo: Option<String>,
    contenido: Option<String>,
    plantilla_nombre: Option<String>,
    plantilla_idioma: Option<String>,
    /// Las variables de la plantilla como texto JSON (`["Ana","20 de diciembre"]`).
    variables: Option<String>,
}

impl ColaDeSalida for EscrituraChatsPg {
    /// Corre [`SQL_ARRENDAR`] en la transacción de la empresa y anota `arrendar` (con cuántos arrendó y cuántos agotó) solo si
    /// hubo algo. Un mensaje cuyo dato guardado no es válido no se entrega: se salta y queda en las trazas.
    async fn arrendar(
        &self,
        autor: &Autor,
        empresa: EmpresaId,
        linea: CanalId,
        limite: u16,
    ) -> Result<Vec<MensajeParaEnviar>, ErrorAlmacen> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let filas: Vec<FilaSalida> = sqlx::query_as(SQL_ARRENDAR)
            .bind(empresa.valor())
            .bind(i64::from(limite))
            .bind(i32::try_from(ARRIENDOS_MAXIMOS).unwrap_or(i32::MAX))
            .bind(ARRIENDO.as_secs_f64())
            .bind(linea.valor())
            .fetch_all(&mut *tx)
            .await
            .map_err(error_almacen)?;
        let agotados = filas.iter().filter(|f| f.clase == "agotado").count();
        let mut lote = Vec::new();
        for f in filas.into_iter().filter(|f| f.clase == "arrendado") {
            match (f.conversacion_id, f.desde_linea, f.tipo.as_deref(), f.contenido) {
                (Some(conversacion), Some(linea), Some(tipo @ ("texto" | "plantilla")), Some(contenido)) => {
                    let Ok(variables) = f
                        .variables
                        .as_deref()
                        .map_or(Ok(Vec::new()), serde_json::from_str::<Vec<String>>)
                    else {
                        tracing::error!(mensaje = %f.id, "mensaje de la cola con variables inválidas: no se entrega");
                        continue;
                    };
                    lote.push(MensajeParaEnviar {
                        id: MensajeId::desde(f.id),
                        conversacion: ConversacionId::desde(conversacion),
                        desde_linea: linea,
                        para_telefono: f.para,
                        tipo: if tipo == "texto" { "texto" } else { "plantilla" },
                        contenido,
                        plantilla: f.plantilla_nombre.zip(f.plantilla_idioma),
                        variables,
                    });
                }
                _ => {
                    tracing::error!(mensaje = %f.id, "mensaje de la cola con datos incompletos: no se entrega")
                }
            }
        }
        if !lote.is_empty() || agotados > 0 {
            let despues = json!({"cantidad": lote.len(), "agotados": agotados});
            let evento = auditoria::evento(
                empresa,
                autor,
                "arrendar",
                "salida",
                None,
                auditoria::cambios(Value::Null, despues)?,
            );
            auditoria::anotar(&mut tx, &evento).await?;
        }
        tx.commit().await.map_err(error_almacen)?;
        Ok(lote)
    }

    /// Bloquea primero su salida ([`bloquear_salida`]) y luego el mensaje ([`SQL_BLOQUEAR`]; si no es del equipo o de la
    /// empresa, no existe), decide con
    /// [`EstadoEntrega::puede_venir_de`] si la transición avanza y corre [`SQL_CONFIRMAR`] (que siempre cierra la salida; solo
    /// cambia el mensaje si avanza). Un `id_externo` ya usado por otro mensaje es un conflicto. Anota `confirmar_entrega` solo
    /// si avanzó. Devuelve el estado en que quedó.
    async fn confirmar(
        &self,
        autor: &Autor,
        empresa: EmpresaId,
        linea: CanalId,
        mensaje: MensajeId,
        c: &ConfirmacionDeEntrega,
    ) -> Result<Entrega, ErrorGuardar> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        bloquear_salida(&mut tx, empresa, mensaje).await?;
        let actual: Option<(Option<String>,)> = sqlx::query_as(SQL_BLOQUEAR)
            .bind(empresa.valor())
            .bind(mensaje.valor())
            .bind(linea.valor())
            .fetch_optional(&mut *tx)
            .await
            .map_err(error_almacen)?;
        let (actual,) = actual.ok_or(ErrorGuardar::NoExiste)?;
        let actual = actual
            .as_deref()
            .map(EstadoEntrega::desde_texto)
            .transpose()
            .map_err(|e| ErrorAlmacen::Interno(format!("mensaje con estado de entrega inválido: {e}")))?;
        let nuevo = al_dominio(c.estado);
        let avanza = nuevo.puede_venir_de(actual);
        sqlx::query(SQL_CONFIRMAR)
            .bind(empresa.valor())
            .bind(mensaje.valor())
            .bind(nuevo.codigo())
            .bind(c.id_externo.as_deref())
            .bind(avanza)
            .execute(&mut *tx)
            .await
            .map_err(|e| {
                if viola_unica(&e, "mensajes_externo_unico") {
                    ErrorGuardar::IdExternoRepetido
                } else {
                    ErrorGuardar::Almacen(error_almacen(e))
                }
            })?;
        if avanza {
            let cambios = auditoria::cambios(
                json!({"estado_entrega": actual.map(EstadoEntrega::codigo)}),
                json!({"estado_entrega": nuevo.codigo()}),
            )?;
            let evento = auditoria::evento(
                empresa,
                autor,
                "confirmar_entrega",
                ENTIDAD_MENSAJE,
                Some(mensaje.valor()),
                cambios,
            );
            auditoria::anotar(&mut tx, &evento).await?;
        }
        tx.commit().await.map_err(error_almacen)?;
        Ok(a_la_api(if avanza { nuevo } else { actual.unwrap_or(nuevo) }))
    }
}
