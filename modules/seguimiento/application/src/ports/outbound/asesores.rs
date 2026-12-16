//! Puerto de salida de los comandos hacia el módulo de usuarios, sin depender de él (DIP y ARCH-04): ¿esa persona trabaja hoy en
//! la empresa? Solo se asigna un asesor con la membresía activa (decisión del dueño, 2026-12-16). Lo implementa un adaptador
//! sobre `usuarios-api`.

use kernel::{EmpresaId, ErrorAlmacen, UsuarioId};
use std::future::Future;

/// Preguntar por las personas del equipo a otro módulo.
pub trait ConsultaAsesores: Send + Sync {
    /// ¿La persona tiene una membresía activa en la empresa?
    fn esta_activo(
        &self,
        empresa: EmpresaId,
        persona: UsuarioId,
    ) -> impl Future<Output = Result<bool, ErrorAlmacen>> + Send;
}
