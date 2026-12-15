//! Los comandos de empresas: validan con el dominio y guardan por los puertos de escritura.

use super::error::{ErrorEmpresas, exigir};
use crate::ports::inbound::{ComandosEmpresas, CrearEmpresa, EditarEmpresa};
use crate::ports::outbound::{CargarEmpresa, ErrorGuardar, GuardarEmpresa};
use crate::vista::EmpresaVista;
use empresas_domain::{CambiosEmpresa, Empresa, ErrorDato, EstadoEmpresa, NuevaEmpresa};
use kernel::{Acceso, Actor, Autor, EmpresaId};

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

impl From<&Empresa> for EmpresaVista {
    /// Copia los datos de la entidad a texto plano: la respuesta de todo comando.
    fn from(e: &Empresa) -> Self {
        Self {
            id: e.id(),
            nombre: e.nombre().como_texto().to_owned(),
            slug: e.slug().como_texto().to_owned(),
            ruc: e.ruc().map(|r| r.como_texto().to_owned()),
            zona_horaria: e.zona_horaria().como_texto().to_owned(),
            estado: e.estado().como_texto(),
            version: e.version(),
            creado_en: e.creado_en(),
        }
    }
}

/// Los comandos, genéricos sobre el almacén de escritura (DIP): en producción PostgreSQL; en pruebas, un doble en
/// memoria.
pub struct ServicioComandosEmpresas<A> {
    almacen: A,
}

impl<A: GuardarEmpresa + CargarEmpresa> ServicioComandosEmpresas<A> {
    pub fn nuevo(almacen: A) -> Self {
        Self { almacen }
    }

    /// Para cambiar una empresa hace falta ser admin-plataforma (FR-013), que puede con cualquiera y por eso no la lee
    /// antes: si no existe, lo dice la base al escribir. A un miembro que la ve se le dice «sin permiso»; a quien no la
    /// ve, «no existe»; para decidirlo sí se carga la empresa con [`CargarEmpresa::por_id`].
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
            &self
                .almacen
                .cambiar_estado(&Autor::equipo(actor), id, objetivo)
                .await?,
        ))
    }
}

impl<A: GuardarEmpresa + CargarEmpresa> ComandosEmpresas for ServicioComandosEmpresas<A> {
    /// Solo admin-plataforma ([`Actor::administrar_plataforma`]). Valida con [`NuevaEmpresa::validar`] y guarda con
    /// [`GuardarEmpresa::crear`], que también anota la auditoría a nombre de [`Autor::equipo`].
    async fn crear(&self, actor: &Actor, d: CrearEmpresa) -> Result<EmpresaVista, ErrorEmpresas> {
        exigir(actor.administrar_plataforma(), actor, None)?;
        let nueva = NuevaEmpresa::validar(&d.nombre, &d.slug, d.ruc.as_deref(), d.zona_horaria.as_deref())?;
        Ok(EmpresaVista::from(
            &self.almacen.crear(&Autor::equipo(actor), &nueva).await?,
        ))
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
            &self
                .almacen
                .editar(&Autor::equipo(actor), id, &cambios, d.version)
                .await?,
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
