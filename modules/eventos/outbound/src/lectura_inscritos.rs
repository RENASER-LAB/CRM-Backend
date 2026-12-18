//! Lado de las consultas: los inscritos de un evento, el contador y la búsqueda de la puerta, los asistentes y la lista de espera.
//! SQL directo que devuelve vistas. La lista de espera deja fuera a quienes ya tienen una inscripción no cancelada en la fecha
//! (su oferta quedó cumplida, aclarado 8 del dueño); el orden de la cola lo calcula la aplicación con el dominio.

use crate::filas::sin_cumplidas;
use crate::lectura::LecturaEventosPg;
use eventos_api::{EsperaId, FechaEventoId, InscripcionId, PedidoItemId, ProductoId};
use eventos_application::{
    AsistenteLeido, ContadorLeido, EsperaLeida, InscritoDeProducto, InscritoLeido, LeerEspera, LeerInscritos,
};
use kernel::{ContactoId, EmpresaId, ErrorAlmacen, Limite};
use plataforma::bd::{error_almacen, transaccion_de};
use time::OffsetDateTime;
use uuid::Uuid;

/// Las columnas de un inscrito, con las de su fecha para filtrar por evento. Es una macro para que cada sentencia siga siendo un
/// literal.
macro_rules! columnas_de_inscrito {
    () => {
        "i.id, i.fecha_evento_id, i.contacto_id, i.pedido_item_id, i.codigo, i.estado, i.acompanantes, i.limite_pago, \
         i.registrada_en, i.llegada_en, i.en_grupo_en"
    };
}

type FilaInscrito = (
    Uuid,
    Uuid,
    Uuid,
    Option<Uuid>,
    String,
    String,
    i16,
    Option<OffsetDateTime>,
    OffsetDateTime,
    Option<OffsetDateTime>,
    Option<OffsetDateTime>,
);

/// Una inscripción con el id de su evento al frente.
type FilaConProducto = (
    Uuid,
    Uuid,
    Uuid,
    Uuid,
    Option<Uuid>,
    String,
    String,
    i16,
    Option<OffsetDateTime>,
    OffsetDateTime,
    Option<OffsetDateTime>,
    Option<OffsetDateTime>,
);

/// Arma la vista de un inscrito con lo leído.
fn inscrito(f: FilaInscrito) -> Result<InscritoLeido, ErrorAlmacen> {
    let (
        id,
        fecha,
        contacto,
        item,
        codigo,
        estado,
        acompanantes,
        limite_pago,
        registrada_en,
        llegada_en,
        en_grupo_en,
    ) = f;
    Ok(InscritoLeido {
        id: InscripcionId::desde(id),
        fecha: FechaEventoId::desde(fecha),
        contacto: ContactoId::desde(contacto),
        pedido_item: item.map(PedidoItemId::desde),
        codigo,
        estado,
        acompanantes: u16::try_from(acompanantes).map_err(|e| ErrorAlmacen::Interno(e.to_string()))?,
        limite_pago,
        registrada_en,
        llegada_en,
        en_grupo_en,
    })
}

/// Una fila de la lista de espera: id, fecha, contacto, desde cuándo espera y su oferta.
type FilaDeEspera = (
    Uuid,
    Uuid,
    Uuid,
    OffsetDateTime,
    Option<OffsetDateTime>,
    Option<OffsetDateTime>,
);

impl LeerInscritos for LecturaEventosPg {
    /// Un lote de las inscripciones con pedido de todos esos eventos (canceladas incluidas), de la más nueva a la más vieja,
    /// hasta `tope`, después de `despues` por (hora de registro, id).
    async fn de_pago_de_eventos(
        &self,
        empresa: EmpresaId,
        productos: &[ProductoId],
        tope: u32,
        despues: Option<(OffsetDateTime, InscripcionId)>,
    ) -> Result<Vec<InscritoDeProducto>, ErrorAlmacen> {
        let ids: Vec<Uuid> = productos.iter().map(|p| p.valor()).collect();
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let filas: Vec<FilaConProducto> = sqlx::query_as(concat!(
            "SELECT f.producto_id, ",
            columnas_de_inscrito!(),
            " FROM eventos.inscripciones i JOIN eventos.fechas_evento f ON f.empresa_id = i.empresa_id AND f.id = i.fecha_evento_id
              WHERE i.empresa_id = $1 AND f.producto_id = ANY($2) AND i.pedido_item_id IS NOT NULL
                AND ($4::timestamptz IS NULL OR (i.registrada_en, i.id) < ($4, $5))
              ORDER BY i.registrada_en DESC, i.id DESC LIMIT $3"
        ))
        .bind(empresa.valor())
        .bind(&ids)
        .bind(i64::from(tope))
        .bind(despues.map(|d| d.0))
        .bind(despues.map(|d| d.1.valor()))
        .fetch_all(&mut *tx)
        .await
        .map_err(error_almacen)?;
        filas
            .into_iter()
            .map(|(p, a, b, c, d, e, f, g, h, i, j, k)| {
                Ok(InscritoDeProducto {
                    producto: ProductoId::desde(p),
                    inscrito: inscrito((a, b, c, d, e, f, g, h, i, j, k))?,
                })
            })
            .collect()
    }

