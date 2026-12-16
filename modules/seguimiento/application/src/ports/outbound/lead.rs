//! Puerto de salida del registro desde una landing: buscar un registro ya hecho y guardar uno nuevo con todo lo de seguimiento en
//! una sola transacción (spec 022-R8). Lo implementa `seguimiento-outbound`; en las pruebas, un doble en memoria con el mismo
//! contrato (LSP).

use kernel::{Autor, ContactoId, EmpresaId, ErrorAlmacen, LeadId, OportunidadId};
use seguimiento_domain::{NuevoLead, Origen};
use std::future::Future;

/// Cómo quedó un lead guardado: su contacto, el lead, su oportunidad y si esta llamada lo creó.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LeadGuardado {
    pub contacto: ContactoId,
    pub lead: LeadId,
    /// La oportunidad nueva o la que ya estaba abierta.
    pub oportunidad: OportunidadId,
    /// `false` si el `id_externo` ya estaba registrado.
    pub nuevo: bool,
}

/// Guardar el lead que llega de una landing o de un formulario de Meta.
pub trait GuardarLeadDeLanding: Send + Sync {
    /// El lead ya registrado con ese `(origen, id_externo)` en la empresa, con su oportunidad y `nuevo = false`; `None` si no hay.
    /// Solo lee.
    fn buscar_registrado(
        &self,
        empresa: EmpresaId,
        origen: Origen,
        id_externo: &str,
    ) -> impl Future<Output = Result<Option<LeadGuardado>, ErrorAlmacen>> + Send;

    /// En una transacción: el lead con sus respuestas y la oportunidad (la abierta de ese contacto y marca, o una nueva en `nuevo`
    /// con su historial y su cadencia), más su fila de auditoría del `autor` sin datos personales. Si otro pedido a la vez ya
    /// guardó el mismo `id_externo`, no deja nada y devuelve el de ese pedido con `nuevo = false`.
    fn registrar(
        &self,
        autor: &Autor,
        empresa: EmpresaId,
        contacto: ContactoId,
        nuevo: &NuevoLead,
    ) -> impl Future<Output = Result<LeadGuardado, ErrorAlmacen>> + Send;
}
