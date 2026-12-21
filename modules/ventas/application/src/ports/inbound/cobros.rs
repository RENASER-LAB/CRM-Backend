//! Puerto de entrada de los ajustes de cobro (029-R6): con qué cobra cada marca sin pasarela.

use crate::use_cases::ErrorServicioVentas;
use crate::vista::{AjustesDeCobroVista, CapturaVista};
use kernel::{Actor, EmpresaId, MarcaId};
use std::future::Future;

/// El Yape que escribe el Administrador.
#[derive(Debug, Clone)]
pub struct DatosYape {
    pub celular: String,
    pub titular: String,
}

/// Una cuenta bancaria que escribe el Administrador.
#[derive(Debug, Clone)]
pub struct DatosCuenta {
    pub banco: String,
    pub moneda: String,
    pub numero: String,
    pub interbancario: Option<String>,
    pub titular: String,
}

/// Todo lo que reemplaza a los ajustes anteriores.
#[derive(Debug, Clone)]
pub struct NuevosAjustesDeCobro {
    pub yape: Option<DatosYape>,
    pub cuentas: Vec<DatosCuenta>,
    /// Los medios que se ofrecen, en el orden en que se muestran.
    pub medios: Vec<String>,
    /// La versión que se estaba viendo; sin ella, la primera vez.
    pub version: Option<String>,
}

/// Ver y cambiar los ajustes de cobro (`marcas:manejar`). Sin marca son los de toda la empresa, y hace falta ver todas sus marcas.
pub trait AjustesDeCobro: Send + Sync {
    /// Lo guardado; si no hay nada, vacío y sin versión.
    fn ver_ajustes(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        marca: Option<MarcaId>,
    ) -> impl Future<Output = Result<AjustesDeCobroVista, ErrorServicioVentas>> + Send;
    /// Reemplaza lo guardado y lo devuelve con su versión nueva.
    fn guardar_ajustes(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        marca: Option<MarcaId>,
        ajustes: NuevosAjustesDeCobro,
    ) -> impl Future<Output = Result<AjustesDeCobroVista, ErrorServicioVentas>> + Send;
    /// Pone la imagen del QR al Yape guardado (PNG, JPEG o WEBP), con la versión que se vio, y devuelve los ajustes como quedan.
    fn subir_qr(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        marca: Option<MarcaId>,
        qr: ImagenQr,
    ) -> impl Future<Output = Result<AjustesDeCobroVista, ErrorServicioVentas>> + Send;
    /// La imagen del QR guardado, para verla en los ajustes.
    fn ver_qr(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        marca: Option<MarcaId>,
    ) -> impl Future<Output = Result<CapturaVista, ErrorServicioVentas>> + Send;
}

/// La imagen del QR que sube el Administrador, con la versión de los ajustes que estaba viendo.
#[derive(Debug, Clone)]
pub struct ImagenQr {
    pub content_type: String,
    pub bytes: Vec<u8>,
    pub version: Option<String>,
}
