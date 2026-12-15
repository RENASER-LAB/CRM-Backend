//! Lo que comparten los dos lados para decidir el acceso: el estado de la empresa, que viene de la API del módulo de
//! empresas.

use super::error::ErrorUsuarios;
use crate::ports::outbound::{ConsultaEmpresa, EstadoEmpresa};
use kernel::EmpresaId;

/// El estado de la empresa, que tiene que existir (si no, 404). Solo lee, con [`ConsultaEmpresa::estado`]. La usan
/// `para_leer` (consultas) y `para_manejar` (comandos).
pub(super) async fn estado_empresa(
    empresas: &impl ConsultaEmpresa,
    empresa: EmpresaId,
) -> Result<EstadoEmpresa, ErrorUsuarios> {
    empresas
        .estado(empresa)
        .await?
        .ok_or(ErrorUsuarios::EmpresaNoExiste)
}
