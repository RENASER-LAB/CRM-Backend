//! Los comandos de usuarios: validan con el dominio y guardan por el puerto de escritura. Toda escritura exige que la
//! empresa exista y esté activa.

use super::acceso::estado_empresa;
use super::error::ErrorUsuarios;
use crate::ports::inbound::{AgregarPersona, CambiarRol, ComandosUsuarios};
use crate::ports::outbound::{
    ConsultaEmpresa, ErrorGuardar, EstadoEmpresa, GuardarMiembro, GuardarRolesBase,
};
use crate::vista::{MiembroVista, RolVista};
use kernel::{Acceso, Actor, Autor, EmpresaId, ErrorAlmacen, UsuarioId};
use usuarios_api::AsegurarRolesBase;
use usuarios_domain::{EstadoMembresia, Miembro, NuevoMiembro};

impl From<ErrorGuardar> for ErrorUsuarios {
    /// Pasa el error del almacén a uno del caso de uso.
    fn from(e: ErrorGuardar) -> Self {
        match e {
            ErrorGuardar::YaEsMiembro => Self::YaEsMiembro,
            ErrorGuardar::RolNoExiste => Self::RolNoExiste,
            ErrorGuardar::NoExiste => Self::NoExiste,
            ErrorGuardar::ConflictoVersion => Self::ConflictoVersion,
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

    /// Para cambiar personas: el actor las maneja ([`Actor::manejar_personas`]) y la empresa está activa. Otro miembro
    /// recibe «sin permiso»; quien no la ve, «no existe».
    async fn para_manejar(&self, actor: &Actor, empresa: EmpresaId) -> Result<(), ErrorUsuarios> {
        let estado = estado_empresa(&self.empresas, empresa).await?;
        match actor
            .manejar_personas(empresa, estado == EstadoEmpresa::Activa)
            .registrar(actor, Some(empresa))
        {
            Acceso::Oculto => Err(ErrorUsuarios::EmpresaNoExiste),
            Acceso::SinPermiso => Err(ErrorUsuarios::SinPermiso),
            Acceso::Permitido if estado == EstadoEmpresa::Suspendida => Err(ErrorUsuarios::EmpresaSuspendida),
            Acceso::Permitido => Ok(()),
        }
    }

    /// Lleva la membresía al estado pedido con [`GuardarMiembro::cambiar_estado`], que ya es idempotente: si está en ese
    /// estado, la devuelve sin tocarla ni subir la versión. Por eso no se lee antes (una lectura de más).
    async fn llevar_a(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        usuario: UsuarioId,
        objetivo: EstadoMembresia,
    ) -> Result<MiembroVista, ErrorUsuarios> {
        self.para_manejar(actor, empresa).await?;
        let m = self
            .almacen
            .cambiar_estado(&Autor::equipo(actor), empresa, usuario, objetivo)
            .await?;
        Ok(MiembroVista::from(&m))
    }
}

impl<A, E> ComandosUsuarios for ServicioComandosUsuarios<A, E>
where
    A: GuardarMiembro,
    E: ConsultaEmpresa,
{
    /// Primero el permiso ([`Self::para_manejar`]), después los datos ([`NuevoMiembro::validar`]) y al final
    /// [`GuardarMiembro::agregar`]: a quien no tiene permiso no se le dice nada de los datos.
    async fn agregar(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        d: AgregarPersona,
    ) -> Result<MiembroVista, ErrorUsuarios> {
        self.para_manejar(actor, empresa).await?;
        let nuevo = NuevoMiembro::validar(&d.correo, &d.nombre)?;
        Ok(MiembroVista::from(
            &self
                .almacen
                .agregar(&Autor::equipo(actor), empresa, &nuevo, d.rol_id)
                .await?,
        ))
    }

    /// Cambia el rol con [`GuardarMiembro::cambiar_rol`], que exige la versión; antes, [`Self::para_manejar`].
    async fn cambiar_rol(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        usuario: UsuarioId,
        d: CambiarRol,
    ) -> Result<MiembroVista, ErrorUsuarios> {
        self.para_manejar(actor, empresa).await?;
        let m = self
            .almacen
            .cambiar_rol(&Autor::equipo(actor), empresa, usuario, d.rol_id, d.version)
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
