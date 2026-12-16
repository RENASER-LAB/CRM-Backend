//! Las consultas de marcas: comprueban el permiso `marcas:ver` del actor y leen vistas por el puerto de lectura. No usan puertos ni tipos de escritura (lo vigila `architecture-tests`).

use crate::ports::inbound::{ConsultasMarcas, FiltroMarcas};
use crate::ports::outbound::{LeerEmpresas, LeerMarcas};
use crate::use_cases::ErrorEmpresas;
use crate::use_cases::error::exigir;
use crate::vista::MarcaVista;
use empresas_api::{ConsultaMarcas, EstadoMarcaPublico, MarcaPublica};
use empresas_domain::EstadoMarca;
use kernel::{Actor, EmpresaId, ErrorAlmacen, Limite, MarcaId, Pagina, Permiso};

/// Las consultas, genéricas sobre el almacén de lectura de marcas y la lectura de empresas (DIP): en producción
/// PostgreSQL; en pruebas, dobles en memoria.
pub struct ServicioConsultasMarcas<L, E> {
    lectura: L,
    empresas: E,
}

impl<L, E> ServicioConsultasMarcas<L, E>
where
    L: LeerMarcas,
    E: LeerEmpresas,
{
    pub fn nuevo(lectura: L, empresas: E) -> Self {
        Self { lectura, empresas }
    }

    /// Para leer: la empresa existe y el actor tiene `marcas:ver` ([`Permiso::MarcasVer`], con [`Actor::puede`]); a quien
    /// no es de la empresa, como si no existiera; a un miembro sin el permiso, «sin permiso». Lee la empresa con
    /// [`LeerEmpresas::ver`].
    async fn para_leer(&self, actor: &Actor, empresa: EmpresaId) -> Result<(), ErrorEmpresas> {
        let e = self.empresas.ver(empresa).await?.ok_or(ErrorEmpresas::NoExiste)?;
        exigir(
            actor.puede(empresa, Permiso::MarcasVer, e.activa()),
            actor,
            Some(empresa),
        )
    }
}

impl<L, E> ConsultasMarcas for ServicioConsultasMarcas<L, E>
where
    L: LeerMarcas,
    E: LeerEmpresas,
{
    /// Una página con [`LeerMarcas::listar`] y su cursor, si el actor tiene `marcas:ver`. Filtra por estado si se pide.
    async fn listar(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        f: FiltroMarcas,
    ) -> Result<Pagina<MarcaVista, MarcaId>, ErrorEmpresas> {
        self.para_leer(actor, empresa).await?;
        let estado = f.estado.as_deref().map(EstadoMarca::desde_texto).transpose()?;
        let vistas = self.lectura.listar(empresa, estado, f.despues, f.limite).await?;
        Ok(Pagina::desde_filas(vistas, f.limite, |v: &MarcaVista| v.id))
    }

    /// Una marca con [`LeerMarcas::ver`], si el actor tiene `marcas:ver`.
    async fn ver(&self, actor: &Actor, empresa: EmpresaId, id: MarcaId) -> Result<MarcaVista, ErrorEmpresas> {
        self.para_leer(actor, empresa).await?;
        self.lectura
            .ver(empresa, id)
            .await?
            .ok_or(ErrorEmpresas::MarcaNoExiste)
    }
}

/// La vista de una marca como la ven los otros módulos: solo datos simples. El estado ya viene comprobado de la base.
fn publica(v: MarcaVista) -> MarcaPublica {
    let estado = if v.estado == EstadoMarca::Activa.como_texto() {
        EstadoMarcaPublico::Activa
    } else {
        EstadoMarcaPublico::Archivada
    };
    MarcaPublica {
        id: v.id,
        nombre: v.nombre,
        nombre_corto: v.nombre_corto,
        color: v.color,
        hashtag: v.hashtag,
        plantilla_render: v.plantilla_render,
        estado,
    }
}

impl<L, E> ConsultaMarcas for ServicioConsultasMarcas<L, E>
where
    L: LeerMarcas,
    E: LeerEmpresas,
{
    /// Lo que otros módulos preguntan: una marca de la empresa, leída con [`LeerMarcas::ver`].
    async fn marca(&self, empresa: EmpresaId, id: MarcaId) -> Result<Option<MarcaPublica>, ErrorAlmacen> {
        Ok(self.lectura.ver(empresa, id).await?.map(publica))
    }

    /// Todas las activas de la empresa, página por página con [`LeerMarcas::listar`] (la de más de cada página marca que
    /// falta otra). Termina cuando una página llega incompleta.
    async fn marcas_activas(&self, empresa: EmpresaId) -> Result<Vec<MarcaPublica>, ErrorAlmacen> {
        let limite = Limite::desde(None);
        let (mut todas, mut despues) = (Vec::new(), None);
        loop {
            let mut pagina = self
                .lectura
                .listar(empresa, Some(EstadoMarca::Activa), despues, limite)
                .await?;
            let hay_mas = pagina.len() > usize::from(limite.valor());
            pagina.truncate(usize::from(limite.valor()));
            despues = pagina.last().map(|v| v.id);
            todas.extend(pagina.into_iter().map(publica));
            if !hay_mas {
                return Ok(todas);
            }
        }
    }
}
