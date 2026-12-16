//! Puertos de salida hacia el módulo de contactos, sin depender de él (DIP y ARCH-04): buscar o crear por teléfono (lo usan
//! los comandos) y leer el nombre y los datos de varios contactos (lo usan las consultas). Los implementa un adaptador sobre
//! `contactos-api`.

use crate::vista::ContactoVista;
use kernel::{ContactoId, EmpresaId, ErrorAlmacen};
use std::future::Future;

/// Por qué no se pudo buscar o crear el contacto.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ErrorContacto {
    /// El teléfono no es un E.164: el cliente tiene que corregirlo.
    #[error("el teléfono no es un número E.164")]
    TelefonoInvalido,
    #[error("la empresa no existe")]
    EmpresaNoExiste,
    #[error("la empresa está suspendida")]
    EmpresaSuspendida,
    #[error(transparent)]
    Almacen(#[from] ErrorAlmacen),
}

/// Buscar o crear a la persona por su teléfono (un comando de otro módulo).
pub trait ResolverContacto: Send + Sync {
    /// El contacto de la empresa con ese teléfono; si no hay, lo crea. Es idempotente: el mismo teléfono dos veces, también a
    /// la vez, es el mismo contacto.
    fn buscar_o_crear_por_telefono(
        &self,
        empresa: EmpresaId,
        telefono: &str,
    ) -> impl Future<Output = Result<ContactoVista, ErrorContacto>> + Send;
}

/// Leer los datos de varios contactos de una empresa (una consulta de otro módulo).
pub trait LeerContactos: Send + Sync {
    /// Los contactos pedidos que existen en esa empresa (sin repetir y en cualquier orden). Un id que no existe no sale.
    fn resumenes(
        &self,
        empresa: EmpresaId,
        ids: &[ContactoId],
    ) -> impl Future<Output = Result<Vec<ContactoVista>, ErrorAlmacen>> + Send;
}
