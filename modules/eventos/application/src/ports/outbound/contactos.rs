//! Puerto de salida de los dos lados: los contactos (módulo contactos), sin depender de él. La puerta busca por nombre, DNI o
//! teléfono entre los contactos y las vistas piden sus datos de varios en un solo viaje.

use kernel::{ContactoId, EmpresaId, ErrorAlmacen};
use std::future::Future;

/// Lo que eventos muestra de un contacto.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContactoLeido {
    pub id: ContactoId,
    pub nombre: String,
    pub dni: Option<String>,
    pub telefono: Option<String>,
}

/// Leer contactos de otro módulo (por su API pública).
pub trait LeerContactos: Send + Sync {
    /// Los datos de varios contactos en un solo viaje (sin N+1). Los que no existen no vienen.
    fn de_ids(
        &self,
        empresa: EmpresaId,
        ids: &[ContactoId],
    ) -> impl Future<Output = Result<Vec<ContactoLeido>, ErrorAlmacen>> + Send;

    /// Los contactos cuyo nombre, DNI o últimos dígitos del teléfono coinciden con el texto (la búsqueda de la puerta).
    fn buscar(
        &self,
        empresa: EmpresaId,
        texto: &str,
        limite: u16,
    ) -> impl Future<Output = Result<Vec<ContactoId>, ErrorAlmacen>> + Send;
}
