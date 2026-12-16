//! [`PedirPublicacion`] como puerto de entrada ([`PedirPublicaciones`]): convierte el pedido de fuera (formato y red como
//! texto) en el del caso de uso y lo pasa a [`PedirPublicacion::pedir`]. Lo usa el adaptador HTTP.

use super::error::ErrorPedido;
use super::pedido::{PedidoPublicacion, PedirPublicacion};
use crate::ports::inbound::{DatosPedido, PedirPublicaciones};
use crate::ports::outbound::{
    AuditarPedido, ColaPedidos, EstadoDeEmpresa, LeerMarca, LeerMarcasVisibles, NuevoId,
};
use kernel::{Actor, EmpresaId};
use publicaciones_domain::{ErrorPublicacion, Formato, Plataforma};
use uuid::Uuid;

/// Un dato que el dominio no acepta, como error del pedido (lo ve quien pide).
fn invalido(e: ErrorPublicacion) -> ErrorPedido {
    match e {
        ErrorPublicacion::Dato { campo, motivo } => ErrorPedido::Invalido { campo, motivo },
        otro => ErrorPedido::Invalido {
            campo: "pedido",
            motivo: otro.to_string(),
        },
    }
}

/// Valida el formato y la red del texto y arma el pedido del caso de uso; sin red, el caso de uso usa la de por defecto.
fn a_pedido(d: DatosPedido) -> Result<PedidoPublicacion, ErrorPedido> {
    Ok(PedidoPublicacion {
        marca: d.marca,
        formato: Formato::desde_texto(&d.formato).map_err(invalido)?,
        plataforma: d
            .plataforma
            .as_deref()
            .map(Plataforma::desde_texto)
            .transpose()
            .map_err(invalido)?,
        tema: d.tema,
        brief: d.brief,
        laminas: d.laminas,
        evento: d.evento,
        id_pedido: d.id_pedido,
    })
}

impl<E, M, C, A, I, V> PedirPublicaciones for PedirPublicacion<E, M, C, A, I, V>
where
    E: EstadoDeEmpresa,
    M: LeerMarca,
    C: ColaPedidos,
    A: AuditarPedido,
    I: NuevoId,
    V: LeerMarcasVisibles,
{
    /// Convierte con [`a_pedido`] y pide con [`PedirPublicacion::pedir`]: permiso, marca activa, cola idempotente y auditoría.
    async fn pedir_publicacion(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        datos: DatosPedido,
    ) -> Result<Uuid, ErrorPedido> {
        self.pedir(actor, empresa, a_pedido(datos)?).await
    }
}
