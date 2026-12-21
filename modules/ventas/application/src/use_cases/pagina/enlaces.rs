//! Crear el enlace a la página de pago de un pedido (029-R1). La dirección es la nuestra y lleva un código al azar, nunca el id del
//! pedido.

use crate::ports::inbound::{DatosEnlaceDePagina, EnlacesDePagina};
use crate::ports::outbound::{
    ActualizarPedido, Cambio, ConsultaEmpresa, LeerMarcasVisibles, LimiteDelPedido, NuevaPaginaDePago,
    Objetivo, Reloj, ResolverPedido,
};
use crate::use_cases::acceso::decidir;
use crate::use_cases::error::ErrorServicioVentas;
use crate::use_cases::pedidos::monto_del_enlace;
use crate::use_cases::visibilidad::objetivo_visible;
use crate::vista::EnlaceVista;
use kernel::{Actor, Autor, EmpresaId, Permiso};
use ventas_api::{EnlacePagoId, PedidoId};
use ventas_domain::{EnlacePago, ErrorVentas, EstadoPedido};

/// Crear enlaces, genérico sobre el almacén, empresas, las marcas que se ven, el límite de pago, las páginas y el reloj (DIP).
pub struct ServicioEnlacesDePagina<A, E, V, L, P, R> {
    almacen: A,
    empresas: E,
    marcas: V,
    limites: L,
    paginas: P,
    reloj: R,
}

impl<A, E, V, L, P, R> ServicioEnlacesDePagina<A, E, V, L, P, R> {
    /// Arma el servicio con sus puertos de salida; lo compone `apps/api`.
    pub fn nuevo(almacen: A, empresas: E, marcas: V, limites: L, paginas: P, reloj: R) -> Self {
        Self {
            almacen,
            empresas,
            marcas,
            limites,
            paginas,
            reloj,
        }
    }
}

impl<A, E, V, L, P, R> EnlacesDePagina for ServicioEnlacesDePagina<A, E, V, L, P, R>
where
    A: ActualizarPedido + ResolverPedido,
    E: ConsultaEmpresa,
    V: LeerMarcasVisibles,
    L: LimiteDelPedido,
    P: NuevaPaginaDePago,
    R: Reloj,
{
    /// Comprueba permiso, marcas y límite, y guarda el enlace con el pedido bloqueado. El límite se pregunta antes, fuera de la
    /// transacción (ARCH-06). Un enlace de un pedido anulado, o que nacería vencido sin la separación pagada, no se crea.
    async fn crear_enlace_de_pagina(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        pedido: PedidoId,
        d: DatosEnlaceDePagina,
    ) -> Result<EnlaceVista, ErrorServicioVentas> {
        decidir(
            &self.empresas,
            actor,
            empresa,
            Permiso::InscripcionesManejar,
            true,
        )
        .await?;
        let objetivo = Objetivo::Pedido(pedido);
        objetivo_visible(&self.almacen, &self.marcas, actor, empresa, objetivo, "el pedido").await?;
        let items = self.almacen.items_de(empresa, pedido).await?;
        let vence_en = self.limites.limite_de_pago(empresa, &items).await?;
        let ahora = self.reloj.ahora();
        let codigo = self.paginas.codigo()?;
        let url = self.paginas.direccion(&codigo);
        let cambio = self
            .almacen
            .sobre_pedido(&Autor::equipo(actor), empresa, objetivo, move |c, id| {
                match c.pedido.estado() {
                    EstadoPedido::Anulado => return Err(ErrorVentas::dato("pedido", "está anulado")),
                    // Con la separación pagada (confirmado) el saldo se cobra también pasado el límite.
                    EstadoPedido::Abierto if vence_en.is_some_and(|limite| ahora > limite) => {
                        return Err(ErrorVentas::dato(
                            "enlace",
                            "ya pasó el límite de pago de la inscripción",
                        ));
                    }
                    EstadoPedido::Abierto | EstadoPedido::Confirmado => {}
                }
                let enlace = EnlacePago::nuevo(monto_del_enlace(c, d.monto)?, c.pedido.total(), &url)?;
                Ok(Cambio::EnlaceRegistrado {
                    id: EnlacePagoId::desde(id),
                    enlace,
                    codigo: Some(codigo),
                    enviado_en: d.enviado.then_some(ahora),
                    vence_en,
                })
            })
            .await?;
        match cambio {
            Cambio::EnlaceRegistrado { id, enlace, .. } => Ok(EnlaceVista {
                id,
                monto_centimos: enlace.monto().centimos(),
                url: enlace.url().to_owned(),
            }),
            _ => Err(ErrorServicioVentas::NoExiste("el enlace")),
        }
    }
}
