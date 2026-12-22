//! Lo que ventas pide de eventos DENTRO de la transacción de un cambio de pedido: confirmar la inscripción cuando se aprueba un
//! pago («pago aprobado confirma la inscripción»), cancelarla cuando se anula el pedido, y decir qué porcentaje de separación
//! tiene el evento de un pedido. Son funciones sobre la conexión de esa transacción, no tipos de ventas: `eventos-outbound` no
//! depende de `ventas-outbound` (arquitectura §3), así que quien las engancha al trait de ventas (`AlCambiarPedido`) y a su
//! puerto de separación es `apps/api`. Si algo falla devuelven error y ventas deshace todo el cambio, el pago incluido.

use crate::filas::{FilaInscripcion, columnas_de_inscripcion, corrupto};
use crate::inscripciones::aplicar_cambio;
use eventos_application::{ErrorDeEventos, ErrorGuardar};
use eventos_domain::EstadoInscripcion;
use kernel::{Autor, EmpresaId, ErrorAlmacen};
use plataforma::bd::error_almacen;
use sqlx::{PgConnection, PgPool};
use uuid::Uuid;

/// Qué se le hace a la inscripción de un ítem.
#[derive(Clone, Copy)]
enum Paso {
    Confirmar,
    Cancelar,
}

/// Aplica un paso a las inscripciones de esos ítems. Devuelve cuántas cambiaron. Una inscripción que ya estaba confirmada (o
/// cancelada) no cambia ni falla: el segundo pago de un pedido no repite la confirmación. Confirmar una cancelada falla y deshace
/// el cambio de ventas (aclarado 22), y cancelar a quien ya llegó también (aclarado 28): basta con que una de ellas haya ingresado.
/// Las filas se leen bloqueadas, así que una llegada que se marca a la vez se ve o espera.
async fn aplicar(
    c: &mut PgConnection,
    empresa: EmpresaId,
    autor: &Autor,
    items: &[Uuid],
    paso: Paso,
) -> Result<u32, ErrorDeEventos> {
    let filas: Vec<FilaInscripcion> = sqlx::query_as(concat!(
        "SELECT ",
        columnas_de_inscripcion!(),
        " FROM eventos.inscripciones i JOIN eventos.fechas_evento f ON f.empresa_id = i.empresa_id AND f.id = i.fecha_evento_id
          WHERE i.empresa_id = $1 AND i.pedido_item_id = ANY($2) ORDER BY i.id FOR UPDATE OF i"
    ))
    .bind(empresa.valor())
    .bind(items)
    .fetch_all(&mut *c)
    .await
    .map_err(error_almacen)?;
    let mut cambiadas = 0u32;
    for fila in filas {
        let cargada = fila.a_dominio()?;
        let mut despues = cargada.inscripcion.clone();
        let estado = cargada.inscripcion.estado();
        match (paso, estado) {
            // Ya estaba como se pide: el segundo pago no repite la confirmación, ni un segundo anulado la cancelación.
            (Paso::Confirmar, EstadoInscripcion::Confirmada)
            | (Paso::Cancelar, EstadoInscripcion::Cancelada) => continue,
            // Un pago aprobado sobre una inscripción cancelada no se salta en silencio: se deshace todo el cambio de ventas. No
            // debería llegar aquí (cancelar anula el pedido y un pedido anulado no aprueba pagos), así que es una falla.
            (Paso::Confirmar, EstadoInscripcion::Cancelada) => {
                return Err(ErrorAlmacen::Interno(format!(
                    "se aprobó un pago de la inscripción cancelada {}",
                    cargada.id.valor()
                ))
                .into());
            }
            (Paso::Confirmar, _) => despues.confirmar().map_err(corrupto)?,
            (Paso::Cancelar, _) => despues.cancelar()?,
        }
        aplicar_cambio(
            c,
            empresa,
            autor,
            cargada.id.valor(),
            &cargada.inscripcion,
            &despues,
        )
        .await
        .map_err(|e| match e {
            ErrorGuardar::Almacen(a) => a,
            otro => corrupto(otro),
        })?;
        cambiadas += 1;
    }
    Ok(cambiadas)
}

/// Confirma las inscripciones registradas de esos ítems de pedido (el primer pago aprobado, o el pedido que llegó a la
/// separación). Se llama dentro de la transacción del pago, ya fijada a la empresa, con el autor de ese cambio: la inscripción
/// confirmada queda a nombre de quien aprobó el pago.
pub async fn confirmar_inscripciones_de_items(
    transaccion: &mut PgConnection,
    empresa: EmpresaId,
    autor: &Autor,
    items: &[Uuid],
) -> Result<u32, ErrorAlmacen> {
    aplicar(transaccion, empresa, autor, items, Paso::Confirmar)
        .await
        .map_err(|e| match e {
            ErrorDeEventos::Almacen(a) => a,
            otro => corrupto(otro),
        })
}

/// Cancela las inscripciones de esos ítems de pedido (el pedido se anuló): liberan su cupo. Si alguien ya llegó, `YaIngreso` y quien la
/// llama deshace todo.
pub async fn cancelar_inscripciones_de_items(
    transaccion: &mut PgConnection,
    empresa: EmpresaId,
    autor: &Autor,
    items: &[Uuid],
) -> Result<u32, ErrorDeEventos> {
    aplicar(transaccion, empresa, autor, items, Paso::Cancelar).await
}

/// El porcentaje de separación del evento al que pertenecen esos ítems de pedido, o `None` si ninguno es de una inscripción (un
/// pedido de un curso, por ejemplo). Es la respuesta al puerto `SeparacionDelPedido` de ventas, que `apps/api` conecta con los
/// ítems del pedido; eventos no lee tablas de ventas.
pub async fn separacion_de_items(
    pool: &PgPool,
    empresa: EmpresaId,
    items: &[Uuid],
) -> Result<Option<u8>, ErrorAlmacen> {
    let mut tx = plataforma::bd::transaccion_de(pool, empresa).await?;
    let porcentaje: Option<i16> = sqlx::query_scalar(
        "SELECT e.porcentaje_separacion FROM eventos.inscripciones i
         JOIN eventos.fechas_evento f ON f.empresa_id = i.empresa_id AND f.id = i.fecha_evento_id
         JOIN eventos.eventos e ON e.empresa_id = f.empresa_id AND e.producto_id = f.producto_id
         WHERE i.empresa_id = $1 AND i.pedido_item_id = ANY($2) ORDER BY i.id LIMIT 1",
    )
    .bind(empresa.valor())
    .bind(items)
    .fetch_optional(&mut *tx)
    .await
    .map_err(error_almacen)?;
    porcentaje.map(|p| u8::try_from(p).map_err(corrupto)).transpose()
}

/// El límite de pago de la inscripción de esos ítems de pedido, o `None` si ninguno es de una inscripción o no tiene límite. Es la
/// respuesta al puerto `LimiteDelPedido` de ventas (spec 029), que `apps/api` conecta como [`separacion_de_items`]. Con varias
/// inscripciones manda el límite más próximo.
pub async fn limite_de_pago_de_items(
    pool: &PgPool,
    empresa: EmpresaId,
    items: &[Uuid],
) -> Result<Option<time::OffsetDateTime>, ErrorAlmacen> {
    let mut tx = plataforma::bd::transaccion_de(pool, empresa).await?;
    sqlx::query_scalar(
        "SELECT min(limite_pago) FROM eventos.inscripciones WHERE empresa_id = $1 AND pedido_item_id = ANY($2)",
    )
    .bind(empresa.valor())
    .bind(items)
    .fetch_one(&mut *tx)
    .await
    .map_err(error_almacen)
}
