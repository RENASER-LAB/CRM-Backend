//! Ver la página de pago: qué se cobra y con qué medios. Solo lee.

use super::{abrir, pagina_de};
use crate::ports::inbound::PaginaPublica;
use crate::ports::outbound::{
    AlmacenDeCapturas, ConsultaEmpresa, LeerDatosDeCobro, LeerEnlacePorCodigo, LeerNombreDeMarca, Reloj,
};
use crate::use_cases::cobros::leer_imagen;
use crate::use_cases::error::ErrorServicioVentas;
use crate::vista::{CapturaVista, CuentaVista, PaginaVista, YapeVista};
use ventas_domain::{DatosDeCobro, EstadoPagina, MedioCobro};

/// La consulta de la página, genérica sobre los enlaces, las empresas, los datos de cobro, las marcas, el reloj y las imágenes (DIP).
pub struct ServicioPaginaDePago<L, E, D, M, R, K> {
    enlaces: L,
    empresas: E,
    cobros: D,
    marcas: M,
    reloj: R,
    imagenes: K,
}

impl<L, E, D, M, R, K> ServicioPaginaDePago<L, E, D, M, R, K> {
    /// Arma el servicio con sus puertos de lectura; lo compone `apps/api`.
    pub fn nuevo(enlaces: L, empresas: E, cobros: D, marcas: M, reloj: R, imagenes: K) -> Self {
        Self {
            enlaces,
            empresas,
            cobros,
            marcas,
            reloj,
            imagenes,
        }
    }
}

impl<L, E, D, M, R, K> PaginaPublica for ServicioPaginaDePago<L, E, D, M, R, K>
where
    L: LeerEnlacePorCodigo,
    E: ConsultaEmpresa,
    D: LeerDatosDeCobro,
    M: LeerNombreDeMarca,
    R: Reloj,
    K: AlmacenDeCapturas,
{
    /// Busca el enlace con [`abrir`] y arma la vista. Los datos de cobro solo se leen y se enseñan si todavía se puede pagar.
    async fn ver(&self, codigo: &str) -> Result<PaginaVista, ErrorServicioVentas> {
        let e = abrir(&self.enlaces, &self.empresas, codigo).await?;
        let pagina = pagina_de(&e, self.reloj.ahora())?;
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
            .map(YapeVista::from);
        let cuentas = datos
            .cuentas_en(moneda)
            .filter(|_| medios.contains(&MedioCobro::Transferencia))
            .map(CuentaVista::from)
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

    /// Solo con la página por pagar y Yape ofrecido: así el QR no queda a la vista de un enlace pagado, vencido o anulado.
    async fn qr(&self, codigo: &str) -> Result<CapturaVista, ErrorServicioVentas> {
        let e = abrir(&self.enlaces, &self.empresas, codigo).await?;
        let pagina = pagina_de(&e, self.reloj.ahora())?;
        let no_hay = ErrorServicioVentas::NoExiste("el QR");
        if pagina.estado() != EstadoPagina::PorPagar {
            return Err(no_hay);
        }
        let datos = self.cobros.datos_de_cobro(e.empresa, e.marca).await?;
        if !datos.medios_en(e.monto.moneda()).contains(&MedioCobro::Yape) {
            return Err(no_hay);
        }
        let qr = datos.yape().and_then(|y| y.qr()).ok_or(no_hay)?;
        leer_imagen(&self.imagenes, e.empresa, qr).await
    }
}
