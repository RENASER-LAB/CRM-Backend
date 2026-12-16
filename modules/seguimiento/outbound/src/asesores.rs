//! Consulta al módulo de usuarios por su API pública (`usuarios-api`), nunca por sus tablas (ARCH-04): ¿esa persona trabaja hoy en
//! la empresa?

use kernel::{EmpresaId, ErrorAlmacen, UsuarioId};
use seguimiento_application::ports::outbound::ConsultaAsesores;
use std::sync::Arc;
use usuarios_api::ConsultaPersonas;

/// Implementa el puerto de seguimiento con cualquier [`ConsultaPersonas`]; `apps/api` le pasa el servicio de consultas de usuarios.
pub struct AsesoresPorApi<C>(pub Arc<C>);

impl<C: ConsultaPersonas> ConsultaAsesores for AsesoresPorApi<C> {
    /// Pide las membresías de la persona con [`ConsultaPersonas::membresias`] y mira si alguna es de esa empresa y está activa
    /// (una persona bloqueada no trae ninguna).
    async fn esta_activo(&self, empresa: EmpresaId, persona: UsuarioId) -> Result<bool, ErrorAlmacen> {
        let membresias = self.0.membresias(persona).await?;
        Ok(membresias.iter().any(|m| m.empresa == empresa && m.activa))
    }
}
