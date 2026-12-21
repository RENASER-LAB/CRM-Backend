//! Lo que comparten los lados para decidir el acceso: el estado de la empresa, que viene de la API del módulo de empresas, y las
//! marcas que ve el actor (spec 028).

use super::error::ErrorChats;
use crate::ports::outbound::{ConsultaEmpresa, EstadoEmpresa, LeerMarcasVisibles};
use kernel::{Actor, EmpresaId, MarcasVisibles};

/// El estado de la empresa, que tiene que existir (si no, 404). Solo lee, con [`ConsultaEmpresa::estado`]. La usan
/// `para_leer` (consultas), `exigir` (comandos del equipo) y `empresa_activa` (la recepción).
pub(super) async fn estado_empresa(
    empresas: &impl ConsultaEmpresa,
    empresa: EmpresaId,
) -> Result<EstadoEmpresa, ErrorChats> {
    empresas.estado(empresa).await?.ok_or(ErrorChats::EmpresaNoExiste)
}

/// Las marcas que ve el actor en la empresa: lo que ya dice [`MarcasVisibles::de_actor`] (el admin-plataforma ve todas; quien no
/// tiene persona, ninguna) o, para una persona, lo que responde [`LeerMarcasVisibles::marcas_visibles`] (todas, o solo las que le
/// asignaron y siguen activas). Se llama después de comprobar el permiso: no decide si puede ver chats, solo de qué marcas. La
/// usan las consultas (que pasan el filtro al SQL) y los comandos (que comparan la marca del chat con `permite`).
pub(super) async fn marcas_del_actor(
    visibles: &impl LeerMarcasVisibles,
    actor: &Actor,
    empresa: EmpresaId,
) -> Result<MarcasVisibles, ErrorChats> {
    match MarcasVisibles::de_actor(actor, empresa) {
        Ok(marcas) => Ok(marcas),
        Err(usuario) => Ok(visibles.marcas_visibles(empresa, usuario).await?),
    }
}
