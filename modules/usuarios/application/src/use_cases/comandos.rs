//! Los comandos de usuarios: validan con el dominio y guardan por el puerto de escritura. Toda escritura exige que la
//! empresa exista y esté activa.

use super::acceso::exigir_manejar;
use super::error::ErrorUsuarios;
use crate::ports::inbound::{AgregarPersona, CambiarPermisos, CambiarRol, ComandosUsuarios};
use crate::ports::outbound::{
    ConsultaEmpresa, ErrorGuardar, GuardarMiembro, GuardarPermisosRol, GuardarRolesBase,
};
use crate::vista::{MiembroVista, PermisosRolVista, RolVista};
use kernel::{Actor, Autor, EmpresaId, ErrorAlmacen, Permiso, RolId, UsuarioId};
use std::collections::BTreeSet;
use usuarios_api::AsegurarRolesBase;
use usuarios_domain::{
    ErrorDato, EstadoMembresia, Facultad, Miembro, NuevoMiembro, RolConPermisos, actua_sobre_si_mismo,
};

impl From<ErrorGuardar> for ErrorUsuarios {
    /// Pasa el error del almacén a uno del caso de uso.
    fn from(e: ErrorGuardar) -> Self {
        match e {
            ErrorGuardar::YaEsMiembro => Self::YaEsMiembro,
            ErrorGuardar::RolNoExiste => Self::RolNoExiste,
            ErrorGuardar::NoExiste => Self::NoExiste,
            ErrorGuardar::RolNoEncontrado => Self::RolNoEncontrado,
            ErrorGuardar::RolProtegido => Self::RolProtegido,
            ErrorGuardar::SoloAdministrador => Self::SoloAdministrador,
            ErrorGuardar::UltimoAdministrador => Self::UltimoAdministrador,
            ErrorGuardar::ConflictoVersion => Self::ConflictoVersion,
            ErrorGuardar::MarcaNoExiste => Self::DatoInvalido(super::marcas::marca_no_valida()),
            ErrorGuardar::Almacen(a) => Self::Almacen(a),
        }
    }
}

impl From<&Miembro> for MiembroVista {
    /// Copia la entidad a texto plano, con su rol: la respuesta de todo comando.
    fn from(m: &Miembro) -> Self {
        Self {
            usuario_id: m.usuario_id,
            correo: m.correo.como_texto().to_owned(),
            nombre: m.nombre.como_texto().to_owned(),
            rol: RolVista {
                id: m.rol.id,
                nombre: m.rol.nombre.clone(),
                es_sistema: m.rol.es_sistema,
            },
            estado: m.estado.como_texto(),
            version: m.version,
            creado_en: m.creado_en,
        }
    }
}

impl From<&RolConPermisos> for PermisosRolVista {
    /// Copia el rol con sus permisos a una vista: la respuesta del comando de cambiar permisos.
    fn from(r: &RolConPermisos) -> Self {
        Self::nueva(
            RolVista {
                id: r.rol.id,
                nombre: r.rol.nombre.clone(),
                es_sistema: r.rol.es_sistema,
            },
            r.version,
            r.permisos.clone(),
        )
    }
}

/// Convierte los códigos pedidos en permisos del catálogo, sin repetir y en el orden del catálogo. Un código que no está
/// en el catálogo es un dato inválido del campo `permisos` (sin repetir el texto que mandaron).
fn permisos_pedidos(codigos: &[String]) -> Result<Vec<Permiso>, ErrorDato> {
    let permisos: Option<BTreeSet<Permiso>> = codigos.iter().map(|c| Permiso::desde_codigo(c)).collect();
    permisos
        .map(|p| p.into_iter().collect())
        .ok_or_else(|| ErrorDato {
            campo: "permisos",
            motivo: "hay un permiso que no está en el catálogo (GET /v1/permisos)".into(),
        })
}

/// Los comandos, genéricos sobre el almacén de escritura y la consulta a empresas (DIP).
pub struct ServicioComandosUsuarios<A, E> {
    almacen: A,
    empresas: E,
}

impl<A, E> ServicioComandosUsuarios<A, E>
where
    A: GuardarMiembro,
    E: ConsultaEmpresa,
{
    pub fn nuevo(almacen: A, empresas: E) -> Self {
        Self { almacen, empresas }
    }

    /// Para cambiar algo: el actor tiene el `permiso` y la empresa está activa, con [`exigir_manejar`].
    async fn exigir(&self, actor: &Actor, empresa: EmpresaId, permiso: Permiso) -> Result<(), ErrorUsuarios> {
        exigir_manejar(&self.empresas, actor, empresa, permiso).await
    }

    /// Lleva la membresía al estado pedido con [`GuardarMiembro::cambiar_estado`], que ya es idempotente: si está en ese
    /// estado, la devuelve sin tocarla ni subir la versión. Por eso no se lee antes (una lectura de más). Le pasa la
    /// [`Facultad`] del actor: el almacén niega suspender o reactivar a un Administrador a quien no administra.
    async fn llevar_a(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        usuario: UsuarioId,
        objetivo: EstadoMembresia,
    ) -> Result<MiembroVista, ErrorUsuarios> {
        self.exigir(actor, empresa, Permiso::PersonasManejar).await?;
        // Nadie se suspende a sí mismo (013-R15); reactivarse no hace falta pedirlo: quien está suspendido no actúa.
        if objetivo == EstadoMembresia::Suspendida && actua_sobre_si_mismo(actor, usuario) {
            return Err(ErrorUsuarios::SobreSiMismo);
        }
        let m = self
            .almacen
            .cambiar_estado(
                &Autor::equipo(actor),
                empresa,
                usuario,
                objetivo,
                Facultad::de(actor, empresa),
            )
            .await?;
        Ok(MiembroVista::from(&m))
    }
}

