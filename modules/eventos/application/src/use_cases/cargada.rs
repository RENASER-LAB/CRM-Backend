//! Lo que comparten los comandos que cambian una inscripción ya existente: cargarla ocultando lo de una marca ajena y saber si
//! la persona debe algo. Lo usan `inscripciones` y `puerta`.

use super::acceso::producto_visible;
use super::error::ErrorDeEventos;
use crate::ports::outbound::{
    CargarInscripcion, GuardarInscripcion, InscripcionCargada, LeerCobros, LeerProductos,
};
use eventos_api::{InscripcionId, PedidoItemId};
use eventos_domain::{Deuda, Inscripcion};
use kernel::{Actor, Autor, EmpresaId, MarcasVisibles};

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

/// ¿Debe algo? Sin pedido (la inscripción gratuita) no; con pedido, si ventas dice que el saldo es mayor que 0. Un ítem que
/// ventas no devuelve se trata como deuda: ante la duda en la puerta se cobra, no se regala. Un solo viaje a ventas.
pub(super) async fn deuda_de(
    cobros: &impl LeerCobros,
    empresa: EmpresaId,
    item: Option<PedidoItemId>,
) -> Result<Deuda, ErrorDeEventos> {
    let Some(item) = item else {
        return Ok(Deuda::Saldada);
    };
    let cobro = cobros
        .de_items(empresa, &[item])
        .await?
        .into_iter()
        .find(|c| c.item == item);
    Ok(match cobro {
        Some(c) if c.saldo_centavos <= 0 => Deuda::Saldada,
        _ => Deuda::Pendiente,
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
