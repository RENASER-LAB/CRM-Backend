//! El registro desde una landing en PostgreSQL (spec 022): implementa [`GuardarLeadDeLanding`] sobre el mismo pool de la escritura.
//! Todo corre en una transacción fijada a la empresa (seguridad por fila): el lead, sus respuestas, la oportunidad (nueva con su
//! historial y su cadencia, o la abierta que ya había) y la auditoría. La idempotencia la da la restricción única
//! `leads_origen_externo_unico`; una sola abierta por contacto y marca, el índice parcial de la 0004. Lo que solo lee de leads
//! está aquí también (`buscar_registrado`), porque es parte de la misma decisión de idempotencia.

use crate::auditoria;
use crate::escritura::EscrituraSeguimientoPg;
use kernel::{Autor, ContactoId, EmpresaId, ErrorAlmacen, LeadId, OportunidadId, Version};
use plataforma::bd::{error_almacen, transaccion_de};
use seguimiento_application::ports::outbound::{GuardarLeadDeLanding, LeadGuardado};
use seguimiento_domain::{Etapa, NuevoLead, Oportunidad, Origen};
use serde_json::{Map, Value};
use uuid::Uuid;

/// Cuántas veces se intenta registrar cuando la oportunidad abierta que chocó se cerró antes de leerla: la siguiente ya la
/// puede crear. El tercero es solo margen.
const INTENTOS: usize = 3;

/// El resultado de un intento: lo guardado, o que otro pedido a la vez ya guardó ese `id_externo`, o que hay que reintentar.
enum Intento {
    Listo(LeadGuardado),
    YaEstaba,
    Reintentar,
}

/// El `datos_originales` del lead: de qué publicidad llegó y el código de campana tal como vino. Sin datos personales; `None`
/// si no vino nada.
fn datos_originales(n: &NuevoLead) -> Option<String> {
    let mut origen = Map::new();
    for (nombre, valor) in &n.publicidad {
        origen.insert((*nombre).to_owned(), Value::String(valor.clone()));
    }
    let mut todo = Map::new();
    if !origen.is_empty() {
        todo.insert("origen".into(), Value::Object(origen));
    }
    if let Some(codigo) = &n.codigo_campana {
        todo.insert("codigo_campana".into(), Value::String(codigo.clone()));
    }
    (!todo.is_empty()).then(|| Value::Object(todo).to_string())
}

