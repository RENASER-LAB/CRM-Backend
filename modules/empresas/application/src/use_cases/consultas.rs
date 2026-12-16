//! Las consultas de empresas: comprueban el permiso del actor y leen vistas por el puerto de lectura. No usan puertos
//! ni tipos de escritura (lo vigila `architecture-tests`).

use super::error::{ErrorEmpresas, exigir};
use crate::ports::inbound::{ConsultasEmpresas, FiltroEmpresas};
use crate::ports::outbound::LeerEmpresas;
use crate::vista::EmpresaVista;
use empresas_api::{ConsultaEmpresas, EstadoEmpresaPublico};
use empresas_domain::EstadoEmpresa;
use kernel::{Actor, EmpresaId, ErrorAlmacen, Limite, Pagina};

/// Las consultas, genéricas sobre el almacén de lectura (DIP): en producción PostgreSQL; en pruebas, un doble en
/// memoria.
pub struct ServicioConsultasEmpresas<L> {
    lectura: L,
}

impl<L: LeerEmpresas> ServicioConsultasEmpresas<L> {
    pub fn nuevo(lectura: L) -> Self {
        Self { lectura }
    }
}

impl<L: LeerEmpresas> ConsultasEmpresas for ServicioConsultasEmpresas<L> {
    /// La lista de todas las empresas, solo para admin-plataforma. Una página con [`LeerEmpresas::listar`].
    async fn listar(
        &self,
        actor: &Actor,
        f: FiltroEmpresas,
    ) -> Result<Pagina<EmpresaVista, EmpresaId>, ErrorEmpresas> {
        exigir(actor.administrar_plataforma(), actor, None)?;
        let estado = f.estado.as_deref().map(EstadoEmpresa::desde_texto).transpose()?;
        let vistas = self.lectura.listar(estado, f.despues, f.limite).await?;
        Ok(Pagina::desde_filas(vistas, f.limite, |v: &EmpresaVista| v.id))
    }

    /// La empresa con [`LeerEmpresas::ver`], si el actor puede verla ([`Actor::ver_empresa`]); si no, como si no
    /// existiera.
    async fn ver(&self, actor: &Actor, id: EmpresaId) -> Result<EmpresaVista, ErrorEmpresas> {
        let e = self.lectura.ver(id).await?.ok_or(ErrorEmpresas::NoExiste)?;
        exigir(actor.ver_empresa(id, e.activa()), actor, Some(id))?;
        Ok(e)
    }
}

impl<L: LeerEmpresas> ConsultaEmpresas for ServicioConsultasEmpresas<L> {
    /// Lo que otros módulos preguntan: el estado de una empresa, leído con [`LeerEmpresas::ver`].
    async fn estado(&self, id: EmpresaId) -> Result<Option<EstadoEmpresaPublico>, ErrorAlmacen> {
        Ok(self.lectura.ver(id).await?.map(|e| {
            if e.activa() {
                EstadoEmpresaPublico::Activa
            } else {
                EstadoEmpresaPublico::Suspendida
            }
        }))
    }

    /// Una página de ids con [`LeerEmpresas::listar`] (sin filtro de estado): las vistas que trae de más se descartan.
    async fn ids(&self, despues: Option<EmpresaId>, limite: Limite) -> Result<Vec<EmpresaId>, ErrorAlmacen> {
        let vistas = self.lectura.listar(None, despues, limite).await?;
        Ok(vistas
            .iter()
            .take(usize::from(limite.valor()))
            .map(|v| v.id)
            .collect())
    }

    /// El nombre de la empresa, leído con [`LeerEmpresas::ver`], para que otros módulos la nombren (por ejemplo, en un
    /// aviso por correo).
    async fn nombre(&self, id: EmpresaId) -> Result<Option<String>, ErrorAlmacen> {
        Ok(self.lectura.ver(id).await?.map(|e| e.nombre))
    }

    /// La zona horaria de la empresa, leída con [`LeerEmpresas::ver`], para que otros módulos cuenten los días en su hora
    /// (seguimiento: «hoy»).
    async fn zona_horaria(&self, id: EmpresaId) -> Result<Option<String>, ErrorAlmacen> {
        Ok(self.lectura.ver(id).await?.map(|e| e.zona_horaria))
    }
}
