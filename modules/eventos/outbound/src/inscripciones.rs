//! Lado de los comandos de la inscripción: cargarla para cambiarla, inscribir (la fecha se bloquea, así que dos inscripciones a
//! la vez por el último cupo no pasan de los cupos y dos códigos a la vez no se repiten) y guardar un cambio solo si la fila sigue
//! como se leyó. El pedido de ventas se crea en la MISMA transacción por [`VentasEnTransaccion`].

use crate::auditoria::{self, INSCRIPCION};
use crate::escritura::{EscrituraEventosPg, error_al_guardar, error_de_ventas};
use crate::filas::{FilaInscripcion, columnas_de_inscripcion, corrupto, sin_cumplidas};
use crate::ventas::VentasEnTransaccion;
use eventos_api::{InscripcionId, PedidoItemId, ProductoId};
use eventos_application::{
    CargarInscripcion, ErrorGuardar, GuardarInscripcion, InscripcionCargada, InscripcionHecha,
    NuevaInscripcionPedida,
};
use eventos_domain::{
    CodigoEntrada, Cupos, EsperaDeCupo, EstadoInscripcion, Inscripcion, NuevaInscripcion, Oferta,
    alcanza_para, cupos_libres_de_cifras,
};
use kernel::{ActorTipo, Autor, EmpresaId, ErrorAlmacen};
use plataforma::bd::{error_almacen, transaccion_de, viola_unica};
use serde_json::json;
use sqlx::PgConnection;
use time::OffsetDateTime;
use uuid::Uuid;
use ventas_api::{ItemNuevo, ItemPedidoId, PedidoNuevo};

/// Lo que dicen las ofertas de la lista de una fecha, para contar las vigentes con el dominio.
pub(crate) async fn ofertas_vigentes(
    c: &mut PgConnection,
    empresa: EmpresaId,
    fecha: Uuid,
    excepto_contacto: Option<Uuid>,
    ahora: OffsetDateTime,
) -> Result<u32, ErrorAlmacen> {
    let filas: Vec<(
        Uuid,
        OffsetDateTime,
        Option<OffsetDateTime>,
        Option<OffsetDateTime>,
    )> = sqlx::query_as(concat!(
        "SELECT l.contacto_id, l.desde, l.ofrecido_en, l.ofrecido_hasta FROM eventos.lista_espera l
             WHERE l.empresa_id = $1 AND l.fecha_evento_id = $2 AND ",
        sin_cumplidas!()
    ))
    .bind(empresa.valor())
    .bind(fecha)
    .fetch_all(&mut *c)
    .await
    .map_err(error_almacen)?;
    let mut vigentes = 0u32;
    for (contacto, desde, en, hasta) in filas {
        if excepto_contacto == Some(contacto) {
            continue;
        }
        let oferta = match (en, hasta) {
            (Some(en), Some(hasta)) => Some(Oferta::restaurar(en, hasta).map_err(corrupto)?),
            _ => None,
        };
        let espera = EsperaDeCupo::restaurar(kernel::ContactoId::desde(contacto), desde, oferta);
        if espera.tiene_oferta_vigente(ahora) {
            vigentes = vigentes
                .checked_add(1)
                .ok_or_else(|| corrupto("demasiadas ofertas"))?;
        }
    }
    Ok(vigentes)
}

/// Las personas que ocupan cupo en una fecha: Σ(1 + acompañantes) de las no canceladas.
pub(crate) async fn personas_ocupadas(
    c: &mut PgConnection,
    empresa: EmpresaId,
    fecha: Uuid,
) -> Result<u32, ErrorAlmacen> {
    let n: i64 = sqlx::query_scalar(
        "SELECT COALESCE(SUM(1 + acompanantes), 0)::bigint FROM eventos.inscripciones
         WHERE empresa_id = $1 AND fecha_evento_id = $2 AND estado <> 'cancelada'",
    )
    .bind(empresa.valor())
    .bind(fecha)
    .fetch_one(&mut *c)
    .await
    .map_err(error_almacen)?;
    u32::try_from(n).map_err(corrupto)
}

