//! La página de pago de un enlace (spec 029): verla y subir la captura, sin sesión. La empresa sale del código, nunca de quien pide.
//! Lo que sube la persona es un pago por revisar, como el que registra el equipo: no confirma nada por sí solo.

use super::acceso::estado_empresa;
use super::error::ErrorServicioVentas;
use super::pagos::{PagoPorRegistrar, decidir_registro, id_externo_valido};
use crate::ports::inbound::{CapturaDePagina, PaginaPublica};
use crate::ports::outbound::{
    ActualizarPedido, AlmacenDeCapturas, ConsultaEmpresa, EnlaceAbierto, EstadoEmpresa, LeerDatosDeCobro,
    LeerEnlacePorCodigo, LeerNombreDeMarca, Objetivo, Reloj,
};
use crate::vista::{CuentaVista, PaginaVista, YapeVista};
use kernel::Autor;
use ventas_domain::{
    Captura, Cobro, CodigoDePago, DatosDeCobro, ErrorVentas, EstadoPagina, EstadoPago, MedioCobro, Monto,
    PaginaDePago, Separacion, SituacionDelEnlace,
};

/// La página de pago, genérica sobre el almacén de ventas, empresas, los datos de cobro, las marcas, las capturas y el reloj (DIP).
pub struct ServicioPaginaDePago<A, E, D, M, K, R> {
    almacen: A,
    empresas: E,
    cobros: D,
    marcas: M,
    capturas: K,
    reloj: R,
}

/// Cómo está la página con las cifras leídas. La separación no cambia el saldo, así que aquí no hace falta preguntarla.
fn pagina_de(e: &EnlaceAbierto, ahora: time::OffsetDateTime) -> Result<PaginaDePago, ErrorVentas> {
    let cobro = Cobro::de_cifras(e.total, e.pagado, Separacion::nueva(100)?, e.vence_en)?;
    let situacion = SituacionDelEnlace {
        monto: e.monto,
        pagado_por_enlace: e.pagado_por_enlace,
        vence_en: e.vence_en,
        pedido: e.estado_pedido,
        por_revisar: e.por_revisar,
    };
    PaginaDePago::calcular(situacion, &cobro, ahora)
}

impl<A, E, D, M, K, R> ServicioPaginaDePago<A, E, D, M, K, R>
where
    A: LeerEnlacePorCodigo + ActualizarPedido,
    E: ConsultaEmpresa,
    D: LeerDatosDeCobro,
    M: LeerNombreDeMarca,
    K: AlmacenDeCapturas,
    R: Reloj,
{
    /// Arma el servicio con sus puertos de salida; lo compone `apps/api`.
    pub fn nuevo(almacen: A, empresas: E, cobros: D, marcas: M, capturas: K, reloj: R) -> Self {
        Self {
            almacen,
            empresas,
            cobros,
            marcas,
            capturas,
            reloj,
        }
    }

    /// El almacén: las pruebas lo usan para mirar lo que quedó guardado.
    pub fn almacen(&self) -> &A {
        &self.almacen
    }

    /// Las capturas: las pruebas lo usan para mirar lo que se guardó y se descartó.
    pub fn capturas(&self) -> &K {
        &self.capturas
    }

    /// El enlace del código en una empresa activa. Mal escrito, inexistente o de una empresa suspendida es el mismo «no existe»,
    /// para no confirmar nada a quien prueba códigos.
    async fn abrir(&self, codigo: &str) -> Result<EnlaceAbierto, ErrorServicioVentas> {
        const NO_EXISTE: ErrorServicioVentas = ErrorServicioVentas::NoExiste("el enlace");
        let codigo = CodigoDePago::desde_texto(codigo).ok_or(NO_EXISTE)?;
        let enlace = self.almacen.por_codigo(&codigo).await?.ok_or(NO_EXISTE)?;
        match estado_empresa(&self.empresas, enlace.empresa).await {
            Ok(EstadoEmpresa::Activa) => Ok(enlace),
            Ok(EstadoEmpresa::Suspendida) | Err(ErrorServicioVentas::EmpresaNoExiste) => Err(NO_EXISTE),
            Err(otro) => Err(otro),
        }
    }

    /// Arma lo que se muestra. Los datos de cobro solo se leen y se enseñan si todavía se puede pagar.
    async fn mostrar(
        &self,
        e: EnlaceAbierto,
        pagina: PaginaDePago,
    ) -> Result<PaginaVista, ErrorServicioVentas> {
        let moneda = e.monto.moneda();
        let datos = match pagina.estado() {
            EstadoPagina::PorPagar => self.cobros.datos_de_cobro(e.empresa, e.marca).await?,
            _ => DatosDeCobro::default(),
        };
        let medios = datos.medios_en(moneda);
        let marca = match e.marca {
            Some(m) => self.marcas.nombre_de_marca(e.empresa, m).await?,
            None => None,
        };
        let yape = datos
            .yape()
            .filter(|_| medios.contains(&MedioCobro::Yape))
            .map(|y| YapeVista {
                celular: y.celular().to_owned(),
                titular: y.titular().to_owned(),
                tiene_qr: y.qr().is_some(),
            });
        let cuentas = datos
            .cuentas_en(moneda)
            .filter(|_| medios.contains(&MedioCobro::Transferencia))
            .map(|c| CuentaVista {
                banco: c.banco().to_owned(),
                numero: c.numero().to_owned(),
                interbancario: c.interbancario().map(str::to_owned),
                titular: c.titular().to_owned(),
            })
            .collect();
        Ok(PaginaVista {
            estado: pagina.estado().como_texto(),
            marca,
            concepto: e.concepto,
            moneda: moneda.como_texto(),
            por_pagar_centimos: pagina.por_pagar().centimos(),
            vence_en: e.vence_en,
            medios: medios.into_iter().map(MedioCobro::como_texto).collect(),
            yape,
            cuentas,
        })
    }
}

