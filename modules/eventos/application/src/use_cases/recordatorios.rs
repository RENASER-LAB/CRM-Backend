//! Comandos de los recordatorios: registrar a quién se le mandó cada aviso (una sola vez por inscripción) y marcar un
//! recordatorio como enviado. El envío real por WhatsApp no está aquí: lo hace el módulo de chats y llama a estos comandos. El
//! permiso es `eventos:manejar`.

use super::acceso::{Entorno, producto_visible};
use super::error::ErrorDeEventos;
use crate::ports::outbound::{
    CargarInscripcion, CargarRecordatorio, ConsultaEmpresa, GuardarRecordatorio, LeerMarcasVisibles,
    LeerProductos, Reloj,
};
use eventos_api::{InscripcionId, RecordatorioId};
use kernel::{Actor, Autor, EmpresaId, MensajeId, Permiso};

/// Los comandos de los recordatorios.
pub struct ComandosDeRecordatorios<E, M, R, P, CR, CI, GR> {
    pub entorno: Entorno<E, M, R>,
    pub productos: P,
    pub recordatorios: CR,
    pub inscripciones: CI,
    pub guardar: GR,
}

impl<E, M, R, P, CR, CI, GR> ComandosDeRecordatorios<E, M, R, P, CR, CI, GR>
where
    E: ConsultaEmpresa,
    M: LeerMarcasVisibles,
    R: Reloj,
    P: LeerProductos,
    CR: CargarRecordatorio,
    CI: CargarInscripcion,
    GR: GuardarRecordatorio,
{
    /// Anota que el recordatorio se mandó a esa inscripción (con el mensaje que salió, si lo hay). La inscripción tiene que ser
    /// de la misma fecha que el recordatorio. Devuelve `true` si lo anotó y `false` si ya estaba: nunca duplica.
    pub async fn registrar_envio(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        recordatorio: RecordatorioId,
        inscripcion: InscripcionId,
        mensaje: Option<MensajeId>,
    ) -> Result<bool, ErrorDeEventos> {
        let marcas = self
            .entorno
            .decidir(actor, empresa, Permiso::EventosManejar, true)
            .await?;
        let r = self
            .recordatorios
            .por_id(empresa, recordatorio)
            .await?
            .ok_or(ErrorDeEventos::NoExiste)?;
        producto_visible(&self.productos, &marcas, empresa, r.producto).await?;
        let i = self
            .inscripciones
            .por_id(empresa, inscripcion)
            .await?
            .ok_or(ErrorDeEventos::NoExiste)?;
        if i.fecha != r.fecha {
            return Err(ErrorDeEventos::NoExiste);
        }
        Ok(self
            .guardar
            .registrar_envio(empresa, &Autor::equipo(actor), recordatorio, inscripcion, mensaje)
            .await?)
    }

    /// Marca el recordatorio como enviado: solo desde «programado».
    pub async fn marcar_enviado(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        recordatorio: RecordatorioId,
    ) -> Result<(), ErrorDeEventos> {
        let marcas = self
            .entorno
            .decidir(actor, empresa, Permiso::EventosManejar, true)
            .await?;
        let r = self
            .recordatorios
            .por_id(empresa, recordatorio)
            .await?
            .ok_or(ErrorDeEventos::NoExiste)?;
        producto_visible(&self.productos, &marcas, empresa, r.producto).await?;
        let mut despues = r.recordatorio;
        despues.marcar_enviado()?;
        Ok(self
            .guardar
            .guardar_cambio(
                empresa,
                &Autor::equipo(actor),
                recordatorio,
                &r.recordatorio,
                &despues,
            )
            .await?)
    }
}