/// Bloquea la fecha (`FOR UPDATE`) y devuelve su evento y sus cupos: quien llega después espera su turno.
pub(crate) async fn bloquear_fecha(
    c: &mut PgConnection,
    empresa: EmpresaId,
    fecha: Uuid,
) -> Result<(Uuid, Cupos), ErrorGuardar> {
    let fila: Option<(Uuid, Option<i32>)> = sqlx::query_as(
        "SELECT producto_id, cupos FROM eventos.fechas_evento WHERE empresa_id = $1 AND id = $2 FOR UPDATE",
    )
    .bind(empresa.valor())
    .bind(fecha)
    .fetch_optional(&mut *c)
    .await
    .map_err(error_almacen)?;
    let (producto, cupos) = fila.ok_or(ErrorGuardar::NoExiste)?;
    Ok((
        producto,
        Cupos::desde_base(cupos).map_err(|e| ErrorGuardar::Almacen(corrupto(e)))?,
    ))
}

impl<V: Send + Sync> CargarInscripcion for EscrituraEventosPg<V> {
    /// La inscripción por su id, con la seguridad por fila de la empresa.
    async fn por_id(
        &self,
        empresa: EmpresaId,
        id: InscripcionId,
    ) -> Result<Option<InscripcionCargada>, ErrorAlmacen> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let fila: Option<FilaInscripcion> = sqlx::query_as(concat!(
            "SELECT ",
            columnas_de_inscripcion!(),
            " FROM eventos.inscripciones i JOIN eventos.fechas_evento f ON f.empresa_id = i.empresa_id AND f.id = i.fecha_evento_id
              WHERE i.empresa_id = $1 AND i.id = $2"
        ))
        .bind(empresa.valor())
        .bind(id.valor())
        .fetch_optional(&mut *tx)
        .await
        .map_err(error_almacen)?;
        fila.map(FilaInscripcion::a_dominio).transpose()
    }

    /// La inscripción de un evento por el código de su entrada.
    async fn por_codigo(
        &self,
        empresa: EmpresaId,
        producto: ProductoId,
        codigo: &CodigoEntrada,
    ) -> Result<Option<InscripcionCargada>, ErrorAlmacen> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let fila: Option<FilaInscripcion> = sqlx::query_as(concat!(
            "SELECT ",
            columnas_de_inscripcion!(),
            " FROM eventos.inscripciones i JOIN eventos.fechas_evento f ON f.empresa_id = i.empresa_id AND f.id = i.fecha_evento_id
              WHERE i.empresa_id = $1 AND f.producto_id = $2 AND i.codigo = $3"
        ))
        .bind(empresa.valor())
        .bind(producto.valor())
        .bind(codigo.to_string())
        .fetch_optional(&mut *tx)
        .await
        .map_err(error_almacen)?;
        fila.map(FilaInscripcion::a_dominio).transpose()
    }
}

/// El siguiente número de código del prefijo dentro de la empresa. Se pide con un candado de la transacción por empresa y
/// prefijo, así dos inscripciones a la vez (de fechas distintas) no toman el mismo número.
async fn siguiente_numero(
    c: &mut PgConnection,
    empresa: EmpresaId,
    prefijo: &str,
) -> Result<u32, ErrorAlmacen> {
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1, 0))")
        .bind(format!("eventos.codigo:{empresa}:{prefijo}"))
        .execute(&mut *c)
        .await
        .map_err(error_almacen)?;
    let ultimo: i64 = sqlx::query_scalar(
        "SELECT COALESCE(MAX(split_part(codigo, '-', 2)::bigint), 0) FROM eventos.inscripciones
         WHERE empresa_id = $1 AND split_part(codigo, '-', 1) = $2",
    )
    .bind(empresa.valor())
    .bind(prefijo)
    .fetch_one(&mut *c)
    .await
    .map_err(error_almacen)?;
    u32::try_from(ultimo + 1).map_err(corrupto)
}