impl<A, E, D, M, K, R> PaginaPublica for ServicioPaginaDePago<A, E, D, M, K, R>
where
    A: LeerEnlacePorCodigo + ActualizarPedido,
    E: ConsultaEmpresa,
    D: LeerDatosDeCobro,
    M: LeerNombreDeMarca,
    K: AlmacenDeCapturas,
    R: Reloj,
{
    /// Busca el enlace con `abrir` y arma la página con `mostrar`.
    async fn ver(&self, codigo: &str) -> Result<PaginaVista, ErrorServicioVentas> {
        let enlace = self.abrir(codigo).await?;
        let pagina = pagina_de(&enlace, self.reloj.ahora())?;
        self.mostrar(enlace, pagina).await
    }

    /// Comprueba todo antes de guardar los bytes: que se pueda pagar, que el medio se ofrezca, el monto y la imagen. Ya con el pedido
    /// bloqueado vuelve a mirar que no haya otra captura por revisar: dos envíos a la vez dejan una sola. Si el pago no se guarda,
    /// la imagen se descarta.
    async fn subir_captura(
        &self,
        codigo: &str,
        d: CapturaDePagina,
    ) -> Result<PaginaVista, ErrorServicioVentas> {
        let mut enlace = self.abrir(codigo).await?;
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
        let id_externo = id_externo_valido(d.id_externo.as_deref())?;
        let captura = Captura::nueva(&d.content_type, d.bytes)?;
        let archivo = self.capturas.guardar(enlace.empresa, &captura, None).await?;
        let por_registrar = PagoPorRegistrar {
            monto_centimos: monto.centimos(),
            enlace: Some(enlace.enlace),
            id_externo,
            comprobante: Some(archivo),
        };
        let guardado = self
            .almacen
            .sobre_pedido(
                &Autor::sistema(),
                enlace.empresa,
                Objetivo::Pedido(enlace.pedido),
                move |c, id| {
                    if c.pagos.iter().any(|p| p.estado() == EstadoPago::PorRevisar) {
                        return Err(ErrorVentas::dato("enlace", "ya tiene una captura en revisión"));
                    }
                    decidir_registro(c, id, medio.via(), por_registrar, ahora)
                },
            )
            .await;
        if let Err(e) = guardado {
            // Si descartar también falla, el error que importa es el del pago; el adaptador deja su traza.
            let _ = self.capturas.descartar(enlace.empresa, archivo).await;
            return Err(e.into());
        }
        enlace.por_revisar = true;
        let pagina = pagina_de(&enlace, ahora)?;
        self.mostrar(enlace, pagina).await
    }
}
