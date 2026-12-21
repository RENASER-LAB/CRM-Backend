//! Las consultas de usuarios: comprueban el permiso del actor y leen vistas por los puertos de lectura. Leer se puede
//! si el actor tiene el permiso de ver lo que pide. No usan puertos ni tipos de escritura (lo vigila `architecture-tests`).

use super::acceso::estado_empresa;
use super::error::ErrorUsuarios;
use crate::ports::inbound::{ConsultasUsuarios, FiltroMiembros};
use crate::ports::outbound::{
    ConsultaEmpresa, ConsultaMarcasDeEmpresa, EstadoEmpresa, LeerMarcasDePersona, LeerMiembros,
    LeerPermisosRol, LeerRoles, PersonasGlobales, SinMarcasActivas,
};
use crate::vista::{MiembroVista, PermisoVista, PermisosRolVista, RolVista};
use kernel::{
    Acceso, Actor, EmpresaId, ErrorAlmacen, MarcaId, MarcasVisibles, Membresia, Pagina, Permiso, RolId,
    UsuarioId,
};
use std::collections::HashMap;
use usuarios_api::{ConsultaPersonas, Destinatario, PersonaConPermiso, RolesDeEmpresa};
use usuarios_domain::{EstadoMembresia, marcas_visibles};

/// Las consultas, genéricas sobre el almacén de lectura, la consulta a empresas y la consulta a sus marcas (DIP). Esta última
/// solo la usa [`ConsultaPersonas::marcas_visibles`] (spec 019): sin darle una con [`Self::con_marcas`], ninguna marca está
/// activa y quien tiene marcas asignadas no ve ninguna.
pub struct ServicioConsultasUsuarios<L, E, M = SinMarcasActivas> {
    lectura: L,
    empresas: E,
    marcas: M,
}

impl<L, E> ServicioConsultasUsuarios<L, E> {
    /// Arma las consultas con su almacén y la consulta a empresas, sin marcas activas ([`SinMarcasActivas`]).
    pub fn nuevo(lectura: L, empresas: E) -> Self {
        Self {
            lectura,
            empresas,
            marcas: SinMarcasActivas,
        }
    }
}

impl<L, E, M> ServicioConsultasUsuarios<L, E, M> {
    /// Le da la consulta a las marcas de la empresa, para que las archivadas no cuenten como visibles.
    pub fn con_marcas<N>(self, marcas: N) -> ServicioConsultasUsuarios<L, E, N> {
        ServicioConsultasUsuarios {
            lectura: self.lectura,
            empresas: self.empresas,
            marcas,
        }
    }
}

impl<L, E, M> ServicioConsultasUsuarios<L, E, M>
where
    E: ConsultaEmpresa,
{
    /// Para leer: la empresa existe y el actor tiene el `permiso` ([`Actor::puede`]). A quien no la ve, como si no
    /// existiera; a un miembro sin el permiso, «sin permiso». Cada negación queda en las trazas con
    /// [`Acceso::registrar`]. Es una sola lectura (el estado de la empresa, por su API) y ninguna escritura.
    async fn para_leer(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        permiso: Permiso,
    ) -> Result<(), ErrorUsuarios> {
        let activa = estado_empresa(&self.empresas, empresa).await? == EstadoEmpresa::Activa;
        match actor
            .puede(empresa, permiso, activa)
            .registrar(actor, Some(empresa))
        {
            Acceso::Permitido => Ok(()),
            Acceso::SinPermiso => Err(ErrorUsuarios::SinPermiso),
            Acceso::Oculto => Err(ErrorUsuarios::EmpresaNoExiste),
        }
    }
}

