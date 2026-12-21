//! Subir la captura desde la página de pago. Es un pago por revisar, como el que registra el equipo: no confirma nada por sí solo.

use super::{abrir, pagina_de};
use crate::ports::inbound::{CapturaDePagina, CapturaPublica};
use crate::ports::outbound::{
    ActualizarPedido, AlmacenDeCapturas, ConsultaEmpresa, LeerDatosDeCobro, LeerEnlacePorCodigo, Objetivo,
    PedidoCargado, Reloj,
};
use crate::use_cases::error::ErrorServicioVentas;
use crate::use_cases::pagos::{PagoPorRegistrar, cobro_de, decidir_registro};
use kernel::Autor;
use ventas_domain::{Captura, ErrorVentas, EstadoPago, MedioCobro, Monto};

/// Recibir capturas de la página, genérico sobre el almacén de ventas, empresas, los datos de cobro, las capturas y el reloj (DIP).
pub struct ServicioCapturasDePagina<A, E, D, K, R> {
    almacen: A,
    empresas: E,
    cobros: D,
    capturas: K,
    reloj: R,
}

impl<A, E, D, K, R> ServicioCapturasDePagina<A, E, D, K, R> {
    /// Arma el servicio con sus puertos de salida; lo compone `apps/api`.
    pub fn nuevo(almacen: A, empresas: E, cobros: D, capturas: K, reloj: R) -> Self {
        Self {
            almacen,
            empresas,
            cobros,
            capturas,
            reloj,
        }
    }

    /// Las capturas: las pruebas lo usan para mirar lo que se guardó y se descartó.
    pub fn capturas(&self) -> &K {
        &self.capturas
    }
}

/// Con el pedido ya bloqueado, vuelve a exigir lo que pudo cambiar desde que se leyó la página: que no haya otra captura por revisar
/// y que quede algo por pagar.
fn exigir_que_siga_por_pagar(c: &PedidoCargado) -> Result<(), ErrorVentas> {
    if c.pagos.iter().any(|p| p.estado() == EstadoPago::PorRevisar) {
        return Err(ErrorVentas::dato("enlace", "ya tiene una captura en revisión"));
    }
    if cobro_de(c, &c.pagos, 100)?.saldo().es_cero() {
        return Err(ErrorVentas::dato("enlace", "ya está pagado"));
    }
    Ok(())
}

impl<A, E, D, K, R> CapturaPublica for ServicioCapturasDePagina<A, E, D, K, R>
where
    A: LeerEnlacePorCodigo + ActualizarPedido,
    E: ConsultaEmpresa,
    D: LeerDatosDeCobro,
    K: AlmacenDeCapturas,
    R: Reloj,
{
    /// Comprueba todo antes de guardar los bytes: que se pueda pagar, que el medio se ofrezca, el monto y la imagen. Después registra
    /// el pago con el pedido bloqueado y [`exigir_que_siga_por_pagar`]. Si el pago no se guarda, la imagen se descarta.
    async fn subir_captura(&self, codigo: &str, d: CapturaDePagina) -> Result<(), ErrorServicioVentas> {
        let enlace = abrir(&self.almacen, &self.empresas, codigo).await?;
        let ahora = self.reloj.ahora();
        let pagina = pagina_de(&enlace, ahora)?;
        pagina.exigir_por_pagar()?;
        let medio = MedioCobro::desde_texto(&d.medio)?;
        let datos = self.cobros.datos_de_cobro(enlace.empresa, enlace.marca).await?;
        if !datos.medios_en(enlace.monto.moneda()).contains(&medio) {
            return Err(ErrorVentas::dato("medio", "no se ofrece en esta página").into());
        }
        let monto = match d.monto_centimos {
            Some(centimos) => Monto::nuevo(centimos, enlace.monto.moneda())?,
            None => pagina.por_pagar(),
        };
        if monto.es_cero() {
            return Err(ErrorVentas::dato("monto", "debe ser mayor que 0").into());
        }
        let captura = Captura::nueva(&d.content_type, d.bytes)?;
        let archivo = self.capturas.guardar(enlace.empresa, &captura, None).await?;
        let por_registrar = PagoPorRegistrar {
            monto_centimos: monto.centimos(),
            enlace: Some(enlace.enlace),
            id_externo: None,
            comprobante: Some(archivo),
        };
        let guardado = self
            .almacen
            .sobre_pedido(
                &Autor::sistema(),
                enlace.empresa,
                Objetivo::Pedido(enlace.pedido),
                move |c, id| {
                    exigir_que_siga_por_pagar(c)?;
                    decidir_registro(c, id, medio.via(), por_registrar, ahora)
                },
            )
            .await;
        if let Err(e) = guardado {
            // Si descartar también falla, el error que importa es el del pago; el adaptador deja su traza.
            let _ = self.capturas.descartar(enlace.empresa, archivo).await;
            return Err(e.into());
        }
        Ok(())
    }
}
