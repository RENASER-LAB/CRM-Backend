//! Lo que comparten los comandos que cambian una inscripción ya existente: cargarla ocultando lo de una marca ajena y saber si
//! la persona debe algo. Lo usan `inscripciones` y `puerta`.

use super::acceso::producto_visible;
use super::error::ErrorDeEventos;
use crate::ports::outbound::{
    CargarInscripcion, GuardarInscripcion, InscripcionCargada, LeerCobros, LeerProductos, PreguntaDeCobro,
};
use eventos_api::{InscripcionId, PedidoItemId};
use eventos_domain::{Deuda, Inscripcion};
use kernel::{Actor, Autor, EmpresaId, MarcasVisibles};
use time::OffsetDateTime;

/// La separación que se manda cuando solo importa el saldo (no cambia el total ni lo pagado).
const PORCENTAJE_SIN_EFECTO: u8 = 100;

/// Carga la inscripción para cambiarla. Si no existe, o su evento es de una marca que la persona no ve, es «no existe» (404).
pub(super) async fn cargar_visible(
    cargar: &impl CargarInscripcion,
    productos: &impl LeerProductos,
    marcas: &MarcasVisibles,
    empresa: EmpresaId,
    id: InscripcionId,
) -> Result<InscripcionCargada, ErrorDeEventos> {
    let cargada = cargar
        .por_id(empresa, id)
        .await?
        .ok_or(ErrorDeEventos::NoExiste)?;
    producto_visible(productos, marcas, empresa, cargada.producto).await?;
    Ok(cargada)
}

/// ¿Debe algo y cuánto? Devuelve la deuda y el saldo en céntimos. Sin pedido (la inscripción gratuita) no; con pedido, si ventas dice que el saldo es mayor que 0 (el saldo no depende
/// de la separación ni del límite de pago, así que aquí van sin valor). Un ítem que ventas no devuelve se trata como deuda: ante
/// la duda en la puerta se cobra, no se regala. Un solo viaje a ventas.
pub(super) async fn deuda_de(
    cobros: &impl LeerCobros,
    empresa: EmpresaId,
    item: Option<PedidoItemId>,
    ahora: OffsetDateTime,
) -> Result<(Deuda, i64), ErrorDeEventos> {
    let Some(item) = item else {
        return Ok((Deuda::Saldada, 0));
    };
    let cobro = cobros
        .de_items(
            empresa,
            &[PreguntaDeCobro {
                item,
                porcentaje_separacion: PORCENTAJE_SIN_EFECTO,
                limite_pago: None,
            }],
            ahora,
        )
        .await?
        .into_iter()
        .find(|c| c.item == item);
    Ok(match cobro {
        Some(c) if c.saldo_centavos <= 0 => (Deuda::Saldada, 0),
        Some(c) => (Deuda::Pendiente, c.saldo_centavos),
        None => (Deuda::Pendiente, 0),
    })
}

/// Guarda el cambio de una inscripción con el estado de antes: si otro cambio llegó primero, `Conflicto`. Deja la auditoría en la
/// misma transacción (lo hace el puerto).
pub(super) async fn guardar_cambio(
    guardar: &impl GuardarInscripcion,
    actor: &Actor,
    empresa: EmpresaId,
    id: InscripcionId,
    antes: &Inscripcion,
    despues: &Inscripcion,
) -> Result<(), ErrorDeEventos> {
    Ok(guardar
        .guardar_cambio(empresa, &Autor::equipo(actor), id, antes, despues)
        .await?)
}
