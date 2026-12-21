//! Los ajustes de cobro de una marca o de toda la empresa (029-R6). Cambiar a qué número se paga es lo más delicado de la página: pide
//! `marcas:manejar`, una persona del equipo, la versión que se vio y deja el antes y el después en la auditoría.

use super::acceso::{decidir, marcas_del_actor, persona_del_equipo};
use super::error::ErrorServicioVentas;
use crate::ports::inbound::{AjustesDeCobro, DatosCuenta, NuevosAjustesDeCobro};
use crate::ports::outbound::{AlmacenDeCobros, CambioDeCobro, ConsultaEmpresa, LeerMarcasVisibles};
use crate::vista::{AjustesDeCobroVista, CuentaDeAjustes, CuentaVista, YapeVista};
use kernel::{Actor, Autor, EmpresaId, MarcaId, MarcasVisibles, Permiso};
use ventas_domain::{CuentaBancaria, CuentaYape, DatosDeCobro, ErrorVentas, MedioCobro, Moneda};

/// Los ajustes de cobro, genéricos sobre su almacén, empresas y las marcas que se ven (DIP).
pub struct ServicioAjustesDeCobro<A, E, V> {
    almacen: A,
    empresas: E,
    marcas: V,
}

impl<A, E, V> ServicioAjustesDeCobro<A, E, V>
where
    E: ConsultaEmpresa,
    V: LeerMarcasVisibles,
{
    /// Arma el servicio con sus puertos de salida; lo compone `apps/api`.
    pub fn nuevo(almacen: A, empresas: E, marcas: V) -> Self {
        Self {
            almacen,
            empresas,
            marcas,
        }
    }

    /// El permiso y la marca: una que no se ve «no existe», y lo de toda la empresa solo lo toca quien ve todas sus marcas.
    async fn exigir(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        marca: Option<MarcaId>,
        escribe: bool,
    ) -> Result<(), ErrorServicioVentas> {
        decidir(&self.empresas, actor, empresa, Permiso::MarcasManejar, escribe).await?;
        let visibles = marcas_del_actor(&self.marcas, actor, empresa).await?;
        match marca {
            Some(m) if visibles.permite(m) => Ok(()),
            Some(_) => Err(ErrorServicioVentas::NoExiste("la marca")),
            None if visibles == MarcasVisibles::Todas => Ok(()),
            None => Err(ErrorServicioVentas::SinPermiso),
        }
    }
}

/// Valida una cuenta escrita a mano con el dominio.
fn cuenta(c: &DatosCuenta) -> Result<CuentaBancaria, ErrorVentas> {
    let moneda = Moneda::desde_texto(&c.moneda)?;
    CuentaBancaria::nueva(
        &c.banco,
        moneda,
        &c.numero,
        c.interbancario.as_deref(),
        &c.titular,
    )
}

/// Valida los ajustes completos. `qr` es el que ya tenía el Yape guardado: se conserva si el celular no cambia, porque un QR de otro
/// número mandaría el dinero a otro lado.
fn validar(a: &NuevosAjustesDeCobro, anterior: Option<&DatosDeCobro>) -> Result<DatosDeCobro, ErrorVentas> {
    let yape = a
        .yape
        .as_ref()
        .map(|y| {
            let nuevo = CuentaYape::nueva(&y.celular, &y.titular, None)?;
            let qr = anterior
                .and_then(DatosDeCobro::yape)
                .filter(|antes| antes.celular() == nuevo.celular())
                .and_then(CuentaYape::qr);
            CuentaYape::nueva(&y.celular, &y.titular, qr)
        })
        .transpose()?;
    let cuentas = a.cuentas.iter().map(cuenta).collect::<Result<_, _>>()?;
    let medios = a
        .medios
        .iter()
        .map(|m| MedioCobro::desde_texto(m))
        .collect::<Result<_, _>>()?;
    DatosDeCobro::nuevos(yape, cuentas, medios)
}

/// Pasa los datos a la vista con su versión.
fn vista(datos: &DatosDeCobro, version: Option<String>) -> AjustesDeCobroVista {
    AjustesDeCobroVista {
        yape: datos.yape().map(YapeVista::from),
        cuentas: datos
            .cuentas()
            .iter()
            .map(|c| CuentaDeAjustes {
                moneda: c.moneda().como_texto(),
                cuenta: CuentaVista::from(c),
            })
            .collect(),
        medios: datos.ofrecidos().iter().map(|m| m.como_texto()).collect(),
        version,
    }
}

impl<A, E, V> AjustesDeCobro for ServicioAjustesDeCobro<A, E, V>
where
    A: AlmacenDeCobros,
    E: ConsultaEmpresa,
    V: LeerMarcasVisibles,
{
    /// Comprueba el acceso y lee lo guardado para esa marca, sin lo que heredaría de la empresa.
    async fn ver_ajustes(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        marca: Option<MarcaId>,
    ) -> Result<AjustesDeCobroVista, ErrorServicioVentas> {
        self.exigir(actor, empresa, marca, false).await?;
        Ok(match self.almacen.propio(empresa, marca).await? {
            Some(c) => vista(&c.datos, Some(c.version)),
            None => vista(&DatosDeCobro::default(), None),
        })
    }

    /// Valida con [`validar`] y guarda con la versión que se vio.
    async fn guardar_ajustes(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        marca: Option<MarcaId>,
        ajustes: NuevosAjustesDeCobro,
    ) -> Result<AjustesDeCobroVista, ErrorServicioVentas> {
        self.exigir(actor, empresa, marca, true).await?;
        let quien = persona_del_equipo(actor, empresa).ok_or(ErrorServicioVentas::SinPersona)?;
        let anterior = self.almacen.propio(empresa, marca).await?;
        let datos = validar(&ajustes, anterior.as_ref().map(|c| &c.datos))?;
        let cambio = CambioDeCobro {
            marca,
            quien,
            datos: &datos,
            version: ajustes.version.as_deref(),
        };
        let version = self
            .almacen
            .guardar_cobro(&Autor::equipo(actor), empresa, cambio)
            .await?;
        Ok(vista(&datos, Some(version)))
    }
}
