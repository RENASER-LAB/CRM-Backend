//! Las consultas de invitaciones: comprueban el permiso del actor y leen vistas por el puerto de lectura. No usan puertos
//! ni tipos de escritura (lo vigila `architecture-tests`).

use super::error::ErrorInvitaciones;
use crate::ports::inbound::ConsultasInvitaciones;
use crate::ports::outbound::{ConsultaEmpresa, EstadoEmpresa, LeerInvitaciones};
use crate::vista::InvitacionVista;
use kernel::{Acceso, Actor, EmpresaId, Permiso};

/// Las consultas, genéricas sobre el almacén de lectura y la consulta a empresas (DIP).
pub struct ServicioConsultasInvitaciones<L, E> {
    lectura: L,
    empresas: E,
}

impl<L, E> ServicioConsultasInvitaciones<L, E> {
    pub fn nuevo(lectura: L, empresas: E) -> Self {
        Self { lectura, empresas }
    }
}

impl<L, E> ConsultasInvitaciones for ServicioConsultasInvitaciones<L, E>
where
    L: LeerInvitaciones,
    E: ConsultaEmpresa,
{
    /// Con el permiso `invitaciones:manejar` ([`Actor::puede`], con [`Acceso::registrar`]) y la empresa que existe, lee las
    /// pendientes con [`LeerInvitaciones::pendientes`]. A quien no ve la empresa, como si no existiera.
    async fn pendientes(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
    ) -> Result<Vec<InvitacionVista>, ErrorInvitaciones> {
        let estado = self
            .empresas
            .estado(empresa)
            .await?
            .ok_or(ErrorInvitaciones::EmpresaNoExiste)?;
        match actor
            .puede(
                empresa,
                Permiso::InvitacionesManejar,
                estado == EstadoEmpresa::Activa,
            )
            .registrar(actor, Some(empresa))
        {
            Acceso::Permitido => Ok(self.lectura.pendientes(empresa).await?),
            Acceso::SinPermiso => Err(ErrorInvitaciones::SinPermiso),
            Acceso::Oculto => Err(ErrorInvitaciones::EmpresaNoExiste),
        }
    }
}
