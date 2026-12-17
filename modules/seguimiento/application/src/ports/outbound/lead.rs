//! Puerto de salida del registro desde una landing: buscar un registro ya hecho, guardar uno nuevo y completar uno incompleto, cada
//! uno con todo lo de seguimiento en una sola transacción (spec 027-R8). Lo implementa `seguimiento-outbound`; en las pruebas, un
//! doble en memoria con el mismo contrato (LSP).

use kernel::{Autor, ContactoId, EmpresaId, ErrorAlmacen, LeadId, MarcaId, OportunidadId};
use seguimiento_domain::{NuevoLead, Origen};
use std::future::Future;

/// Cómo está un lead guardado: su contacto, el lead, su oportunidad, su marca y si está completo.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LeadGuardado {
    pub contacto: ContactoId,
    pub lead: LeadId,
    /// La oportunidad nueva o la que ya estaba abierta.
    pub oportunidad: OportunidadId,
    /// La marca para la que se registró (nula en los leads que no vienen de una landing).
    pub marca: Option<MarcaId>,
    /// `true` si el lead está completo (`completado_en` no es nulo).
    pub completo: bool,
}

/// Guardar el lead que llega de una landing o de un formulario de Meta.
pub trait GuardarLeadDeLanding: Send + Sync {
    /// El lead ya registrado con ese `(origen, id_externo)` en la empresa, con su oportunidad; `None` si no hay. Solo lee.
    fn buscar_registrado(
        &self,
        empresa: EmpresaId,
        origen: Origen,
        id_externo: &str,
    ) -> impl Future<Output = Result<Option<LeadGuardado>, ErrorAlmacen>> + Send;

    /// En una transacción: el lead (completo o incompleto, según [`NuevoLead::completo`]) con sus respuestas y la oportunidad (la
    /// abierta de ese contacto y marca, o una nueva en `nuevo` con su historial y su cadencia), más su fila de auditoría del
    /// `autor` sin datos personales. `None` si otro pedido a la vez ya guardó el mismo `id_externo`: no deja nada y quien llama
    /// vuelve a mirar con [`Self::buscar_registrado`].
    fn registrar(
        &self,
        autor: &Autor,
        empresa: EmpresaId,
        contacto: ContactoId,
        nuevo: &NuevoLead,
    ) -> impl Future<Output = Result<Option<LeadGuardado>, ErrorAlmacen>> + Send;

    /// En una transacción, completa el lead incompleto `lead`: agrega sus respuestas (si una pregunta ya estaba, vale la última),
    /// lo calculado por el servidor (`calificado` y `puntaje`, sin pisar con nada lo que ya había) y la hora en que se completó, y
    /// anota su fila de auditoría. No crea otro lead, otra oportunidad ni otra cadencia. `None` si ya estaba completo (por ejemplo,
    /// otro pedido a la vez lo completó primero): no deja nada, y es lo que hace que de varios pedidos a la vez solo uno diga «lo
    /// completé».
    fn completar(
        &self,
        autor: &Autor,
        empresa: EmpresaId,
        lead: LeadId,
        nuevo: &NuevoLead,
    ) -> impl Future<Output = Result<Option<LeadGuardado>, ErrorAlmacen>> + Send;
}
