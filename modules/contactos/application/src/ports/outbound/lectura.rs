//! Puertos de salida de las consultas: leer contactos ya armados como vistas, sin pasar por las entidades del dominio.

use crate::busqueda::{BusquedaContactos, BusquedaPorPersona};
use crate::vista::{ContactoItem, ContactoVista};
use contactos_api::ContactoResumen;
use kernel::{ContactoId, EmpresaId, ErrorAlmacen, Limite};
use std::future::Future;

/// Leer contactos para mostrarlos.
pub trait LeerContactos: Send + Sync {
    /// El contacto con sus identidades y su consentimiento vigente, o `None` si no es de la empresa.
    fn contacto(
        &self,
        empresa: EmpresaId,
        contacto: ContactoId,
    ) -> impl Future<Output = Result<Option<ContactoVista>, ErrorAlmacen>> + Send;
    /// Hasta `limite + 1` contactos ordenados por id, después de `despues`, que cumplen la búsqueda.
    fn listar(
        &self,
        empresa: EmpresaId,
        busqueda: &BusquedaContactos,
        despues: Option<ContactoId>,
        limite: Limite,
    ) -> impl Future<Output = Result<Vec<ContactoItem>, ErrorAlmacen>> + Send;
}

/// Leer el resumen que contactos ofrece a los demás módulos.
pub trait LeerResumenContacto: Send + Sync {
    /// El resumen, o `None` si el contacto no es de la empresa.
    fn resumen(
        &self,
        empresa: EmpresaId,
        contacto: ContactoId,
    ) -> impl Future<Output = Result<Option<ContactoResumen>, ErrorAlmacen>> + Send;
    /// Los resúmenes de esos contactos que sean de la empresa, ordenados por id, en una sola sentencia. El llamador ya acotó la
    /// lista a [`contactos_api::MAX_RESUMENES`].
    fn resumenes(
        &self,
        empresa: EmpresaId,
        contactos: &[ContactoId],
    ) -> impl Future<Output = Result<Vec<ContactoResumen>, ErrorAlmacen>> + Send;
    /// Hasta `limite` resúmenes de la empresa que cumplen la búsqueda, en una sola sentencia. El llamador ya acotó el límite.
    fn buscar(
        &self,
        empresa: EmpresaId,
        busqueda: &BusquedaPorPersona,
        limite: u16,
    ) -> impl Future<Output = Result<Vec<ContactoResumen>, ErrorAlmacen>> + Send;
}
