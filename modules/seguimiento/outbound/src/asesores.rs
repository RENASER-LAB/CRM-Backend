//! Consulta al módulo de usuarios por su API pública (`usuarios-api`), nunca por sus tablas (ARCH-04): ¿esa persona trabaja hoy en
//! la empresa?

use kernel::{EmpresaId, ErrorAlmacen, Permiso, UsuarioId};
use seguimiento_application::ports::outbound::{ConsultaAsesores, ConsultaEquipo, MiembroDelEquipo};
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

impl<C: ConsultaPersonas> ConsultaEquipo for AsesoresPorApi<C> {
    /// Pide a usuarios, con [`ConsultaPersonas::con_permiso`], las personas activas con `seguimiento:manejar` (ya con su nombre
    /// en esa empresa).
    async fn que_manejan(&self, empresa: EmpresaId) -> Result<Vec<MiembroDelEquipo>, ErrorAlmacen> {
        let personas = self.0.con_permiso(empresa, Permiso::SeguimientoManejar).await?;
        Ok(personas
            .into_iter()
            .map(|p| MiembroDelEquipo {
                id: p.id,
                nombre: p.nombre,
            })
            .collect())
    }
}
