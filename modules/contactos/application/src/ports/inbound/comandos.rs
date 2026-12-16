//! Puerto de entrada de los comandos: lo que cambia contactos. Datos simples; el caso de uso los valida (ARCH-03).

use crate::use_cases::ErrorContactos;
use crate::vista::{ConsentimientoVista, ContactoVista};
use contactos_domain::IdentidadId;
use kernel::{Actor, ContactoId, EmpresaId, Version};
use std::future::Future;

/// Crear un contacto: al menos una identidad (teléfono, correo o id de WhatsApp).
#[derive(Debug, Clone, Default)]
pub struct CrearContacto {
    pub nombre: Option<String>,
    pub tipo_documento: Option<String>,
    pub numero_documento: Option<String>,
    pub telefono: Option<String>,
    pub correo: Option<String>,
    pub whatsapp_id: Option<String>,
}

/// Cambiar el nombre o el documento; exige la versión que se leyó. `None` deja el campo; `Some(None)` lo quita.
#[derive(Debug, Clone)]
pub struct EditarContacto {
    pub version: Version,
    pub nombre: Option<Option<String>>,
    pub tipo_documento: Option<Option<String>>,
    pub numero_documento: Option<Option<String>>,
}

/// Agregar un teléfono, correo o id de WhatsApp a un contacto que ya existe; exige la versión que se leyó.
#[derive(Debug, Clone)]
pub struct AgregarIdentidad {
    pub version: Version,
    /// `telefono`, `email` o `whatsapp_id`.
    pub tipo: String,
    pub valor: String,
}

/// Registrar que el contacto acepta (`otorgado`) o retira un consentimiento.
#[derive(Debug, Clone)]
pub struct RegistrarConsentimiento {
    pub finalidad: String,
    pub canal: String,
    pub otorgado: bool,
    pub fuente: String,
}

/// Todo lo que cambia a los contactos de una empresa, siempre en nombre de un [`Actor`] cuyo permiso decide el caso de uso
/// (ARCH-02). Lo implementa [`crate::ServicioComandosContactos`] y lo llaman los `POST` y `PATCH` del adaptador HTTP.
pub trait ComandosContactos: Send + Sync {
    fn crear(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        datos: CrearContacto,
    ) -> impl Future<Output = Result<ContactoVista, ErrorContactos>> + Send;
    fn editar(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        contacto: ContactoId,
        datos: EditarContacto,
    ) -> impl Future<Output = Result<ContactoVista, ErrorContactos>> + Send;
    /// Suma una identidad al contacto ([`AgregarIdentidad`]); sube la versión del contacto. Un valor que ya existe en la
    /// empresa es [`ErrorContactos::IdentidadRepetida`].
    fn agregar_identidad(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        contacto: ContactoId,
        datos: AgregarIdentidad,
    ) -> impl Future<Output = Result<ContactoVista, ErrorContactos>> + Send;
    /// Quita una identidad del contacto; exige la versión que se leyó y sube la del contacto. Siempre queda al menos una
    /// ([`ErrorContactos::UltimaIdentidad`]).
    fn quitar_identidad(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        contacto: ContactoId,
        identidad: IdentidadId,
        version: Version,
    ) -> impl Future<Output = Result<ContactoVista, ErrorContactos>> + Send;
    /// Agrega una fila al historial y devuelve lo registrado.
    fn registrar_consentimiento(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        contacto: ContactoId,
        datos: RegistrarConsentimiento,
    ) -> impl Future<Output = Result<ConsentimientoVista, ErrorContactos>> + Send;
}
