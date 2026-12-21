//! Puerto de salida: guardar y leer la captura de un pago. Lo implementa un adaptador con la API de archivos; sin almacén
//! configurado, [`SinAlmacenDeCapturas`] responde que no está disponible.

use kernel::{EmpresaId, ErrorAlmacen, UsuarioId};
use std::future::Future;
use uuid::Uuid;
use ventas_domain::{Captura, TipoCaptura};

/// Por qué no se pudo guardar o leer una captura.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ErrorCaptura {
    /// El servicio no tiene dónde guardar archivos (falta su directorio): se responde 503 con un mensaje claro.
    #[error("no hay dónde guardar las capturas")]
    SinAlmacen,
    /// El almacén rechazó el archivo (tipo o tamaño): reintentar no lo arregla.
    #[error("el almacén no aceptó la captura: {0}")]
    Invalida(String),
    #[error(transparent)]
    Almacen(#[from] ErrorAlmacen),
}

/// Los bytes de una captura y su tipo, tal como se guardaron.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CapturaLeida {
    pub bytes: Vec<u8>,
    pub tipo: TipoCaptura,
}

/// Guardar, leer y descartar capturas.
pub trait AlmacenDeCapturas: Send + Sync {
    /// Guarda la captura de una empresa y devuelve el id de su archivo. Es idempotente: los mismos bytes dan el mismo id.
    fn guardar(
        &self,
        empresa: EmpresaId,
        captura: &Captura,
        subido_por: Option<UsuarioId>,
    ) -> impl Future<Output = Result<Uuid, ErrorCaptura>> + Send;
    /// Lee la captura de una empresa; `None` si no existe en ella (la de otra empresa tampoco se ve).
    fn leer(
        &self,
        empresa: EmpresaId,
        id: Uuid,
    ) -> impl Future<Output = Result<Option<CapturaLeida>, ErrorCaptura>> + Send;
    /// Descarta una captura recién guardada cuando el pago que la iba a usar no se pudo guardar (todo o nada). Como guardar es
    /// idempotente, solo puede borrar un archivo que ningún pago cite. Hasta que archivos ofrezca descartar, el adaptador real la deja sin pago y lo avisa en las trazas.
    fn descartar(
        &self,
        empresa: EmpresaId,
        id: Uuid,
    ) -> impl Future<Output = Result<(), ErrorCaptura>> + Send;
}

/// El almacén de cuando el servicio arranca sin directorio de archivos: ninguna operación se puede hacer.
#[derive(Debug, Clone, Copy, Default)]
pub struct SinAlmacenDeCapturas;

impl AlmacenDeCapturas for SinAlmacenDeCapturas {
    /// Siempre `SinAlmacen`.
    async fn guardar(&self, _: EmpresaId, _: &Captura, _: Option<UsuarioId>) -> Result<Uuid, ErrorCaptura> {
        Err(ErrorCaptura::SinAlmacen)
    }

    /// Siempre `SinAlmacen`.
    async fn leer(&self, _: EmpresaId, _: Uuid) -> Result<Option<CapturaLeida>, ErrorCaptura> {
        Err(ErrorCaptura::SinAlmacen)
    }

    /// No hay nada que descartar.
    async fn descartar(&self, _: EmpresaId, _: Uuid) -> Result<(), ErrorCaptura> {
        Ok(())
    }
}

impl<K: AlmacenDeCapturas> AlmacenDeCapturas for Option<K> {
    /// Con almacén guarda en él; sin almacén (el servicio arrancó sin directorio de archivos), `SinAlmacen`.
    async fn guardar(&self, e: EmpresaId, c: &Captura, por: Option<UsuarioId>) -> Result<Uuid, ErrorCaptura> {
        match self {
            Some(k) => k.guardar(e, c, por).await,
            None => SinAlmacenDeCapturas.guardar(e, c, por).await,
        }
    }

    /// Con almacén lee de él; sin almacén, `SinAlmacen`.
    async fn leer(&self, e: EmpresaId, id: Uuid) -> Result<Option<CapturaLeida>, ErrorCaptura> {
        match self {
            Some(k) => k.leer(e, id).await,
            None => SinAlmacenDeCapturas.leer(e, id).await,
        }
    }

    /// Con almacén descarta en él; sin almacén no hay nada que descartar.
    async fn descartar(&self, e: EmpresaId, id: Uuid) -> Result<(), ErrorCaptura> {
        match self {
            Some(k) => k.descartar(e, id).await,
            None => Ok(()),
        }
    }
}
