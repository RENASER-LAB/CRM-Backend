//! Puertos de salida de los comandos: escribir contactos y consentimientos y devolver cómo quedaron, como entidad del
//! dominio. Cada método recibe el [`Autor`] del cambio y deja su fila de auditoría en la MISMA transacción: si el cambio
//! falla no queda fila, y si la fila falla no se guarda el cambio (015-R12).

use contactos_domain::{
    AceptacionValida, CambiosContacto, Consentimiento, Contacto, IdentidadId, NuevaIdentidad,
    NuevoConsentimiento, NuevoContacto, Telefono,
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
    #[error("esa identidad no es del contacto")]
    IdentidadNoExiste,
    #[error("un contacto necesita al menos una identidad")]
    UltimaIdentidad,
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

/// Escribir las identidades de un contacto que ya existe. Las dos operaciones comparten la versión del contacto: la comprueban,
/// la suben y anotan su auditoría en la MISMA transacción que el cambio.
pub trait GuardarIdentidad: Send + Sync {
    /// Suma la identidad solo si `version` coincide, y sube la versión del contacto. Es la principal de su tipo si el contacto
    /// no tenía otra de ese tipo; si no, queda como secundaria. [`ErrorGuardar::IdentidadRepetida`] si el valor ya existe en
    /// la empresa (de este o de otro contacto), [`ErrorGuardar::NoExiste`] si el contacto no es de la empresa y
    /// [`ErrorGuardar::ConflictoVersion`] si cambió. Anota `agregar_identidad`.
    fn agregar_identidad(
        &self,
        autor: &Autor,
        empresa: EmpresaId,
        contacto: ContactoId,
        nueva: &NuevaIdentidad,
        version: Version,
    ) -> impl Future<Output = Result<Contacto, ErrorGuardar>> + Send;
    /// Quita la identidad solo si `version` coincide, y sube la versión del contacto. Nunca deja al contacto sin identidades
    /// ([`ErrorGuardar::UltimaIdentidad`], sin cambiar nada); si era la principal de su tipo, la más antigua de ese tipo pasa a
    /// ser la principal. [`ErrorGuardar::IdentidadNoExiste`] si no es de ese contacto. Anota `quitar_identidad`.
    fn quitar_identidad(
        &self,
        autor: &Autor,
        empresa: EmpresaId,
        contacto: ContactoId,
        identidad: IdentidadId,
        version: Version,
    ) -> impl Future<Output = Result<Contacto, ErrorGuardar>> + Send;
}

/// Escribir consentimientos.
pub trait GuardarConsentimiento: Send + Sync {
    /// Agrega una fila al historial del contacto con la hora del servidor; nunca cambia las anteriores. Antes bloquea la fila del
    /// contacto, igual que la aceptación de una landing, para que dos altas o bajas a la vez queden en orden.
    /// [`ErrorGuardar::NoExiste`] si el contacto no es de la empresa. Anota `registrar_consentimiento`.
    fn registrar(
        &self,
        autor: &Autor,
        empresa: EmpresaId,
        contacto: ContactoId,
        nuevo: &NuevoConsentimiento,
    ) -> impl Future<Output = Result<Consentimiento, ErrorGuardar>> + Send;
}

/// Por qué no se pudo guardar la aceptación de una landing.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ErrorAceptar {
    /// El teléfono es de otro contacto que el esperado: no se guardó nada, ni un contacto nuevo.
    #[error("el teléfono es de otro contacto")]
    ContactoDistinto,
    #[error(transparent)]
    Almacen(#[from] ErrorAlmacen),
}

/// Escribir la aceptación que una persona da al llenar una landing.
pub trait GuardarAceptacionDeLanding: Send + Sync {
    /// En UNA transacción fijada a la empresa: busca o crea el contacto con ese teléfono (la misma lógica de
    /// [`GuardarContacto::buscar_o_crear_por_telefono`], idempotente y segura con pedidos a la vez) y, si `esperado` es `Some` y el
    /// contacto es otro, [`ErrorAceptar::ContactoDistinto`] sin dejar nada. Con el contacto bloqueado, agrega al historial una fila
    /// por cada cobertura de la aceptación con versión, texto e IP (también a quien se había dado de baja: es una fila nueva y la
    /// baja anterior no se toca; la misma prueba ya vigente no se repite), rellena el nombre solo si estaba vacío, suma el correo si
    /// es libre y anota `aceptar_desde_landing` (sin datos personales). Si algo falla no queda nada, ni el contacto nuevo.
    /// Devuelve el id del contacto.
    fn aceptar_desde_landing(
        &self,
        autor: &Autor,
        empresa: EmpresaId,
        telefono: &Telefono,
        esperado: Option<ContactoId>,
        aceptacion: &AceptacionValida,
    ) -> impl Future<Output = Result<ContactoId, ErrorAceptar>> + Send;
}
