//! Los ajustes de cobro de una marca o de toda la empresa (029-R6). Cambiar a qué número se paga es lo más delicado de la página: pide
//! `marcas:manejar`, una persona del equipo, la versión que se vio y deja el antes y el después en la auditoría.

use super::acceso::{decidir, marcas_del_actor, persona_del_equipo};
use super::error::ErrorServicioVentas;
use crate::ports::inbound::{AjustesDeCobro, DatosCuenta, ImagenQr, NuevosAjustesDeCobro};
use crate::ports::outbound::{
    AlmacenDeCapturas, AlmacenDeCobros, CambioDeCobro, ConsultaEmpresa, LeerMarcasVisibles,
};
use crate::vista::{AjustesDeCobroVista, CapturaVista, CuentaDeAjustes, CuentaVista, YapeVista};
use kernel::{Actor, Autor, EmpresaId, MarcaId, MarcasVisibles, Permiso};
use ventas_domain::{Captura, CuentaBancaria, CuentaYape, DatosDeCobro, ErrorVentas, MedioCobro, Moneda};

/// Los ajustes de cobro, genéricos sobre su almacén, empresas, las marcas que se ven y dónde se guarda la imagen del QR (DIP).
pub struct ServicioAjustesDeCobro<A, E, V, K> {
    almacen: A,
    empresas: E,
    marcas: V,
    imagenes: K,
}

impl<A, E, V, K> ServicioAjustesDeCobro<A, E, V, K>
where
    E: ConsultaEmpresa,
    V: LeerMarcasVisibles,
{
    /// Arma el servicio con sus puertos de salida; lo compone `apps/api`.
    pub fn nuevo(almacen: A, empresas: E, marcas: V, imagenes: K) -> Self {
        Self {
            almacen,
            empresas,
            marcas,
            imagenes,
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

impl<A, E, V, K> AjustesDeCobro for ServicioAjustesDeCobro<A, E, V, K>
where
    A: AlmacenDeCobros,
    E: ConsultaEmpresa,
    V: LeerMarcasVisibles,
    K: AlmacenDeCapturas,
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

    /// Valida la imagen como una captura, la guarda y la pone al Yape guardado con la versión que se vio. Sin Yape guardado no hay a qué
    /// ponerle el QR. Si los ajustes no se guardan, la imagen se descarta.
    async fn subir_qr(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        marca: Option<MarcaId>,
        qr: ImagenQr,
    ) -> Result<AjustesDeCobroVista, ErrorServicioVentas> {
        self.exigir(actor, empresa, marca, true).await?;
        let quien = persona_del_equipo(actor, empresa).ok_or(ErrorServicioVentas::SinPersona)?;
        let anterior = self.almacen.propio(empresa, marca).await?;
        let Some(yape) = anterior.as_ref().and_then(|c| c.datos.yape()) else {
            return Err(ErrorVentas::dato("yape", "primero guarda el celular de Yape").into());
        };
        let imagen = Captura::nueva(&qr.content_type, qr.bytes)?;
        let archivo = self.imagenes.guardar(empresa, &imagen, Some(quien)).await?;
        let datos = con_qr(anterior.as_ref().map(|c| &c.datos), yape, archivo)?;
        let cambio = CambioDeCobro {
            marca,
            quien,
            datos: &datos,
            version: qr.version.as_deref(),
        };
        match self
            .almacen
            .guardar_cobro(&Autor::equipo(actor), empresa, cambio)
            .await
        {
            Ok(version) => Ok(vista(&datos, Some(version))),
            Err(e) => {
                // Si descartar también falla, el error que importa es el del guardado; el adaptador deja su traza.
                let _ = self.imagenes.descartar(empresa, archivo).await;
                Err(e.into())
            }
        }
    }

    /// Lee la imagen del QR guardado para esa marca (o la empresa); sin QR, «no existe».
    async fn ver_qr(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        marca: Option<MarcaId>,
    ) -> Result<CapturaVista, ErrorServicioVentas> {
        self.exigir(actor, empresa, marca, false).await?;
        let propio = self.almacen.propio(empresa, marca).await?;
        let qr = propio
            .as_ref()
            .and_then(|c| c.datos.yape())
            .and_then(CuentaYape::qr)
            .ok_or(ErrorServicioVentas::NoExiste("el QR"))?;
        leer_imagen(&self.imagenes, empresa, qr).await
    }
}

/// Los mismos datos con el QR nuevo en el Yape. La comparten los ajustes; el resto queda igual.
fn con_qr(
    datos: Option<&DatosDeCobro>,
    yape: &CuentaYape,
    qr: uuid::Uuid,
) -> Result<DatosDeCobro, ErrorVentas> {
    let nuevo = CuentaYape::nueva(yape.celular(), yape.titular(), Some(qr))?;
    let (cuentas, ofrecidos) = datos
        .map(|d| (d.cuentas().to_vec(), d.ofrecidos().to_vec()))
        .unwrap_or_default();
    DatosDeCobro::nuevos(Some(nuevo), cuentas, ofrecidos)
}

/// Lee una imagen guardada; si ya no está, «no existe». La usan los ajustes y la página pública.
pub(super) async fn leer_imagen(
    imagenes: &impl AlmacenDeCapturas,
    empresa: EmpresaId,
    id: uuid::Uuid,
) -> Result<CapturaVista, ErrorServicioVentas> {
    let leida = imagenes
        .leer(empresa, id)
        .await?
        .ok_or(ErrorServicioVentas::NoExiste("el QR"))?;
    Ok(CapturaVista {
        bytes: leida.bytes,
        mime: leida.tipo.como_mime(),
    })
}
