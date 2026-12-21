//! Lo único de integraciones que otros módulos pueden usar: la referencia al secreto de una autorización de Meta vigente y los
//! datos públicos con que cobra una marca. Nunca devuelve el token. Anuncios la usa para leer un Pixel y mandar conversiones, y captación para leer un formulario de Lead Ads.
//! Ninguna operación recibe un actor: quien llama ya decidió el permiso.

use kernel::{EmpresaId, ErrorAlmacen, MarcaId};
use std::future::Future;
use uuid::Uuid;

/// Referencias de las integraciones de Meta activas y sin vencer; `None` si no existe, es de otra empresa o ya no sirve.
pub trait LeerCredencialMeta: Send + Sync {
    /// Por el id de la integración, el que guarda una cuenta de anuncios.
    fn de_integracion(
        &self,
        empresa: EmpresaId,
        integracion: Uuid,
    ) -> impl Future<Output = Result<Option<String>, ErrorAlmacen>> + Send;

    /// Por el id que le da Meta, el que llega en un aviso ya verificado.
    fn de_id_externo(
        &self,
        empresa: EmpresaId,
        id_externo: &str,
    ) -> impl Future<Output = Result<Option<String>, ErrorAlmacen>> + Send;
}

/// Los datos públicos con que cobra una marca, tal como se guardaron. Su forma la conoce y la valida ventas, que es quien cobra.
#[derive(Debug, Clone, PartialEq)]
pub struct CobroGuardado {
    pub datos: serde_json::Value,
    /// Los medios que ofrece, en su orden.
    pub medios: Vec<String>,
}

/// Leer con qué cobra una marca sin pasarela (spec 029).
pub trait LeerCobroGuardado: Send + Sync {
    /// Lo de la marca o, si no tiene propio, lo de toda la empresa; `None` si no hay ninguno. Sin marca, solo lo de la empresa.
    fn cobro_de(
        &self,
        empresa: EmpresaId,
        marca: Option<MarcaId>,
    ) -> impl Future<Output = Result<Option<CobroGuardado>, ErrorAlmacen>> + Send;
}
