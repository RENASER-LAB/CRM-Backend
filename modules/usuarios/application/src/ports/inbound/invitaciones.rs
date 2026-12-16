//! Puertos de entrada de las invitaciones: `ComandosInvitaciones` cambia datos y `ConsultasInvitaciones` solo lee. Datos
//! simples; el caso de uso los valida (ARCH-03).

use crate::use_cases::ErrorInvitaciones;
use crate::vista::{AceptadaVista, InvitacionVista};
use kernel::{Actor, EmpresaId, RolId};
use std::future::Future;
use usuarios_domain::InvitacionId;

/// Invitar a una persona: su correo, su nombre, el rol que tendrá y cómo entrará (`contrasena` o `google`).
#[derive(Debug, Clone)]
pub struct InvitarPersona {
    pub correo: String,
    pub nombre: String,
    pub rol_id: RolId,
    pub acceso: String,
}

/// Todo lo que cambia las invitaciones, siempre en nombre de un [`Actor`] cuyo permiso decide el caso de uso (ARCH-02).
/// Lo implementa [`crate::ServicioComandosInvitaciones`] y lo llaman los `POST` del adaptador HTTP.
pub trait ComandosInvitaciones: Send + Sync {
    /// Invita (`POST …/invitaciones`): guarda la invitación, prepara la cuenta si entra con contraseña y manda el correo.
    fn invitar(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        datos: InvitarPersona,
    ) -> impl Future<Output = Result<InvitacionVista, ErrorInvitaciones>> + Send;
    /// Reenvía (`POST …/invitaciones/{id}/reenviar`): token nuevo, el anterior deja de servir, y otro correo.
    fn reenviar(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        id: InvitacionId,
    ) -> impl Future<Output = Result<InvitacionVista, ErrorInvitaciones>> + Send;
    /// Anula (`POST …/invitaciones/{id}/anular`): la deja anulada, sin borrarla.
    fn anular(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        id: InvitacionId,
    ) -> impl Future<Output = Result<InvitacionVista, ErrorInvitaciones>> + Send;
    /// Acepta (`POST /v1/invitaciones/aceptar`): `correo_verificado` es el de la sesión de Keycloak (`None` si no lo
    /// verificó). Cualquier razón por la que no sirve da el MISMO error, sin revelar cuál.
    fn aceptar(
        &self,
        correo_verificado: Option<&str>,
        token: &str,
    ) -> impl Future<Output = Result<AceptadaVista, ErrorInvitaciones>> + Send;
}

/// Lo que solo lee de las invitaciones, en nombre de un [`Actor`].
pub trait ConsultasInvitaciones: Send + Sync {
    /// Las pendientes y vencidas de la empresa (`GET …/invitaciones`).
    fn pendientes(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
    ) -> impl Future<Output = Result<Vec<InvitacionVista>, ErrorInvitaciones>> + Send;
}