impl<L, E, M> ConsultasUsuarios for ServicioConsultasUsuarios<L, E, M>
where
    L: LeerRoles + LeerMiembros + LeerPermisosRol + LeerMarcasDePersona,
    E: ConsultaEmpresa,
    M: Send + Sync,
{
    /// Los roles de la empresa, si el actor tiene `roles:ver` ([`Self::para_leer`]). Es el único caso de uso que pide los roles
    /// base: con [`LeerRoles::roles_de`] se crean si faltan. Los demás no los necesitan, porque nadie puede nombrar
    /// un rol que no ha visto aquí y una persona solo está en la empresa con un rol.
    async fn roles(&self, actor: &Actor, empresa: EmpresaId) -> Result<Vec<RolVista>, ErrorUsuarios> {
        self.para_leer(actor, empresa, Permiso::RolesVer).await?;
        Ok(self.lectura.roles_de(empresa).await?)
    }

    /// Una página con [`LeerMiembros::listar_miembros`] y su cursor, si el actor tiene `personas:ver`.
    async fn listar(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        f: FiltroMiembros,
    ) -> Result<Pagina<MiembroVista, UsuarioId>, ErrorUsuarios> {
        self.para_leer(actor, empresa, Permiso::PersonasVer).await?;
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

    /// Una persona de la empresa con [`LeerMiembros::miembro`], si el actor tiene `personas:ver`.
    async fn ver(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        usuario: UsuarioId,
    ) -> Result<MiembroVista, ErrorUsuarios> {
        self.para_leer(actor, empresa, Permiso::PersonasVer).await?;
        self.lectura
            .miembro(empresa, usuario)
            .await?
            .ok_or(ErrorUsuarios::NoExiste)
    }

    /// El rol con sus permisos con [`LeerPermisosRol::permisos_de_rol`], si el actor tiene `roles:ver`. Un rol que no es
    /// de la empresa no existe (404).
    async fn permisos_de_rol(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        rol: RolId,
    ) -> Result<PermisosRolVista, ErrorUsuarios> {
        self.para_leer(actor, empresa, Permiso::RolesVer).await?;
        self.lectura
            .permisos_de_rol(empresa, rol)
            .await?
            .ok_or(ErrorUsuarios::RolNoEncontrado)
    }

    /// Las marcas asignadas a la persona con [`LeerMarcasDePersona::marcas_de`], si el actor tiene `marcas:manejar`
    /// ([`Self::para_leer`]). Quien no es de la empresa no existe (404).
    async fn ver_marcas(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        usuario: UsuarioId,
    ) -> Result<Vec<MarcaId>, ErrorUsuarios> {
        self.para_leer(actor, empresa, Permiso::MarcasManejar).await?;
        self.lectura
            .marcas_de(empresa, usuario)
            .await?
            .map(|p| p.marcas)
            .ok_or(ErrorUsuarios::NoExiste)
    }

    /// Todos los permisos de `kernel::Permiso::TODOS`, sin tocar la base: el catálogo es global y fijo.
    fn catalogo_de_permisos(&self) -> Vec<PermisoVista> {
        Permiso::TODOS.iter().copied().map(PermisoVista::from).collect()
    }
}

impl<L, E, M> ConsultaPersonas for ServicioConsultasUsuarios<L, E, M>
where
    L: PersonasGlobales + LeerMarcasDePersona,
    E: ConsultaEmpresa,
    M: ConsultaMarcasDeEmpresa,
{
    /// La persona de ese correo, con [`PersonasGlobales::persona_por_correo`].
    async fn por_correo(&self, correo: &str) -> Result<Option<UsuarioId>, ErrorAlmacen> {
        self.lectura.persona_por_correo(correo).await
    }

    /// Sus membresías en todas sus empresas, con [`PersonasGlobales::membresias_de`].
    async fn membresias(&self, usuario: UsuarioId) -> Result<Vec<Membresia>, ErrorAlmacen> {
        self.lectura.membresias_de(usuario).await
    }

    /// Las personas de la empresa con ese permiso, con [`PersonasGlobales::personas_con_permiso`].
    async fn con_permiso(
        &self,
        empresa: EmpresaId,
        permiso: Permiso,
    ) -> Result<Vec<PersonaConPermiso>, ErrorAlmacen> {
        self.lectura.personas_con_permiso(empresa, permiso).await
    }

    /// Las personas activas con ese rol, con [`PersonasGlobales::activos_con_rol`].
    async fn miembros_con_rol(
        &self,
        empresa: EmpresaId,
        rol: &str,
    ) -> Result<Vec<Destinatario>, ErrorAlmacen> {
        self.lectura.activos_con_rol(empresa, rol).await
    }

    /// Las marcas que ve la persona: es [`Self::marcas_visibles_de`] con ella sola, así que lee igual que el lote (una lectura
    /// de la base y, si tiene marcas asignadas, la de las marcas activas). Quien no es de la empresa no ve ninguna: se niega por
    /// defecto.
    async fn marcas_visibles(
        &self,
        empresa: EmpresaId,
        usuario: UsuarioId,
    ) -> Result<MarcasVisibles, ErrorAlmacen> {
        let vistas = self.marcas_visibles_de(empresa, &[usuario]).await?;
        Ok(vistas
            .into_iter()
            .next()
            .map_or_else(|| MarcasVisibles::Solo(Vec::new()), |(_, marcas)| marcas))
    }

    /// Las marcas que ve cada persona de la lista: una sola lectura con [`LeerMarcasDePersona::marcas_de_varias`] (su rol y sus
    /// marcas asignadas) y cada una pasa por la regla del dominio ([`marcas_visibles`]). A quien sale «solo estas» se le dejan las
    /// que siguen activas, con UNA sola llamada a [`ConsultaMarcasDeEmpresa::activas`] para todas y solo si alguna la necesita: una
    /// marca archivada se ignora y, si todas lo están, no ve ninguna hasta que le asignen otra (spec 019, «Aclarado» 6). Quien no
    /// es de la empresa no ve ninguna: se niega por defecto. Sin personas no lee nada.
    async fn marcas_visibles_de(
        &self,
        empresa: EmpresaId,
        usuarios: &[UsuarioId],
    ) -> Result<Vec<(UsuarioId, MarcasVisibles)>, ErrorAlmacen> {
        if usuarios.is_empty() {
            return Ok(Vec::new());
        }
        let leidas: HashMap<UsuarioId, MarcasVisibles> = self
            .lectura
            .marcas_de_varias(empresa, usuarios)
            .await?
            .into_iter()
            .map(|(usuario, p)| (usuario, marcas_visibles(&p.rol, p.marcas)))
            .collect();
        let activas: Option<Vec<MarcaId>> = if leidas.values().any(|v| matches!(v, MarcasVisibles::Solo(_))) {
            Some(self.marcas.activas(empresa).await?)
        } else {
            None
        };
        Ok(usuarios
            .iter()
            .map(|usuario| {
                let vistas = match (leidas.get(usuario), &activas) {
                    (None, _) => MarcasVisibles::Solo(Vec::new()),
                    (Some(MarcasVisibles::Solo(asignadas)), Some(activas)) => MarcasVisibles::Solo(
                        asignadas
                            .iter()
                            .filter(|m| activas.contains(m))
                            .copied()
                            .collect(),
                    ),
                    (Some(otras), _) => otras.clone(),
                };
                (*usuario, vistas)
            })
            .collect())
    }
}

impl<L, E, M> RolesDeEmpresa for ServicioConsultasUsuarios<L, E, M>
where
    L: LeerRoles + LeerMiembros,
    E: Send + Sync,
    M: Send + Sync,
{
    /// Los ids de los roles de la empresa, con [`LeerRoles::roles_de`]. Lo usa `ia` para aceptar solo roles de la misma
    /// empresa en un documento (025-R5).
    async fn ids_de_roles(&self, empresa: EmpresaId) -> Result<Vec<RolId>, ErrorAlmacen> {
        Ok(self
            .lectura
            .roles_de(empresa)
            .await?
            .into_iter()
            .map(|r| r.id)
            .collect())
    }

    /// El rol de la persona con [`LeerMiembros::miembro`], solo si su membresía está activa. Lo usa `ia` para saber qué
    /// documentos se le pueden entregar al agente que trabaja en su nombre (025-R6).
    async fn rol_activo(
        &self,
        empresa: EmpresaId,
        usuario: UsuarioId,
    ) -> Result<Option<RolId>, ErrorAlmacen> {
        let miembro = self.lectura.miembro(empresa, usuario).await?;
        Ok(miembro
            .filter(|m| m.estado == EstadoMembresia::Activa.como_texto())
            .map(|m| m.rol.id))
    }
}