impl EscrituraSeguimientoPg {
    /// Un intento de registrar, en una sola transacción: el lead con `ON CONFLICT DO NOTHING` (si no inserta, otro pedido ya
    /// lo guardó), sus respuestas, la oportunidad con `ON CONFLICT` sobre el índice parcial (si no inserta, se toma la abierta
    /// que ya había; si esa se cerró entremedio, hay que reintentar) y, si la creó, su historial y su cadencia. Anota
    /// `registrar_desde_landing` y, si creó la oportunidad, `crear`.
    async fn registrar_una_vez(
        &self,
        autor: &Autor,
        empresa: EmpresaId,
        contacto: ContactoId,
        n: &NuevoLead,
    ) -> Result<Intento, ErrorAlmacen> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let lead: Option<Uuid> = sqlx::query_scalar(
            "INSERT INTO seguimiento.leads
                 (empresa_id, contacto_id, campana_id, marca_id, origen, id_externo, datos_originales, calificado, puntaje,
                  recibido_en)
             VALUES ($1, $2, $3, $4, $5, $6, $7::text::jsonb, $8, $9, $10)
             ON CONFLICT ON CONSTRAINT leads_origen_externo_unico DO NOTHING
             RETURNING id",
        )
        .bind(empresa.valor())
        .bind(contacto.valor())
        .bind(n.campana.map(|c| c.valor()))
        .bind(n.marca.valor())
        .bind(n.origen.como_texto())
        .bind(&n.id_externo)
        .bind(datos_originales(n))
        .bind(n.calificado)
        .bind(n.puntaje)
        .bind(n.ingreso)
        .fetch_optional(&mut *tx)
        .await
        .map_err(error_almacen)?;
        let Some(lead) = lead else {
            return Ok(Intento::YaEstaba);
        };
        let preguntas: Vec<Uuid> = n.respuestas.iter().map(|(p, _)| p.valor()).collect();
        let textos: Vec<&str> = n.respuestas.iter().map(|(_, r)| r.as_str()).collect();
        sqlx::query(
            "INSERT INTO seguimiento.lead_respuestas (empresa_id, lead_id, pregunta_id, respuesta)
             SELECT $1, $2, t.pregunta, t.respuesta FROM unnest($3::uuid[], $4::text[]) AS t(pregunta, respuesta)",
        )
        .bind(empresa.valor())
        .bind(lead)
        .bind(preguntas)
        .bind(textos)
        .execute(&mut *tx)
        .await
        .map_err(error_almacen)?;
        let nueva: Option<Uuid> = sqlx::query_scalar(
            "INSERT INTO seguimiento.oportunidades
                 (empresa_id, contacto_id, marca_id, producto_id, lead_id, creado_en, actualizado_en)
             VALUES ($1, $2, $3, $4, $5, $6, $6)
             ON CONFLICT (empresa_id, contacto_id, marca_id) WHERE etapa NOT IN ('cliente', 'perdido') DO NOTHING
             RETURNING id",
        )
        .bind(empresa.valor())
        .bind(contacto.valor())
        .bind(n.marca.valor())
        .bind(n.producto)
        .bind(lead)
        .bind(n.ingreso)
        .fetch_optional(&mut *tx)
        .await
        .map_err(error_almacen)?;
        let oportunidad = match nueva {
            Some(id) => {
                self.armar_oportunidad(&mut tx, autor, empresa, contacto, id, n)
                    .await?;
                id
            }
            None => {
                let abierta: Option<Uuid> = sqlx::query_scalar(
                    "SELECT id FROM seguimiento.oportunidades
                     WHERE empresa_id = $1 AND contacto_id = $2 AND marca_id = $3 AND etapa NOT IN ('cliente', 'perdido')",
                )
                .bind(empresa.valor())
                .bind(contacto.valor())
                .bind(n.marca.valor())
                .fetch_optional(&mut *tx)
                .await
                .map_err(error_almacen)?;
                match abierta {
                    Some(id) => id,
                    // Se cerró entre el choque y la lectura: la transacción se deshace al soltarla y se vuelve a intentar.
                    None => return Ok(Intento::Reintentar),
                }
            }
        };
        let evento = auditoria::al_registrar_lead(autor, empresa, lead, n, nueva.is_some())?;
        auditoria::anotar(&mut tx, &evento).await?;
        tx.commit().await.map_err(error_almacen)?;
        Ok(Intento::Listo(LeadGuardado {
            contacto,
            lead: LeadId::desde(lead),
            oportunidad: OportunidadId::desde(oportunidad),
            nuevo: true,
        }))
    }

    /// La primera fila del historial, las cuatro tareas de la cadencia (sin responsable: la oportunidad nace sin asesor) y la
    /// fila `crear` de la auditoría de la oportunidad que se acaba de insertar.
    async fn armar_oportunidad(
        &self,
        tx: &mut sqlx::PgConnection,
        autor: &Autor,
        empresa: EmpresaId,
        contacto: ContactoId,
        id: Uuid,
        n: &NuevoLead,
    ) -> Result<(), ErrorAlmacen> {
        let canales: Vec<&str> = n.tareas.iter().map(|t| t.paso.canal.como_texto()).collect();
        let pasos: Vec<i16> = n.tareas.iter().map(|t| i16::from(t.paso.dia)).collect();
        let textos: Vec<&str> = n.tareas.iter().map(|t| t.paso.texto).collect();
        let vencen: Vec<time::OffsetDateTime> = n.tareas.iter().map(|t| t.vence_en).collect();
        sqlx::query(
            "WITH etapa AS (
                 INSERT INTO seguimiento.oportunidad_etapas (empresa_id, oportunidad_id, etapa, cambiado_por, cambiado_en)
                 VALUES ($1, $2, 'nuevo', NULL, $7))
             INSERT INTO seguimiento.tareas (empresa_id, oportunidad_id, canal, paso_cadencia, texto, vence_en)
             SELECT $1, $2, t.canal, t.paso, t.texto, t.vence
             FROM unnest($3::text[], $4::smallint[], $5::text[], $6::timestamptz[]) AS t(canal, paso, texto, vence)",
        )
        .bind(empresa.valor())
        .bind(id)
        .bind(canales)
        .bind(pasos)
        .bind(textos)
        .bind(vencen)
        .bind(n.ingreso)
        .execute(&mut *tx)
        .await
        .map_err(error_almacen)?;
        let oportunidad = Oportunidad {
            id: OportunidadId::desde(id),
            contacto,
            marca: n.marca,
            asesor: None,
            etapa: Etapa::Nuevo,
            motivo_perdida: None,
            atendido_en: None,
            version: Version(1),
            creado_en: n.ingreso,
        };
        let evento = auditoria::al_crear(autor, empresa, &oportunidad)?;
        auditoria::anotar(tx, &evento).await
    }
}