impl<V: VentasEnTransaccion> GuardarInscripcion for EscrituraEventosPg<V> {
    /// Inscribe en UNA transacción: bloquea la fecha, comprueba los cupos libres con el dominio (la oferta del propio contacto no
    /// cuenta), crea el pedido de ventas si no es gratis (cantidad 1 + acompañantes: cada persona paga), asigna el código y guarda.
    async fn inscribir(
        &self,
        empresa: EmpresaId,
        autor: &Autor,
        p: &NuevaInscripcionPedida,
    ) -> Result<InscripcionHecha, ErrorGuardar> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let (producto, cupos) = bloquear_fecha(&mut tx, empresa, p.fecha.valor()).await?;
        if producto != p.producto.valor() {
            return Err(ErrorGuardar::NoExiste);
        }
        // La fecha sigue bloqueada. Un reintento de la misma landing recupera la reserva antes de contar el cupo que ya usó.
        if autor.tipo() == ActorTipo::Sistema
            && let Some(lead) = p.lead
        {
            let previa: Option<FilaInscripcion> = sqlx::query_as(concat!(
                "SELECT ", columnas_de_inscripcion!(),
                " FROM eventos.inscripciones i JOIN eventos.fechas_evento f ON f.empresa_id = i.empresa_id AND f.id = i.fecha_evento_id
                  WHERE i.empresa_id = $1 AND i.fecha_evento_id = $2 AND i.contacto_id = $3 AND i.lead_id = $4"
            ))
            .bind(empresa.valor())
            .bind(p.fecha.valor())
            .bind(p.contacto.valor())
            .bind(lead.valor())
            .fetch_optional(&mut *tx)
            .await
            .map_err(error_almacen)?;
            if let Some(fila) = previa {
                let anterior = fila.a_dominio()?;
                if anterior.inscripcion.estado() == EstadoInscripcion::Cancelada {
                    return Err(ErrorGuardar::YaInscrito);
                }
                tx.commit().await.map_err(error_almacen)?;
                return Ok(InscripcionHecha {
                    id: anterior.id,
                    inscripcion: anterior.inscripcion,
                    pedido_item: anterior.pedido_item,
                });
            }
        }
        let ocupados = personas_ocupadas(&mut tx, empresa, p.fecha.valor()).await?;
        let ofertas = ofertas_vigentes(
            &mut tx,
            empresa,
            p.fecha.valor(),
            Some(p.contacto.valor()),
            p.ahora,
        )
        .await?;
        let libres = cupos_libres_de_cifras(cupos, ocupados, ofertas)
            .map_err(|e| ErrorGuardar::Almacen(corrupto(e)))?;
        if !alcanza_para(libres, p.acompanantes.personas()) {
            return Err(ErrorGuardar::SinCupo);
        }
        let numero = siguiente_numero(&mut tx, empresa, p.prefijo.como_texto()).await?;
        let codigo = CodigoEntrada::nuevo(p.prefijo.clone(), numero)
            .map_err(|e| ErrorGuardar::Almacen(corrupto(e)))?;
        let pedido_item = if p.gratuita {
            None
        } else {
            let pedido = PedidoNuevo {
                contacto: p.contacto,
                oportunidad: None,
                creado_por: p.creado_por,
                moneda: crate::escritura::codigo_de_moneda(p.moneda).into(),
                items: vec![ItemNuevo {
                    producto: ventas_api::ProductoId::desde(p.producto.valor()),
                    cantidad: p.acompanantes.personas(),
                    precio_unitario_centimos: None,
                    descuento_centimos: 0,
                }],
            };
            let creado = self
                .ventas
                .crear_pedido(&mut tx, empresa, autor, pedido)
                .await
                .map_err(error_de_ventas)?;
            creado.items.first().map(|i| PedidoItemId::desde(i.valor()))
        };
        let inscripcion = Inscripcion::registrar(NuevaInscripcion {
            codigo,
            acompanantes: p.acompanantes,
            limite_pago: p.limite_pago,
            gratuita: p.gratuita,
            ahora: p.ahora,
        });
        let id: Uuid = sqlx::query_scalar(
            "INSERT INTO eventos.inscripciones
               (empresa_id, fecha_evento_id, contacto_id, lead_id, pedido_item_id, codigo, estado, acompanantes, limite_pago, registrada_en)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10) RETURNING id",
        )
        .bind(empresa.valor())
        .bind(p.fecha.valor())
        .bind(p.contacto.valor())
        .bind(p.lead.map(|l| l.valor()))
        .bind(pedido_item.map(PedidoItemId::valor))
        .bind(inscripcion.codigo().to_string())
        .bind(inscripcion.estado().como_texto())
        .bind(i16::try_from(inscripcion.acompanantes().cuantos()).map_err(|e| ErrorGuardar::Almacen(corrupto(e)))?)
        .bind(inscripcion.limite_pago())
        .bind(inscripcion.registrada_en())
        .fetch_one(&mut *tx)
        .await
        .map_err(|e| {
            if viola_unica(&e, "inscripciones_una_por_contacto") {
                ErrorGuardar::YaInscrito
            } else {
                error_al_guardar(e)
            }
        })?;
        let despues = json!({
            "fecha_id": p.fecha.valor(),
            "contacto_id": p.contacto.valor(),
            "estado": inscripcion.estado().como_texto(),
            "personas": p.acompanantes.personas(),
        });
        auditoria::al_crear(&mut tx, autor, empresa, INSCRIPCION, id, despues).await?;
        tx.commit().await.map_err(error_almacen)?;
        Ok(InscripcionHecha {
            id: InscripcionId::desde(id),
            inscripcion,
            pedido_item,
        })
    }

    /// Guarda el cambio de estado, llegada o grupo solo si la fila sigue como `antes`; si no, `Conflicto`.
    async fn guardar_cambio(
        &self,
        empresa: EmpresaId,
        autor: &Autor,
        id: InscripcionId,
        antes: &Inscripcion,
        despues: &Inscripcion,
    ) -> Result<(), ErrorGuardar> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        aplicar_cambio(&mut tx, empresa, autor, id.valor(), antes, despues).await?;
        let se_cancela = despues.estado() == EstadoInscripcion::Cancelada
            && antes.estado() != EstadoInscripcion::Cancelada;
        if se_cancela {
            anular_su_pedido(&mut tx, &self.ventas, empresa, autor, id).await?;
        }
        tx.commit().await.map_err(error_almacen)?;
        Ok(())
    }
}

