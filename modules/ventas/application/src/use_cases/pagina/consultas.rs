//! Ver la página de pago: qué se cobra y con qué medios. Solo lee.

use super::{abrir, pagina_de};
use crate::ports::inbound::PaginaPublica;
use crate::ports::outbound::{
    ConsultaEmpresa, LeerDatosDeCobro, LeerEnlacePorCodigo, LeerNombreDeMarca, Reloj,
};
use crate::use_cases::error::ErrorServicioVentas;
use crate::vista::{CuentaVista, PaginaVista, YapeVista};
use ventas_domain::{DatosDeCobro, EstadoPagina, MedioCobro};

/// La consulta de la página, genérica sobre los enlaces, las empresas, los datos de cobro, las marcas y el reloj (DIP).
pub struct ServicioPaginaDePago<L, E, D, M, R> {
    enlaces: L,
    empresas: E,
    cobros: D,
    marcas: M,
    reloj: R,
}

impl<L, E, D, M, R> ServicioPaginaDePago<L, E, D, M, R> {
    /// Arma el servicio con sus puertos de lectura; lo compone `apps/api`.
    pub fn nuevo(enlaces: L, empresas: E, cobros: D, marcas: M, reloj: R) -> Self {
        Self {
            enlaces,
            empresas,
            cobros,
            marcas,
            reloj,
        }
    }
}

impl<L, E, D, M, R> PaginaPublica for ServicioPaginaDePago<L, E, D, M, R>
where
    L: LeerEnlacePorCodigo,
    E: ConsultaEmpresa,
    D: LeerDatosDeCobro,
    M: LeerNombreDeMarca,
    R: Reloj,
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