impl<A, E> ComandosUsuarios for ServicioComandosUsuarios<A, E>
where
    A: GuardarMiembro + GuardarPermisosRol,
    E: ConsultaEmpresa,
{
    /// Primero el permiso ([`Self::exigir`]), después los datos ([`NuevoMiembro::validar`]) y al final
    /// [`GuardarMiembro::agregar`]: a quien no tiene permiso no se le dice nada de los datos. Le pasa la [`Facultad`] del
    /// actor: el almacén niega el rol de Administrador a quien no administra (issue #45).
    async fn agregar(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        d: AgregarPersona,
    ) -> Result<MiembroVista, ErrorUsuarios> {
        self.exigir(actor, empresa, Permiso::PersonasManejar).await?;
        let nuevo = NuevoMiembro::validar(&d.correo, &d.nombre)?;
        Ok(MiembroVista::from(
            &self
                .almacen
                .agregar(
                    &Autor::equipo(actor),
                    empresa,
                    &nuevo,
                    d.rol_id,
                    Facultad::de(actor, empresa),
                )
                .await?,
        ))
    }

    /// Cambia el rol con [`GuardarMiembro::cambiar_rol`], que exige la versión; antes, [`Self::exigir`] y que no sea sobre
    /// uno mismo ([`actua_sobre_si_mismo`]: nadie se cambia el rol, 013-R15). Le pasa la [`Facultad`] del actor: el almacén
    /// niega dar o quitar el rol de Administrador a quien no administra (issue #45) y que la empresa se quede sin uno.
    async fn cambiar_rol(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        usuario: UsuarioId,
        d: CambiarRol,
    ) -> Result<MiembroVista, ErrorUsuarios> {
        self.exigir(actor, empresa, Permiso::PersonasManejar).await?;
        if actua_sobre_si_mismo(actor, usuario) {
            return Err(ErrorUsuarios::SobreSiMismo);
        }
        let m = self
            .almacen
            .cambiar_rol(
                &Autor::equipo(actor),
                empresa,
                usuario,
                d.rol_id,
                d.version,
                Facultad::de(actor, empresa),
            )
            .await?;
        Ok(MiembroVista::from(&m))
    }

    /// Suspende la membresía con [`Self::llevar_a`]; no borra nada.
    async fn suspender(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        usuario: UsuarioId,
    ) -> Result<MiembroVista, ErrorUsuarios> {
        self.llevar_a(actor, empresa, usuario, EstadoMembresia::Suspendida)
            .await
    }

    /// Reactiva la membresía con [`Self::llevar_a`].
    async fn activar(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        usuario: UsuarioId,
    ) -> Result<MiembroVista, ErrorUsuarios> {
        self.llevar_a(actor, empresa, usuario, EstadoMembresia::Activa)
            .await
    }

    /// Primero el permiso `roles:manejar` ([`Self::exigir`]), después los códigos ([`permisos_pedidos`]) y al final
    /// [`GuardarPermisosRol::reemplazar_permisos`], que exige la versión y rechaza el rol protegido. Un permiso quitado
    /// vale desde el siguiente pedido de quien lo tenía: los permisos se leen de la base en cada pedido.
    async fn cambiar_permisos(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        rol: RolId,
        d: CambiarPermisos,
    ) -> Result<PermisosRolVista, ErrorUsuarios> {
        self.exigir(actor, empresa, Permiso::RolesManejar).await?;
        let permisos = permisos_pedidos(&d.permisos)?;
        let r = self
            .almacen
            .reemplazar_permisos(&Autor::equipo(actor), empresa, rol, &permisos, d.version)
            .await?;
        Ok(PermisosRolVista::from(&r))
    }
}

impl<A, E> AsegurarRolesBase for ServicioComandosUsuarios<A, E>
where
    A: GuardarRolesBase,
    E: ConsultaEmpresa,
{
    /// Lo que otros módulos piden por la API de usuarios: los roles base de una empresa recién creada, con
    /// [`GuardarRolesBase::asegurar_roles_base`], que es idempotente. No comprueba permisos: no hay actor, lo pide
    /// `apps/api` justo después de que admin-plataforma creó la empresa.
    async fn asegurar_roles_base(&self, empresa: EmpresaId) -> Result<(), ErrorAlmacen> {
        self.almacen.asegurar_roles_base(empresa).await
    }
}
