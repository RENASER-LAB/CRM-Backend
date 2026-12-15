//! Los casos de uso de empresas: validan con el dominio y guardan por los puertos de salida.

use crate::ports::inbound::{CasosEmpresas, CrearEmpresa, EditarEmpresa, FiltroEmpresas};
use crate::ports::outbound::{BuscarEmpresas, ErrorGuardar, GuardarEmpresa};
use crate::vista::EmpresaVista;
use empresas_api::{ConsultaEmpresas, EstadoEmpresaPublico};
use empresas_domain::{CambiosEmpresa, ErrorDato, EstadoEmpresa, NuevaEmpresa};
use kernel::{Acceso, Actor, EmpresaId, ErrorAlmacen, Pagina};

/// Por qué falló un caso de uso de empresas. El adaptador HTTP lo traduce a su código.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ErrorEmpresas {
    #[error(transparent)]
    DatoInvalido(#[from] ErrorDato),
    #[error("la empresa no existe")]
    NoExiste,
    #[error("ya hay una empresa con ese slug")]
    SlugRepetido,
    #[error("ya hay una empresa con ese RUC")]
    RucRepetido,
    #[error("la empresa cambió desde que se leyó")]
    ConflictoVersion,
    #[error("el actor no tiene permiso")]
    SinPermiso,
    #[error(transparent)]
    Almacen(#[from] ErrorAlmacen),
}

impl From<ErrorGuardar> for ErrorEmpresas {
    /// Pasa el error del almacén a uno del caso de uso; la zona desconocida es un dato inválido.
    fn from(e: ErrorGuardar) -> Self {
        match e {
            ErrorGuardar::SlugRepetido => Self::SlugRepetido,
            ErrorGuardar::RucRepetido => Self::RucRepetido,
            ErrorGuardar::ZonaHorariaDesconocida => Self::DatoInvalido(ErrorDato {
                campo: "zona_horaria",
                motivo: "esa zona horaria no existe".into(),
            }),
            ErrorGuardar::NoExiste => Self::NoExiste,
            ErrorGuardar::ConflictoVersion => Self::ConflictoVersion,
            ErrorGuardar::Almacen(a) => Self::Almacen(a),
        }
    }
}

/// Los casos de uso, genéricos sobre el almacén (DIP): en producción PostgreSQL; en pruebas, un doble en memoria.
pub struct ServicioEmpresas<A> {
    almacen: A,
}

impl<A: GuardarEmpresa + BuscarEmpresas> ServicioEmpresas<A> {
    pub fn nuevo(almacen: A) -> Self {
        Self { almacen }
    }

    /// Para cambiar una empresa hace falta ser admin-plataforma (FR-013), que puede con cualquiera y por eso no la lee
    /// antes: si no existe, lo dice la base al escribir. A un miembro que la ve se le dice «sin permiso»; a quien no la
    /// ve, «no existe»; para decidirlo sí se lee la empresa.
    async fn para_administrar(&self, actor: &Actor, id: EmpresaId) -> Result<(), ErrorEmpresas> {
        if actor.administrar_plataforma() == Acceso::Permitido {
            return Ok(());
        }
        let e = self.almacen.por_id(id).await?.ok_or(ErrorEmpresas::NoExiste)?;
        let acceso = match actor.ver_empresa(id, e.estado() == EstadoEmpresa::Activa) {
            Acceso::Permitido => Acceso::SinPermiso,
            _ => Acceso::Oculto,
        };
        exigir(acceso, actor, Some(id))
    }

    /// Lleva la empresa al estado pedido con [`GuardarEmpresa::cambiar_estado`], que ya es idempotente: si está en ese
    /// estado, la devuelve sin tocarla ni subir la versión. Por eso no se lee antes (una lectura de más).
    async fn llevar_a(
        &self,
        actor: &Actor,
        id: EmpresaId,
        objetivo: EstadoEmpresa,
    ) -> Result<EmpresaVista, ErrorEmpresas> {
        self.para_administrar(actor, id).await?;
        Ok(EmpresaVista::from(
            &self.almacen.cambiar_estado(id, objetivo).await?,
        ))
    }
}

/// «Sin permiso» u «oculta» (404) si la regla no lo permite; la negación queda en las trazas con [`Acceso::registrar`].
fn exigir(acceso: Acceso, actor: &Actor, empresa: Option<EmpresaId>) -> Result<(), ErrorEmpresas> {
    match acceso.registrar(actor, empresa) {
        Acceso::Permitido => Ok(()),
        Acceso::SinPermiso => Err(ErrorEmpresas::SinPermiso),
        Acceso::Oculto => Err(ErrorEmpresas::NoExiste),
    }
}

impl<A: GuardarEmpresa + BuscarEmpresas> CasosEmpresas for ServicioEmpresas<A> {
    /// Solo admin-plataforma ([`Actor::administrar_plataforma`]). Valida con [`NuevaEmpresa::validar`] y guarda con
    /// [`GuardarEmpresa::crear`].
    async fn crear(&self, actor: &Actor, d: CrearEmpresa) -> Result<EmpresaVista, ErrorEmpresas> {
        exigir(actor.administrar_plataforma(), actor, None)?;
        let nueva = NuevaEmpresa::validar(&d.nombre, &d.slug, d.ruc.as_deref(), d.zona_horaria.as_deref())?;
        Ok(EmpresaVista::from(&self.almacen.crear(&nueva).await?))
    }

    /// La lista de todas las empresas, solo para admin-plataforma. Una página con [`BuscarEmpresas::listar`].
    async fn listar(
        &self,
        actor: &Actor,
        f: FiltroEmpresas,
    ) -> Result<Pagina<EmpresaVista, EmpresaId>, ErrorEmpresas> {
        exigir(actor.administrar_plataforma(), actor, None)?;
        let estado = f.estado.as_deref().map(EstadoEmpresa::desde_texto).transpose()?;
        let filas = self.almacen.listar(estado, f.despues, f.limite).await?;
        let vistas = filas.iter().map(EmpresaVista::from).collect();
        Ok(Pagina::desde_filas(vistas, f.limite, |v: &EmpresaVista| v.id))
    }

    /// La empresa, si el actor puede verla ([`Actor::ver_empresa`]); si no, como si no existiera.
    async fn ver(&self, actor: &Actor, id: EmpresaId) -> Result<EmpresaVista, ErrorEmpresas> {
        let e = self.almacen.por_id(id).await?.ok_or(ErrorEmpresas::NoExiste)?;
        exigir(
            actor.ver_empresa(id, e.estado() == EstadoEmpresa::Activa),
            actor,
            Some(id),
        )?;
        Ok(EmpresaVista::from(&e))
    }

    /// Solo admin-plataforma ([`Self::para_administrar`]). Valida con [`CambiosEmpresa::validar`] y edita con
    /// [`GuardarEmpresa::editar`], que exige la versión.
    async fn editar(
        &self,
        actor: &Actor,
        id: EmpresaId,
        d: EditarEmpresa,
    ) -> Result<EmpresaVista, ErrorEmpresas> {
        self.para_administrar(actor, id).await?;
        let ruc = d.ruc.as_ref().map(|r| r.as_deref());
        let cambios = match CambiosEmpresa::validar(d.nombre.as_deref(), ruc, d.zona_horaria.as_deref()) {
            Ok(c) => c,
            // Datos inválidos: si la empresa no existe, primero el 404, como antes de dejar de leerla (solo se lee en
            // este camino de error; el feliz sigue en una sentencia).
            Err(e) => {
                return Err(match self.almacen.por_id(id).await? {
                    None => ErrorEmpresas::NoExiste,
                    Some(_) => ErrorEmpresas::from(e),
                });
            }
        };
        Ok(EmpresaVista::from(
            &self.almacen.editar(id, &cambios, d.version).await?,
        ))
    }

    /// Suspende con [`Self::llevar_a`]; no borra nada.
    async fn suspender(&self, actor: &Actor, id: EmpresaId) -> Result<EmpresaVista, ErrorEmpresas> {
        self.llevar_a(actor, id, EstadoEmpresa::Suspendida).await
    }

    /// Reactiva con [`Self::llevar_a`].
    async fn activar(&self, actor: &Actor, id: EmpresaId) -> Result<EmpresaVista, ErrorEmpresas> {
        self.llevar_a(actor, id, EstadoEmpresa::Activa).await
    }
}

impl<A: GuardarEmpresa + BuscarEmpresas> ConsultaEmpresas for ServicioEmpresas<A> {
    /// Lo que otros módulos preguntan: el estado de una empresa, leído con [`BuscarEmpresas::por_id`].
    async fn estado(&self, id: EmpresaId) -> Result<Option<EstadoEmpresaPublico>, ErrorAlmacen> {
        Ok(self.almacen.por_id(id).await?.map(|e| match e.estado() {
            EstadoEmpresa::Activa => EstadoEmpresaPublico::Activa,
            EstadoEmpresa::Suspendida => EstadoEmpresaPublico::Suspendida,
        }))
    }
}
