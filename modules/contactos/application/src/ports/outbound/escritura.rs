//! Puertos de salida de los comandos: escribir contactos y consentimientos y devolver cómo quedaron, como entidad del
//! dominio. Cada método recibe el [`Autor`] del cambio y deja su fila de auditoría en la MISMA transacción: si el cambio
//! falla no queda fila, y si la fila falla no se guarda el cambio (015-R12).

use contactos_domain::{
    CambiosContacto, Consentimiento, Contacto, NuevoConsentimiento, NuevoContacto, Telefono,
};
use kernel::{Autor, ContactoId, EmpresaId, ErrorAlmacen, Version};
use std::future::Future;

/// Por qué no se pudo guardar.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ErrorGuardar {
    #[error("ya hay un contacto con ese teléfono, correo o id de WhatsApp")]
    IdentidadRepetida,
    #[error("ya hay un contacto con ese documento")]
    DocumentoRepetido,
    #[error("el contacto no existe en la empresa")]
    NoExiste,
    #[error("el contacto cambió desde que se leyó")]
    ConflictoVersion,
    #[error(transparent)]
    Almacen(#[from] ErrorAlmacen),
}

/// Escribir contactos.
pub trait GuardarContacto: Send + Sync {
    /// Crea el contacto con sus identidades (todas principales) en una sola transacción: si una identidad ya existe en la
    /// empresa, no queda nada, ni siquiera el contacto. Anota `crear`.
    fn crear(
        &self,
        autor: &Autor,
        empresa: EmpresaId,
        nuevo: &NuevoContacto,
    ) -> impl Future<Output = Result<Contacto, ErrorGuardar>> + Send;
    /// Cambia el nombre o el documento solo si la versión coincide, y sube la versión. Anota `editar` con lo que cambió.
    fn editar(
        &self,
        autor: &Autor,
        empresa: EmpresaId,
        contacto: ContactoId,
        cambios: &CambiosContacto,
        version: Version,
    ) -> impl Future<Output = Result<Contacto, ErrorGuardar>> + Send;
    /// Devuelve el contacto de la empresa con ese teléfono o lo crea sin nombre. Es idempotente, también con pedidos a la
    /// vez: el que pierde la carrera encuentra el contacto del que ganó. El `bool` dice si lo creó esta llamada. Anota
    /// `crear` solo cuando crea.
    fn buscar_o_crear_por_telefono(
        &self,
        autor: &Autor,
        empresa: EmpresaId,
        telefono: &Telefono,
    ) -> impl Future<Output = Result<(Contacto, bool), ErrorGuardar>> + Send;
}

/// Escribir consentimientos.
pub trait GuardarConsentimiento: Send + Sync {
    /// Agrega una fila al historial del contacto con la hora del servidor; nunca cambia las anteriores.
    /// [`ErrorGuardar::NoExiste`] si el contacto no es de la empresa. Anota `registrar_consentimiento`.
    fn registrar(
        &self,
        autor: &Autor,
        empresa: EmpresaId,
        contacto: ContactoId,
        nuevo: &NuevoConsentimiento,
    ) -> impl Future<Output = Result<Consentimiento, ErrorGuardar>> + Send;
}
