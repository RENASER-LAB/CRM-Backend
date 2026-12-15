//! Los casos de uso de usuarios. Toda escritura exige que la empresa exista y esté activa; leer se puede siempre.

use crate::ports::inbound::{AgregarPersona, CambiarRol, CasosUsuarios, FiltroMiembros};
use crate::ports::outbound::{
    BuscarMiembros, ConsultaEmpresa, ErrorGuardar, EstadoEmpresa, GuardarMiembro, RolesEmpresa,
};
use crate::vista::{MiembroVista, RolVista};
use kernel::{EmpresaId, ErrorAlmacen, Pagina, UsuarioId};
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

    /// Para leer: la empresa tiene que existir (si no, 404) y sus roles base quedan creados.
    async fn empresa_existente(&self, empresa: EmpresaId) -> Result<EstadoEmpresa, ErrorUsuarios> {
        let estado = self
            .empresas
            .estado(empresa)
            .await?
            .ok_or(ErrorUsuarios::EmpresaNoExiste)?;
        self.almacen.asegurar_base(empresa).await?;
        Ok(estado)
    }

    /// Para escribir: además de existir, la empresa tiene que estar activa.
    async fn empresa_activa(&self, empresa: EmpresaId) -> Result<(), ErrorUsuarios> {
        match self.empresa_existente(empresa).await? {
            EstadoEmpresa::Activa => Ok(()),
            EstadoEmpresa::Suspendida => Err(ErrorUsuarios::EmpresaSuspendida),
        }
    }

    /// Lleva la membresía al estado pedido. Si ya está ahí, la devuelve sin tocarla.
    async fn llevar_a(
        &self,
        empresa: EmpresaId,
        usuario: UsuarioId,
        objetivo: EstadoMembresia,
    ) -> Result<MiembroVista, ErrorUsuarios> {
        self.empresa_activa(empresa).await?;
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
    /// Los roles de la empresa; los 5 base nacen aquí si faltan ([`RolesEmpresa::asegurar_base`]).
    async fn roles(&self, empresa: EmpresaId) -> Result<Vec<RolVista>, ErrorUsuarios> {
        self.empresa_existente(empresa).await?;
        Ok(self
            .almacen
            .listar_roles(empresa)
            .await?
            .iter()
            .map(RolVista::from)
            .collect())
    }

    /// Valida con [`NuevoMiembro::validar`], exige empresa activa y suma con [`GuardarMiembro::agregar`].
    async fn agregar(&self, empresa: EmpresaId, d: AgregarPersona) -> Result<MiembroVista, ErrorUsuarios> {
        let nuevo = NuevoMiembro::validar(&d.correo, &d.nombre)?;
        self.empresa_activa(empresa).await?;
        Ok(MiembroVista::from(
            &self.almacen.agregar(empresa, &nuevo, d.rol_id).await?,
        ))
    }

    /// Una página con [`BuscarMiembros::listar_miembros`] y su cursor.
    async fn listar(
        &self,
        empresa: EmpresaId,
        f: FiltroMiembros,
    ) -> Result<Pagina<MiembroVista, UsuarioId>, ErrorUsuarios> {
        let estado = f
            .estado
            .as_deref()
            .map(EstadoMembresia::desde_texto)
            .transpose()?;
        self.empresa_existente(empresa).await?;
        let filas = self
            .almacen
            .listar_miembros(empresa, estado, f.rol_id, f.despues, f.limite)
            .await?;
        let vistas = filas.iter().map(MiembroVista::from).collect();
        Ok(Pagina::desde_filas(vistas, f.limite, |v: &MiembroVista| {
            v.usuario_id
        }))
    }

    /// Una persona de la empresa con [`BuscarMiembros::miembro`].
    async fn ver(&self, empresa: EmpresaId, usuario: UsuarioId) -> Result<MiembroVista, ErrorUsuarios> {
        self.empresa_existente(empresa).await?;
        let m = self
            .almacen
            .miembro(empresa, usuario)
            .await?
            .ok_or(ErrorUsuarios::NoExiste)?;
        Ok(MiembroVista::from(&m))
    }

    /// Cambia el rol con [`GuardarMiembro::cambiar_rol`], que exige la versión.
    async fn cambiar_rol(
        &self,
        empresa: EmpresaId,
        usuario: UsuarioId,
        d: CambiarRol,
    ) -> Result<MiembroVista, ErrorUsuarios> {
        self.empresa_activa(empresa).await?;
        let m = self
            .almacen
            .cambiar_rol(empresa, usuario, d.rol_id, d.version)
            .await?;
        Ok(MiembroVista::from(&m))
    }

    /// Suspende la membresía con [`Self::llevar_a`]; no borra nada.
    async fn suspender(&self, empresa: EmpresaId, usuario: UsuarioId) -> Result<MiembroVista, ErrorUsuarios> {
        self.llevar_a(empresa, usuario, EstadoMembresia::Suspendida).await
    }

    /// Reactiva la membresía con [`Self::llevar_a`].
    async fn activar(&self, empresa: EmpresaId, usuario: UsuarioId) -> Result<MiembroVista, ErrorUsuarios> {
        self.llevar_a(empresa, usuario, EstadoMembresia::Activa).await
    }
}
