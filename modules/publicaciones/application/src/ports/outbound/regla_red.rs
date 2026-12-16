//! Puertos de salida de las reglas por red: cuántos hashtags y caracteres admite cada red para una marca y un formato
//! (`publicaciones.reglas_red`, plan 012 §P7). Las decide cada cliente: el código no fija ningún número. Las usa el
//! caso de uso `producir` (al cargar) y la configuración de la marca (al guardar). Los implementa `publicaciones-outbound`.

use kernel::{EmpresaId, ErrorAlmacen, MarcaId};
use publicaciones_domain::{Formato, Plataforma, ReglaRed};
use std::future::Future;

/// Cargar la regla de una red. Es del lado de los comandos: la usa `producir` para normalizar hashtags y medir el texto.
pub trait CargarReglaRed: Send + Sync {
    /// La regla de `(marca, plataforma, formato)`; `None` si el cliente no la configuró (el caso de uso decide qué hacer:
    /// no inventa un tope).
    fn regla(
        &self,
        empresa: EmpresaId,
        marca: MarcaId,
        plataforma: Plataforma,
        formato: Formato,
    ) -> impl Future<Output = Result<Option<ReglaRed>, ErrorAlmacen>> + Send;
}

/// Qué impidió guardar la regla.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ErrorGuardarReglaRed {
    #[error("la marca no existe en la empresa")]
    MarcaNoExiste,
    /// Un tope que el almacén no puede guardar (fuera del rango de `smallint` o `integer`).
    #[error("el tope no cabe en el almacén")]
    TopeFueraDeRango,
    #[error(transparent)]
    Almacen(#[from] ErrorAlmacen),
}

/// Guardar la regla de una red (alta o cambio) para una marca y un formato.
pub trait GuardarReglaRed: Send + Sync {
    /// Crea la regla o cambia sus topes si ya existía: repetir el mismo pedido deja el mismo resultado. La plataforma
    /// la lleva `regla`.
    fn guardar(
        &self,
        empresa: EmpresaId,
        marca: MarcaId,
        formato: Formato,
        regla: &ReglaRed,
    ) -> impl Future<Output = Result<(), ErrorGuardarReglaRed>> + Send;
}
