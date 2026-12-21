//! Consulta al módulo de usuarios por su API pública (`usuarios-api`): qué marcas ve una persona (spec 019 y 028).

use conversaciones_application::ports::outbound::LeerMarcasVisibles;
use kernel::{EmpresaId, ErrorAlmacen, MarcasVisibles, UsuarioId};
use std::sync::Arc;
use usuarios_api::ConsultaPersonas;

/// Implementa [`LeerMarcasVisibles`] con cualquier [`ConsultaPersonas`]; `apps/api` le pasa el servicio de consultas de usuarios
/// armado con las marcas de la empresa (`personas_con_marcas`): con el servicio por defecto, quien tiene marcas asignadas no vería
/// ninguna (se niega por defecto).
pub struct MarcasVisiblesPorApi<C>(pub Arc<C>);

impl<C: ConsultaPersonas> LeerMarcasVisibles for MarcasVisiblesPorApi<C> {
    /// Pregunta [`ConsultaPersonas::marcas_visibles`]: ya trae la regla (Administrador y Gerencia ven todas; quien no tiene marcas
    /// asignadas también; el resto, solo las suyas y activas).
    async fn marcas_visibles(
        &self,
        empresa: EmpresaId,
        usuario: UsuarioId,
    ) -> Result<MarcasVisibles, ErrorAlmacen> {
        self.0.marcas_visibles(empresa, usuario).await
    }

    /// Pregunta [`ConsultaPersonas::marcas_visibles_de`]: una sola lectura para todas las personas, con la misma regla.
    async fn marcas_visibles_de(
        &self,
        empresa: EmpresaId,
        usuarios: &[UsuarioId],
    ) -> Result<Vec<(UsuarioId, MarcasVisibles)>, ErrorAlmacen> {
        self.0.marcas_visibles_de(empresa, usuarios).await
    }
}
