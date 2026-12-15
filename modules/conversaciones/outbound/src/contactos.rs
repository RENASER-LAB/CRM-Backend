//! Buscar o crear el contacto de un teléfono por la API pública de contactos (`contactos-api`), nunca por sus tablas
//! (ARCH-04): chats no duplica nada del módulo de contactos.

use contactos_api::{BuscarOCrearContacto, ErrorBuscarOCrear};
use conversaciones_application::ports::outbound::{ContactoDelChat, ContactosDelChat, ErrorContacto};
use kernel::EmpresaId;
use std::sync::Arc;

/// Implementa [`ContactosDelChat`] con cualquier [`BuscarOCrearContacto`]; `apps/api` le pasa el servicio de comandos de
/// contactos.
pub struct ContactosPorApi<C>(pub Arc<C>);

impl<C: BuscarOCrearContacto> ContactosDelChat for ContactosPorApi<C> {
    /// Llama a [`BuscarOCrearContacto::buscar_o_crear_por_telefono`] (idempotente) y se queda con lo que chats necesita:
    /// el id, el nombre y el teléfono principal.
    async fn buscar_o_crear(
        &self,
        empresa: EmpresaId,
        telefono: &str,
    ) -> Result<ContactoDelChat, ErrorContacto> {
        let buscado = self
            .0
            .buscar_o_crear_por_telefono(empresa, telefono)
            .await
            .map_err(|e| match e {
                ErrorBuscarOCrear::TelefonoInvalido => ErrorContacto::TelefonoInvalido,
                ErrorBuscarOCrear::EmpresaNoExiste => ErrorContacto::EmpresaNoExiste,
                ErrorBuscarOCrear::EmpresaSuspendida => ErrorContacto::EmpresaSuspendida,
                ErrorBuscarOCrear::Almacen(a) => ErrorContacto::Almacen(a),
            })?;
        Ok(ContactoDelChat {
            id: buscado.contacto.id,
            nombre: buscado.contacto.nombre,
            telefono: buscado.contacto.telefono,
        })
    }
}
