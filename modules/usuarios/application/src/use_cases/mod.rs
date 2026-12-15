//! Los casos de uso de usuarios. Toda escritura exige que la empresa exista y esté activa; leer se puede siempre.

use crate::ports::inbound::{AgregarPersona, CambiarRol, CasosUsuarios, FiltroMiembros};
use crate::ports::outbound::{
    BuscarMiembros, ConsultaEmpresa, ErrorGuardar, EstadoEmpresa, GuardarMiembro, PersonasGlobales,
    RolesEmpresa,
};
use crate::vista::{MiembroVista, RolVista};
use kernel::{Acceso, Actor, EmpresaId, ErrorAlmacen, Membresia, Pagina, UsuarioId};
use usuarios_api::ConsultaPersonas;
use usuarios_domain::{ErrorDato, EstadoMembresia, NuevoMiembro};

/// Por qué falló un caso de uso de usuarios.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ErrorUsuarios {
    #[error(transparent)]
    DatoInvalido(#[from] ErrorDato),
    #[error("la empresa no existe")]
    EmpresaNoExiste,
    #[error("la empresa está suspendida")]
    EmpresaSuspendida,
    #[error("la persona no está en la empresa")]
    NoExiste,
    #[error("la persona ya está en la empresa")]
    YaEsMiembro,
    #[error("el rol no existe en la empresa")]
    RolNoExiste,
    #[error("la membresía cambió desde que se leyó")]
    ConflictoVersion,
    #[error("el actor no tiene permiso")]
    SinPermiso,
    #[error(transparent)]
    Almacen(#[from] ErrorAlmacen),
}

impl From<ErrorGuardar> for ErrorUsuarios {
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

/// Los casos de uso, genéricos sobre el almacén y la consulta a empresas (DIP).
pub struct ServicioUsuarios<A, E> {
    almacen: A,
    empresas: E,
}

impl<A, E> ServicioUsuarios<A, E>
where
    A: RolesEmpresa + GuardarMiembro + BuscarMiembros,
    E: ConsultaEmpresa,
{
    pub fn nuevo(almacen: A, empresas: E) -> Self {
        Self { almacen, empresas }
    }

    /// Para leer: la empresa existe y el actor la puede ver ([`Actor::ver_empresa`]); a quien no la ve, como si no
    /// existiera. Es una sola lectura (el estado de la empresa, por su API) y ninguna escritura.
    async fn para_leer(&self, actor: &Actor, empresa: EmpresaId) -> Result<(), ErrorUsuarios> {
        let activa = self.estado_empresa(empresa).await? == EstadoEmpresa::Activa;
        match actor.ver_empresa(empresa, activa).registrar(actor, Some(empresa)) {
            Acceso::Permitido => Ok(()),
            _ => Err(ErrorUsuarios::EmpresaNoExiste),
        }
    }

    /// Para cambiar personas: el actor las maneja ([`Actor::manejar_personas`]) y la empresa está activa. Otro miembro
    /// recibe «sin permiso»; quien no la ve, «no existe».
    async fn para_manejar(&self, actor: &Actor, empresa: EmpresaId) -> Result<(), ErrorUsuarios> {
        let estado = self.estado_empresa(empresa).await?;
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

    /// El estado de la empresa, que tiene que existir (si no, 404). Solo lee.
    async fn estado_empresa(&self, empresa: EmpresaId) -> Result<EstadoEmpresa, ErrorUsuarios> {
        self.empresas
            .estado(empresa)
            .await?
            .ok_or(ErrorUsuarios::EmpresaNoExiste)
    }

    /// Lleva la membresía al estado pedido. Si ya está ahí, la devuelve sin tocarla.
    async fn llevar_a(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        usuario: UsuarioId,
        objetivo: EstadoMembresia,
    ) -> Result<MiembroVista, ErrorUsuarios> {
        self.para_manejar(actor, empresa).await?;
        let actual = self
            .almacen
            .miembro(empresa, usuario)
            .await?
            .ok_or(ErrorUsuarios::NoExiste)?;
        match actual.transicion_a(objetivo) {
            None => Ok(MiembroVista::from(&actual)),
            Some(e) => Ok(MiembroVista::from(
                &self.almacen.cambiar_estado(empresa, usuario, e).await?,
            )),
        }
    }
}

impl<A, E> CasosUsuarios for ServicioUsuarios<A, E>
where
    A: RolesEmpresa + GuardarMiembro + BuscarMiembros,
    E: ConsultaEmpresa,
{
    /// Los roles de la empresa, si el actor la ve ([`Self::para_leer`]). Es el único caso de uso que pide los roles
    /// base: con [`RolesEmpresa::roles_de`] se crean si faltan. Los demás no los necesitan, porque nadie puede nombrar
    /// un rol que no ha visto aquí y una persona solo está en la empresa con un rol.
    async fn roles(&self, actor: &Actor, empresa: EmpresaId) -> Result<Vec<RolVista>, ErrorUsuarios> {
        self.para_leer(actor, empresa).await?;
        Ok(self
            .almacen
            .roles_de(empresa)
            .await?
            .iter()
            .map(RolVista::from)
            .collect())
    }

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
            &self.almacen.agregar(empresa, &nuevo, d.rol_id).await?,
        ))
    }

    /// Una página con [`BuscarMiembros::listar_miembros`] y su cursor, si el actor ve la empresa.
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
        let filas = self
            .almacen
            .listar_miembros(empresa, estado, f.rol_id, f.despues, f.limite)
            .await?;
        let vistas = filas.iter().map(MiembroVista::from).collect();
        Ok(Pagina::desde_filas(vistas, f.limite, |v: &MiembroVista| {
            v.usuario_id
        }))
    }

    /// Una persona de la empresa con [`BuscarMiembros::miembro`], si el actor ve la empresa.
    async fn ver(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        usuario: UsuarioId,
    ) -> Result<MiembroVista, ErrorUsuarios> {
        self.para_leer(actor, empresa).await?;
        let m = self
            .almacen
            .miembro(empresa, usuario)
            .await?
            .ok_or(ErrorUsuarios::NoExiste)?;
        Ok(MiembroVista::from(&m))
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
            .cambiar_rol(empresa, usuario, d.rol_id, d.version)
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

impl<A, E> ConsultaPersonas for ServicioUsuarios<A, E>
where
    A: RolesEmpresa + GuardarMiembro + BuscarMiembros + PersonasGlobales,
    E: ConsultaEmpresa,
{
    /// La persona de ese correo, con [`PersonasGlobales::persona_por_correo`].
    async fn por_correo(&self, correo: &str) -> Result<Option<UsuarioId>, ErrorAlmacen> {
        self.almacen.persona_por_correo(correo).await
    }

    /// Sus membresías en todas sus empresas, con [`PersonasGlobales::membresias_de`].
    async fn membresias(&self, usuario: UsuarioId) -> Result<Vec<Membresia>, ErrorAlmacen> {
        self.almacen.membresias_de(usuario).await
    }
}
