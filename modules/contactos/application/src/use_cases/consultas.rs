//! Las consultas de contactos: comprueban el permiso del actor y leen vistas por los puertos de lectura. Leer se puede si
//! el actor tiene `contactos:ver`. No usan puertos ni tipos de escritura (lo vigila `architecture-tests`). También da
//! lo que contactos ofrece a los demás módulos por [`ConsultaContactos`].

use super::acceso::estado_empresa;
use super::error::ErrorContactos;
use crate::busqueda::{BusquedaContactos, BusquedaPorPersona};
use crate::ports::inbound::{ConsultasContactos, FiltroContactos};
use crate::ports::outbound::{ConsultaEmpresa, EstadoEmpresa, LeerContactos, LeerResumenContacto};
use crate::vista::{ContactoItem, ContactoVista};
use contactos_api::{
    ConsultaContactos, ContactoResumen, ErrorBuscarContactos, ErrorResumenes, MAX_BUSQUEDA, MAX_RESUMENES,
};
use kernel::{Acceso, Actor, ContactoId, EmpresaId, ErrorAlmacen, Pagina, Permiso};

/// Las consultas, genéricas sobre el almacén de lectura y la consulta a empresas (DIP).
pub struct ServicioConsultasContactos<L, E> {
    lectura: L,
    empresas: E,
}

impl<L, E> ServicioConsultasContactos<L, E>
where
    E: ConsultaEmpresa,
{
    /// Arma el servicio con el almacén de lectura y la consulta a empresas; `apps/api` le pasa los de `contactos-outbound`.
    pub fn nuevo(lectura: L, empresas: E) -> Self {
        Self { lectura, empresas }
    }

    /// Para leer: la empresa existe y el actor tiene `contactos:ver` ([`Actor::puede`]). A quien no la ve, como si no
    /// existiera; a un miembro sin el permiso, «sin permiso». Cada negación queda en las trazas con [`Acceso::registrar`].
    /// Es una sola lectura (el estado de la empresa, por su API) y ninguna escritura.
    async fn para_leer(&self, actor: &Actor, empresa: EmpresaId) -> Result<(), ErrorContactos> {
        let activa = estado_empresa(&self.empresas, empresa).await? == EstadoEmpresa::Activa;
        match actor
            .puede(empresa, Permiso::ContactosVer, activa)
            .registrar(actor, Some(empresa))
        {
            Acceso::Permitido => Ok(()),
            Acceso::SinPermiso => Err(ErrorContactos::SinPermiso),
            Acceso::Oculto => Err(ErrorContactos::EmpresaNoExiste),
        }
    }
}

impl<L, E> ConsultasContactos for ServicioConsultasContactos<L, E>
where
    L: LeerContactos,
    E: ConsultaEmpresa,
{
    /// Una página con [`LeerContactos::listar`] y su cursor, si el actor tiene `contactos:ver`. La búsqueda se normaliza
    /// con [`BusquedaContactos::desde`] después del permiso.
    async fn listar(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        f: FiltroContactos,
    ) -> Result<Pagina<ContactoItem, ContactoId>, ErrorContactos> {
        self.para_leer(actor, empresa).await?;
        let busqueda = BusquedaContactos::desde(f.q.as_deref())?;
        let filas = self
            .lectura
            .listar(empresa, &busqueda, f.despues, f.limite)
            .await?;
        Ok(Pagina::desde_filas(filas, f.limite, |v: &ContactoItem| v.id))
    }

    /// Un contacto de la empresa con [`LeerContactos::contacto`], si el actor tiene `contactos:ver`.
    async fn ver(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        contacto: ContactoId,
    ) -> Result<ContactoVista, ErrorContactos> {
        self.para_leer(actor, empresa).await?;
        self.lectura
            .contacto(empresa, contacto)
            .await?
            .ok_or(ErrorContactos::NoExiste)
    }
}

impl<L, E> ConsultaContactos for ServicioConsultasContactos<L, E>
where
    L: LeerResumenContacto,
    E: ConsultaEmpresa,
{
    /// El resumen para otros módulos, con [`LeerResumenContacto::resumen`]. Sin actor: quien llama ya decidió el permiso.
    async fn resumen(
        &self,
        empresa: EmpresaId,
        contacto: ContactoId,
    ) -> Result<Option<ContactoResumen>, ErrorAlmacen> {
        self.lectura.resumen(empresa, contacto).await
    }

    /// Los resúmenes por lotes con [`LeerResumenContacto::resumenes`]. Una lista vacía no toca la base y una de más de
    /// [`MAX_RESUMENES`] se rechaza antes de leer. Sin actor: quien llama ya decidió el permiso.
    async fn resumenes(
        &self,
        empresa: EmpresaId,
        contactos: &[ContactoId],
    ) -> Result<Vec<ContactoResumen>, ErrorResumenes> {
        if contactos.len() > MAX_RESUMENES {
            return Err(ErrorResumenes::Demasiados);
        }
        if contactos.is_empty() {
            return Ok(Vec::new());
        }
        Ok(self.lectura.resumenes(empresa, contactos).await?)
    }

    /// Normaliza con [`BusquedaPorPersona::desde`] y busca con [`LeerResumenContacto::buscar`], con el límite acotado a
    /// [`MAX_BUSQUEDA`]. Un texto corto o un límite de 0 no tocan la base. Sin actor: quien llama ya decidió el permiso.
    async fn buscar(
        &self,
        empresa: EmpresaId,
        texto: &str,
        limite: u16,
    ) -> Result<Vec<ContactoResumen>, ErrorBuscarContactos> {
        let busqueda = BusquedaPorPersona::desde(texto).map_err(|_| ErrorBuscarContactos::TextoInvalido)?;
        let (Some(busqueda), 1..) = (busqueda, limite) else {
            return Ok(Vec::new());
        };
        Ok(self
            .lectura
            .buscar(empresa, &busqueda, limite.min(MAX_BUSQUEDA))
            .await?)
    }
}
