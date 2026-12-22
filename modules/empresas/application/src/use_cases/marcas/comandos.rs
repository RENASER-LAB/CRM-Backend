//! Los comandos de marcas: comprueban el permiso, validan con el dominio y guardan por los puertos de escritura. Toda
//! escritura exige que la empresa exista y esté activa.

use crate::ports::inbound::{ComandosMarcas, CrearMarca, EditarMarca};
use crate::ports::outbound::{CargarEmpresa, CargarMarca, ErrorGuardarMarca, GuardarMarca};
use crate::use_cases::ErrorEmpresas;
use crate::vista::MarcaVista;
use empresas_domain::{CambiosMarca, EstadoEmpresa, EstadoMarca, Marca, NuevaMarca};
use kernel::{Acceso, Actor, Autor, EmpresaId, MarcaId, Permiso};

impl From<ErrorGuardarMarca> for ErrorEmpresas {
    /// Pasa el error del almacén a uno del caso de uso.
    fn from(e: ErrorGuardarMarca) -> Self {
        match e {
            ErrorGuardarMarca::NombreRepetido => Self::MarcaRepetida,
            ErrorGuardarMarca::EmpresaNoExiste => Self::NoExiste,
            ErrorGuardarMarca::NoExiste => Self::MarcaNoExiste,
            ErrorGuardarMarca::ConflictoVersion => Self::MarcaConflictoVersion,
            ErrorGuardarMarca::Almacen(a) => Self::Almacen(a),
        }
    }
}

impl From<&Marca> for MarcaVista {
    /// Copia los datos de la entidad a texto plano: la respuesta de todo comando.
    fn from(m: &Marca) -> Self {
        Self {
            id: m.id(),
            empresa: m.empresa(),
            nombre: m.nombre().como_texto().to_owned(),
            nombre_corto: m.nombre_corto().como_texto().to_owned(),
            color: m.color().como_texto().to_owned(),
            hashtag: m.hashtag().map(|h| h.como_texto().to_owned()),
            plantilla_render: m.plantilla_render().map(|p| p.como_texto().to_owned()),
            estado: m.estado().como_texto(),
            version: m.version(),
            creado_en: m.creado_en(),
        }
    }
}

/// Los comandos, genéricos sobre el almacén de marcas y la carga de empresas (DIP): en producción PostgreSQL; en pruebas,
/// dobles en memoria.
pub struct ServicioComandosMarcas<A, E> {
    almacen: A,
    empresas: E,
}

impl<A, E> ServicioComandosMarcas<A, E>
where
    A: GuardarMarca + CargarMarca,
    E: CargarEmpresa,
{
    pub fn nuevo(almacen: A, empresas: E) -> Self {
        Self { almacen, empresas }
    }

    /// Para cambiar marcas: la empresa existe, el actor tiene el permiso `marcas:manejar` ([`Permiso::MarcasManejar`],
    /// con [`Actor::puede`]) y la empresa está activa. Otro miembro recibe «sin permiso»; quien no la ve, «no existe».
    /// Lee la empresa con [`CargarEmpresa::por_id`].
    async fn para_manejar(&self, actor: &Actor, empresa: EmpresaId) -> Result<(), ErrorEmpresas> {
        let e = self
            .empresas
            .por_id(empresa)
            .await?
            .ok_or(ErrorEmpresas::NoExiste)?;
        let activa = e.estado() == EstadoEmpresa::Activa;
        match actor
            .puede(empresa, Permiso::MarcasManejar, activa)
            .registrar(actor, Some(empresa))
        {
            Acceso::Oculto => Err(ErrorEmpresas::NoExiste),
            Acceso::SinPermiso => Err(ErrorEmpresas::SinPermiso),
            Acceso::Permitido if !activa => Err(ErrorEmpresas::EmpresaSuspendida),
            Acceso::Permitido => Ok(()),
        }
    }

    /// Cambia el estado de la marca: la carga ([`CargarMarca::por_id`]), le aplica `con_estado` (el método del dominio,
    /// [`Marca::archivar`] o [`Marca::activar`]) y guarda el estado que resulta con [`GuardarMarca::cambiar_estado`],
    /// que es idempotente: si ya estaba así, no sube la versión.
    async fn llevar_a(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        id: MarcaId,
        con_estado: fn(Marca) -> Marca,
    ) -> Result<MarcaVista, ErrorEmpresas> {
        self.para_manejar(actor, empresa).await?;
        let marca = self
            .almacen
            .por_id(empresa, id)
            .await?
            .ok_or(ErrorEmpresas::MarcaNoExiste)?;
        let estado: EstadoMarca = con_estado(marca).estado();
        Ok(MarcaVista::from(
            &self
                .almacen
                .cambiar_estado(&Autor::equipo(actor), empresa, id, estado)
                .await?,
        ))
    }
}

impl<A, E> ComandosMarcas for ServicioComandosMarcas<A, E>
where
    A: GuardarMarca + CargarMarca,
    E: CargarEmpresa,
{
    /// Permiso con [`Self::para_manejar`]; valida con [`NuevaMarca::validar`] y guarda con [`GuardarMarca::crear`]. El
    /// nombre no se repite en la empresa: lo rechaza el almacén.
    async fn crear(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        d: CrearMarca,
    ) -> Result<MarcaVista, ErrorEmpresas> {
        self.para_manejar(actor, empresa).await?;
        let nueva = NuevaMarca::validar(
            &d.nombre,
            &d.nombre_corto,
            &d.color,
            d.hashtag.as_deref(),
            d.plantilla_render.as_deref(),
        )?;
        Ok(MarcaVista::from(
            &self.almacen.crear(&Autor::equipo(actor), empresa, &nueva).await?,
        ))
    }

    /// Permiso con [`Self::para_manejar`]; valida con [`CambiosMarca::validar`] y edita con [`GuardarMarca::editar`], que
    /// exige la versión.
    async fn editar(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        id: MarcaId,
        d: EditarMarca,
    ) -> Result<MarcaVista, ErrorEmpresas> {
        self.para_manejar(actor, empresa).await?;
        let cambios = CambiosMarca::validar(
            d.nombre.as_deref(),
            d.nombre_corto.as_deref(),
            d.color.as_deref(),
            d.hashtag.as_ref().map(Option::as_deref),
            d.plantilla_render.as_ref().map(Option::as_deref),
        )?;
        Ok(MarcaVista::from(
            &self
                .almacen
                .editar(&Autor::equipo(actor), empresa, id, &cambios, d.version)
                .await?,
        ))
    }

    /// Archiva con [`Self::llevar_a`] y [`Marca::archivar`]; no borra nada.
    async fn archivar(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        id: MarcaId,
    ) -> Result<MarcaVista, ErrorEmpresas> {
        self.llevar_a(actor, empresa, id, Marca::archivar).await
    }

    /// Reactiva con [`Self::llevar_a`] y [`Marca::activar`].
    async fn activar(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        id: MarcaId,
    ) -> Result<MarcaVista, ErrorEmpresas> {
        self.llevar_a(actor, empresa, id, Marca::activar).await
    }
}