impl GuardarLeadDeLanding for EscrituraSeguimientoPg {
    /// Una sola sentencia: el lead de ese `(origen, id_externo)` con su contacto y su oportunidad (la que nació de él; si no la
    /// hay, la abierta de ese contacto y marca, y si no, la última). `None` si no hay lead. `nuevo` sale en `false`.
    async fn buscar_registrado(
        &self,
        empresa: EmpresaId,
        origen: Origen,
        id_externo: &str,
    ) -> Result<Option<LeadGuardado>, ErrorAlmacen> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let fila: Option<(Uuid, Uuid, Option<Uuid>)> = sqlx::query_as(
            "SELECT l.id, l.contacto_id,
                    (SELECT o.id FROM seguimiento.oportunidades o
                     WHERE o.empresa_id = l.empresa_id AND o.contacto_id = l.contacto_id
                       AND (o.lead_id = l.id OR o.marca_id = l.marca_id)
                     ORDER BY (o.lead_id = l.id) DESC, (o.etapa NOT IN ('cliente', 'perdido')) DESC, o.creado_en DESC, o.id DESC
                     LIMIT 1)
             FROM seguimiento.leads l
             WHERE l.empresa_id = $1 AND l.origen = $2 AND l.id_externo = $3",
        )
        .bind(empresa.valor())
        .bind(origen.como_texto())
        .bind(id_externo)
        .fetch_optional(&mut *tx)
        .await
        .map_err(error_almacen)?;
        match fila {
            None => Ok(None),
            Some((lead, contacto, Some(oportunidad))) => Ok(Some(LeadGuardado {
                contacto: ContactoId::desde(contacto),
                lead: LeadId::desde(lead),
                oportunidad: OportunidadId::desde(oportunidad),
                nuevo: false,
            })),
            // Un lead sin oportunidad no puede existir: se guardan en la misma transacción.
            Some(_) => Err(ErrorAlmacen::Interno("seguimiento: lead sin oportunidad".into())),
        }
    }

    /// Hasta [`INTENTOS`] veces [`EscrituraSeguimientoPg::registrar_una_vez`]. Si otro pedido a la vez ya guardó el `id_externo`,
    /// no queda nada de este y devuelve lo de ese pedido con `nuevo = false`.
    async fn registrar(
        &self,
        autor: &Autor,
        empresa: EmpresaId,
        contacto: ContactoId,
        nuevo: &NuevoLead,
    ) -> Result<LeadGuardado, ErrorAlmacen> {
        for _ in 0..INTENTOS {
            match self.registrar_una_vez(autor, empresa, contacto, nuevo).await? {
                Intento::Listo(g) => return Ok(g),
                Intento::YaEstaba => {
                    return self
                        .buscar_registrado(empresa, nuevo.origen, &nuevo.id_externo)
                        .await?
                        .ok_or(ErrorAlmacen::NoDisponible);
                }
                Intento::Reintentar => {}
            }
        }
        Err(ErrorAlmacen::Interno(
            "seguimiento: registrar no se resolvió tras varios intentos".into(),
        ))
    }
}
