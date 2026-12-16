//! Consulta al módulo de usuarios por su API pública (`usuarios-api`): ¿es esa persona del equipo que atiende chats?

use conversaciones_application::ports::outbound::ConsultaAsesores;
use kernel::{EmpresaId, ErrorAlmacen, Permiso, UsuarioId};
use std::sync::Arc;
use usuarios_api::ConsultaPersonas;

/// Implementa [`ConsultaAsesores`] con cualquier [`ConsultaPersonas`]; `apps/api` le pasa el servicio de consultas de usuarios.
pub struct AsesoresPorApi<C>(pub Arc<C>);

impl<C: ConsultaPersonas> ConsultaAsesores for AsesoresPorApi<C> {
    /// Pide a la API de usuarios las personas activas de la empresa cuyo rol tiene `chats:atender`
    /// ([`ConsultaPersonas::con_permiso`]); `usuarios-api` pone el tope y el orden.
    async fn asesores(&self, empresa: EmpresaId) -> Result<Vec<(UsuarioId, String)>, ErrorAlmacen> {
        let personas = self.0.con_permiso(empresa, Permiso::ChatsAtender).await?;
        Ok(personas.into_iter().map(|p| (p.id, p.nombre)).collect())
    }

    /// Pide las membresías de la persona con [`ConsultaPersonas::membresias`] (ninguna si está bloqueada) y mira si tiene una
    /// activa en la empresa con el permiso `chats:atender`.
    async fn es_asesor(&self, empresa: EmpresaId, persona: UsuarioId) -> Result<bool, ErrorAlmacen> {
        let membresias = self.0.membresias(persona).await?;
        Ok(membresias
            .iter()
            .any(|m| m.empresa == empresa && m.activa && m.permisos.contains(&Permiso::ChatsAtender)))
    }
}