/// Al cancelar una inscripción con pedido, anula ese pedido en la MISMA transacción (aclarado 22): lo cobrado queda como excepción
/// para devolverlo y ningún pago suyo se puede aprobar. Una gratuita no tiene pedido. Lo usa `guardar_cambio`.
async fn anular_su_pedido<V: VentasEnTransaccion>(
    tx: &mut PgConnection,
    ventas: &V,
    empresa: EmpresaId,
    autor: &Autor,
    id: InscripcionId,
) -> Result<(), ErrorGuardar> {
    let item: Option<Uuid> = sqlx::query_scalar(
        "SELECT pedido_item_id FROM eventos.inscripciones WHERE empresa_id = $1 AND id = $2",
    )
    .bind(empresa.valor())
    .bind(id.valor())
    .fetch_one(&mut *tx)
    .await
    .map_err(error_almacen)?;
    if let Some(item) = item {
        ventas
            .anular_pedido_del_item(tx, empresa, autor, ItemPedidoId::desde(item))
            .await
            .map_err(error_de_ventas)?;
    }
    Ok(())
}

/// El `UPDATE` de un cambio de inscripción con la comparación con el estado de antes, y su auditoría. Lo usan `guardar_cambio` y
/// el enganche (que confirma la inscripción dentro de la transacción del pago).
pub(crate) async fn aplicar_cambio(
    c: &mut PgConnection,
    empresa: EmpresaId,
    autor: &Autor,
    id: Uuid,
    antes: &Inscripcion,
    despues: &Inscripcion,
) -> Result<(), ErrorGuardar> {
    let cambiadas = sqlx::query(
        "UPDATE eventos.inscripciones SET estado = $3, llegada_en = $4, en_grupo_en = $5
         WHERE empresa_id = $1 AND id = $2 AND estado = $6 AND llegada_en IS NOT DISTINCT FROM $7
           AND en_grupo_en IS NOT DISTINCT FROM $8",
    )
    .bind(empresa.valor())
    .bind(id)
    .bind(despues.estado().como_texto())
    .bind(despues.llegada_en())
    .bind(despues.en_grupo_en())
    .bind(antes.estado().como_texto())
    .bind(antes.llegada_en())
    .bind(antes.en_grupo_en())
    .execute(&mut *c)
    .await
    .map_err(error_al_guardar)?
    .rows_affected();
    if cambiadas == 0 {
        let existe: Option<Uuid> =
            sqlx::query_scalar("SELECT id FROM eventos.inscripciones WHERE empresa_id = $1 AND id = $2")
                .bind(empresa.valor())
                .bind(id)
                .fetch_optional(&mut *c)
                .await
                .map_err(error_almacen)?;
        return Err(if existe.is_some() {
            ErrorGuardar::Conflicto
        } else {
            ErrorGuardar::NoExiste
        });
    }
    let hora = |h: Option<OffsetDateTime>| json!(h.map(OffsetDateTime::unix_timestamp));
    let diferencias = [
        (
            "estado",
            json!(antes.estado().como_texto()),
            json!(despues.estado().como_texto()),
        ),
        ("llegada_en", hora(antes.llegada_en()), hora(despues.llegada_en())),
        (
            "en_grupo_en",
            hora(antes.en_grupo_en()),
            hora(despues.en_grupo_en()),
        ),
    ]
    .into_iter()
    .filter(|(_, a, d)| a != d)
    .collect();
    auditoria::al_cambiar(c, autor, empresa, "cambiar", INSCRIPCION, id, diferencias).await?;
    Ok(())
}
