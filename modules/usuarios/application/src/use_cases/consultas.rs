//! Las consultas de usuarios: comprueban el permiso del actor y leen vistas por los puertos de lectura. Leer se puede
//! siempre que el actor vea la empresa. No usan puertos ni tipos de escritura (lo vigila `architecture-tests`).

use super::acceso::estado_empresa;
use super::error::ErrorUsuarios;
use crate::ports::inbound::{ConsultasUsuarios, FiltroMiembros};
use crate::ports::outbound::{ConsultaEmpresa, EstadoEmpresa, LeerMiembros, LeerRoles, PersonasGlobales};
use crate::vista::{MiembroVista, RolVista};
use kernel::{Acceso, Actor, EmpresaId, ErrorAlmacen, Membresia, Pagina, UsuarioId};
use usuarios_api::ConsultaPersonas;
use usuarios_domain::EstadoMembresia;

/// Las consultas, genéricas sobre el almacén de lectura y la consulta a empresas (DIP).
pub struct ServicioConsultasUsuarios<L, E> {
    lectura: L,
    empresas: E,
}

impl<L, E> ServicioConsultasUsuarios<L, E>
where
    E: ConsultaEmpresa,
{
    pub fn nuevo(lectura: L, empresas: E) -> Self {
        Self { lectura, empresas }
    }

    /// Para leer: la empresa existe y el actor la puede ver ([`Actor::ver_empresa`]); a quien no la ve, como si no
    /// existiera. Es una sola lectura (el estado de la empresa, por su API) y ninguna escritura.
    async fn para_leer(&self, actor: &Actor, empresa: EmpresaId) -> Result<(), ErrorUsuarios> {
        let activa = estado_empresa(&self.empresas, empresa).await? == EstadoEmpresa::Activa;
        match actor.ver_empresa(empresa, activa).registrar(actor, Some(empresa)) {
            Acceso::Permitido => Ok(()),
            _ => Err(ErrorUsuarios::EmpresaNoExiste),
        }
    }
}

impl<L, E> ConsultasUsuarios for ServicioConsultasUsuarios<L, E>
where
    L: LeerRoles + LeerMiembros,
    E: ConsultaEmpresa,
{
    /// Los roles de la empresa, si el actor la ve ([`Self::para_leer`]). Es el único caso de uso que pide los roles
    /// base: con [`LeerRoles::roles_de`] se crean si faltan. Los demás no los necesitan, porque nadie puede nombrar
    /// un rol que no ha visto aquí y una persona solo está en la empresa con un rol.
    async fn roles(&self, actor: &Actor, empresa: EmpresaId) -> Result<Vec<RolVista>, ErrorUsuarios> {
        self.para_leer(actor, empresa).await?;
        Ok(self.lectura.roles_de(empresa).await?)
    }

    /// Una página con [`LeerMiembros::listar_miembros`] y su cursor, si el actor ve la empresa.
    async fn listar(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        f: FiltroMiembros,
    ) -> Result<Pagina<MiembroVista, UsuarioId>, ErrorUsuarios> {
        self.para_leer(actor, empresa).await?;
        let estado = f
            .estado
            .as_deref()
            .map(EstadoMembresia::desde_texto)
            .transpose()?;
        let vistas = self
            .lectura
            .listar_miembros(empresa, estado, f.rol_id, f.despues, f.limite)
            .await?;
        Ok(Pagina::desde_filas(vistas, f.limite, |v: &MiembroVista| {
            v.usuario_id
        }))
    }

    /// Una persona de la empresa con [`LeerMiembros::miembro`], si el actor ve la empresa.
    async fn ver(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        usuario: UsuarioId,
    ) -> Result<MiembroVista, ErrorUsuarios> {
        self.para_leer(actor, empresa).await?;
        self.lectura
            .miembro(empresa, usuario)
            .await?
            .ok_or(ErrorUsuarios::NoExiste)
    }
}

impl<L, E> ConsultaPersonas for ServicioConsultasUsuarios<L, E>
where
    L: PersonasGlobales,
    E: ConsultaEmpresa,
{
    /// La persona de ese correo, con [`PersonasGlobales::persona_por_correo`].
    async fn por_correo(&self, correo: &str) -> Result<Option<UsuarioId>, ErrorAlmacen> {
        self.lectura.persona_por_correo(correo).await
    }

    /// Sus membresías en todas sus empresas, con [`PersonasGlobales::membresias_de`].
    async fn membresias(&self, usuario: UsuarioId) -> Result<Vec<Membresia>, ErrorAlmacen> {
        self.lectura.membresias_de(usuario).await
    }
}