    /// Quiénes llegaron a esos eventos (las no canceladas con llegada), en un solo viaje.
    async fn asistentes_de(
        &self,
        empresa: EmpresaId,
        productos: &[ProductoId],
    ) -> Result<Vec<AsistenteLeido>, ErrorAlmacen> {
        let ids: Vec<Uuid> = productos.iter().map(|p| p.valor()).collect();
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let filas: Vec<(Uuid, Uuid, OffsetDateTime)> = sqlx::query_as(
            "SELECT f.producto_id, i.contacto_id, i.llegada_en FROM eventos.inscripciones i
             JOIN eventos.fechas_evento f ON f.empresa_id = i.empresa_id AND f.id = i.fecha_evento_id
             WHERE i.empresa_id = $1 AND f.producto_id = ANY($2) AND i.llegada_en IS NOT NULL AND i.estado <> 'cancelada'",
        )
        .bind(empresa.valor())
        .bind(&ids)
        .fetch_all(&mut *tx)
        .await
        .map_err(error_almacen)?;
        Ok(filas
            .into_iter()
            .map(|(p, c, llegada_en)| AsistenteLeido {
                producto: ProductoId::desde(p),
                contacto: ContactoId::desde(c),
                llegada_en,
            })
            .collect())
    }

    /// Todos los inscritos de un evento, por orden de registro.
    async fn de_evento(
        &self,
        empresa: EmpresaId,
        producto: ProductoId,
        limite: Limite,
    ) -> Result<Vec<InscritoLeido>, ErrorAlmacen> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let filas: Vec<FilaInscrito> = sqlx::query_as(concat!(
            "SELECT ",
            columnas_de_inscrito!(),
            " FROM eventos.inscripciones i JOIN eventos.fechas_evento f ON f.empresa_id = i.empresa_id AND f.id = i.fecha_evento_id
              WHERE i.empresa_id = $1 AND f.producto_id = $2 ORDER BY i.registrada_en, i.id LIMIT $3"
        ))
        .bind(empresa.valor())
        .bind(producto.valor())
        .bind(i64::from(limite.valor()))
        .fetch_all(&mut *tx)
        .await
        .map_err(error_almacen)?;
        filas.into_iter().map(inscrito).collect()
    }

    /// Las personas que llegaron de las que se esperan, en todo el evento: cada inscripción no cancelada cuenta 1 más sus
    /// acompañantes.
    async fn contador(
        &self,
        empresa: EmpresaId,
        producto: ProductoId,
    ) -> Result<ContadorLeido, ErrorAlmacen> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let (llegaron, esperados): (i64, i64) = sqlx::query_as(
            "SELECT COALESCE(SUM(1 + i.acompanantes) FILTER (WHERE i.llegada_en IS NOT NULL), 0)::bigint,
                    COALESCE(SUM(1 + i.acompanantes), 0)::bigint
             FROM eventos.inscripciones i JOIN eventos.fechas_evento f ON f.empresa_id = i.empresa_id AND f.id = i.fecha_evento_id
             WHERE i.empresa_id = $1 AND f.producto_id = $2 AND i.estado <> 'cancelada'",
        )
        .bind(empresa.valor())
        .bind(producto.valor())
        .fetch_one(&mut *tx)
        .await
        .map_err(error_almacen)?;
        Ok(ContadorLeido {
            llegaron: u32::try_from(llegaron).unwrap_or(u32::MAX),
            esperados: u32::try_from(esperados).unwrap_or(u32::MAX),
        })
    }

    /// Los inscritos que coinciden con la búsqueda de la puerta: por el código ya normalizado o por alguno de esos contactos.
    async fn de_puerta(
        &self,
        empresa: EmpresaId,
        producto: ProductoId,
        codigo: Option<&str>,
        contactos: &[ContactoId],
        limite: Limite,
    ) -> Result<Vec<InscritoLeido>, ErrorAlmacen> {
        let contactos: Vec<Uuid> = contactos.iter().map(|c| c.valor()).collect();
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let filas: Vec<FilaInscrito> = sqlx::query_as(concat!(
            "SELECT ",
            columnas_de_inscrito!(),
            " FROM eventos.inscripciones i JOIN eventos.fechas_evento f ON f.empresa_id = i.empresa_id AND f.id = i.fecha_evento_id
              WHERE i.empresa_id = $1 AND f.producto_id = $2 AND (i.codigo = $3 OR i.contacto_id = ANY($4))
              ORDER BY i.registrada_en, i.id LIMIT $5"
        ))
        .bind(empresa.valor())
        .bind(producto.valor())
        .bind(codigo)
        .bind(&contactos)
        .bind(i64::from(limite.valor()))
        .fetch_all(&mut *tx)
        .await
        .map_err(error_almacen)?;
        filas.into_iter().map(inscrito).collect()
    }
}

impl LeerEspera for LecturaEventosPg {
    /// Quienes esperan en las fechas de un evento, sin los que ya se inscribieron; el orden de la cola lo calcula la aplicación.
    async fn de_evento(
        &self,
        empresa: EmpresaId,
        producto: ProductoId,
        limite: Limite,
    ) -> Result<Vec<EsperaLeida>, ErrorAlmacen> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let filas: Vec<FilaDeEspera> = sqlx::query_as(concat!(
                "SELECT l.id, l.fecha_evento_id, l.contacto_id, l.desde, l.ofrecido_en, l.ofrecido_hasta
                 FROM eventos.lista_espera l JOIN eventos.fechas_evento f ON f.empresa_id = l.empresa_id AND f.id = l.fecha_evento_id
                 WHERE l.empresa_id = $1 AND f.producto_id = $2 AND ",
                sin_cumplidas!(),
                " ORDER BY l.desde, l.id LIMIT $3"
            ))
            .bind(empresa.valor())
            .bind(producto.valor())
            .bind(i64::from(limite.valor()))
            .fetch_all(&mut *tx)
            .await
            .map_err(error_almacen)?;
        Ok(filas
            .into_iter()
            .map(|(id, fecha, contacto, desde, en, hasta)| EsperaLeida {
                id: EsperaId::desde(id),
                fecha: FechaEventoId::desde(fecha),
                contacto: ContactoId::desde(contacto),
                desde,
                ofrecido_en: en,
                ofrecido_hasta: hasta,
            })
            .collect())
    }
}
