//! Puerto de salida de la cola de plantillas (spec 026): elegir el número y la plantilla de una marca y dejar en la cola de salida el
//! mensaje del `sistema` que las usa. Lo usa [`crate::use_cases`] para `conversaciones_api::EncolarPlantilla`; lo implementa PostgreSQL.

use super::externos::ContactoDelChat;
use conversaciones_api::ErrorEncolarPlantilla;
use conversaciones_domain::{ClaveDeEncolado, PlantillaAEnviar};
use kernel::{Autor, CanalId, EmpresaId, MarcaId, MensajeId, PlantillaId};
use std::future::Future;

/// El número y la plantilla elegidos para una marca.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DestinoDePlantilla {
    pub canal: CanalId,
    pub plantilla: PlantillaId,
}

/// Encolar una plantilla como mensaje del `sistema`.
pub trait ColaDePlantillas: Send + Sync {
    /// El canal de WhatsApp conectado más antiguo de la marca (por fecha de creación) y, en él, la plantilla aprobada con ese nombre
    /// (si hay varios idiomas, el primero por idioma). Sin canal, [`ErrorEncolarPlantilla::SinNumero`]; con canal pero sin plantilla
    /// aprobada, [`ErrorEncolarPlantilla::PlantillaNoDisponible`]. Solo lee: no crea nada.
    fn destino(
        &self,
        empresa: EmpresaId,
        marca: MarcaId,
        plantilla: &PlantillaAEnviar,
    ) -> impl Future<Output = Result<DestinoDePlantilla, ErrorEncolarPlantilla>> + Send;

    /// El mensaje que ya se encoló con esa clave en la empresa, si lo hay. Una lectura: el reintento de un pedido responde con el
    /// mismo id aunque el número o la plantilla ya no estén disponibles.
    fn ya_encolado(
        &self,
        empresa: EmpresaId,
        clave: &ClaveDeEncolado,
    ) -> impl Future<Output = Result<Option<MensajeId>, ErrorEncolarPlantilla>> + Send;

    /// En UNA transacción: abre o reutiliza el chat del contacto en ese número, guarda el mensaje del `sistema` (con el cuerpo de la
    /// plantilla y sus variables), lo deja en la cola de salida y anota `encolar_plantilla`. Si la plantilla ya no está aprobada,
    /// [`ErrorEncolarPlantilla::PlantillaNoDisponible`] y no queda nada. Con clave ([`PlantillaAEnviar::clave`]): si otro pedido con
    /// la misma clave se adelantó (también a la vez), no deja nada y devuelve el id de ese.
    fn encolar(
        &self,
        autor: &Autor,
        empresa: EmpresaId,
        destino: &DestinoDePlantilla,
        contacto: &ContactoDelChat,
        plantilla: &PlantillaAEnviar,
    ) -> impl Future<Output = Result<MensajeId, ErrorEncolarPlantilla>> + Send;
}
