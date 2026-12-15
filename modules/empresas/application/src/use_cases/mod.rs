//! Los casos de uso de empresas: validan con el dominio y guardan por los puertos de salida.

use crate::ports::inbound::{CasosEmpresas, CrearEmpresa, EditarEmpresa, FiltroEmpresas};
use crate::ports::outbound::{BuscarEmpresas, ErrorGuardar, GuardarEmpresa};
use crate::vista::EmpresaVista;
use empresas_api::{ConsultaEmpresas, EstadoEmpresaPublico};
use empresas_domain::{CambiosEmpresa, ErrorDato, EstadoEmpresa, NuevaEmpresa};
use kernel::{EmpresaId, ErrorAlmacen, Pagina};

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

    /// Lleva la empresa al estado pedido. Si ya está ahí, la devuelve sin tocarla: repetirlo es seguro.
    async fn llevar_a(&self, id: EmpresaId, objetivo: EstadoEmpresa) -> Result<EmpresaVista, ErrorEmpresas> {
        let actual = self.almacen.por_id(id).await?.ok_or(ErrorEmpresas::NoExiste)?;
        match actual.transicion_a(objetivo) {
            None => Ok(EmpresaVista::from(&actual)),
            Some(estado) => Ok(EmpresaVista::from(
                &self.almacen.cambiar_estado(id, estado).await?,
            )),
        }
    }
}

impl<A: GuardarEmpresa + BuscarEmpresas> CasosEmpresas for ServicioEmpresas<A> {
    /// Valida con [`NuevaEmpresa::validar`] y guarda con [`GuardarEmpresa::crear`].
    async fn crear(&self, d: CrearEmpresa) -> Result<EmpresaVista, ErrorEmpresas> {
        let nueva = NuevaEmpresa::validar(&d.nombre, &d.slug, d.ruc.as_deref(), d.zona_horaria.as_deref())?;
        Ok(EmpresaVista::from(&self.almacen.crear(&nueva).await?))
    }

    /// Lee una página con [`BuscarEmpresas::listar`] y arma el cursor con [`Pagina::desde_filas`].
    async fn listar(&self, f: FiltroEmpresas) -> Result<Pagina<EmpresaVista, EmpresaId>, ErrorEmpresas> {
        let estado = f.estado.as_deref().map(EstadoEmpresa::desde_texto).transpose()?;
        let filas = self.almacen.listar(estado, f.despues, f.limite).await?;
        let vistas = filas.iter().map(EmpresaVista::from).collect();
        Ok(Pagina::desde_filas(vistas, f.limite, |v: &EmpresaVista| v.id))
    }

    /// Busca con [`BuscarEmpresas::por_id`]; si no está, [`ErrorEmpresas::NoExiste`].
    async fn ver(&self, id: EmpresaId) -> Result<EmpresaVista, ErrorEmpresas> {
        let e = self.almacen.por_id(id).await?.ok_or(ErrorEmpresas::NoExiste)?;
        Ok(EmpresaVista::from(&e))
    }

    /// Valida con [`CambiosEmpresa::validar`] y edita con [`GuardarEmpresa::editar`], que exige la versión.
    async fn editar(&self, id: EmpresaId, d: EditarEmpresa) -> Result<EmpresaVista, ErrorEmpresas> {
        let ruc = d.ruc.as_ref().map(|r| r.as_deref());
        let cambios = CambiosEmpresa::validar(d.nombre.as_deref(), ruc, d.zona_horaria.as_deref())?;
        Ok(EmpresaVista::from(
            &self.almacen.editar(id, &cambios, d.version).await?,
        ))
    }

    /// Suspende con [`Self::llevar_a`]; no borra nada.
    async fn suspender(&self, id: EmpresaId) -> Result<EmpresaVista, ErrorEmpresas> {
        self.llevar_a(id, EstadoEmpresa::Suspendida).await
    }

    /// Reactiva con [`Self::llevar_a`].
    async fn activar(&self, id: EmpresaId) -> Result<EmpresaVista, ErrorEmpresas> {
        self.llevar_a(id, EstadoEmpresa::Activa).await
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
