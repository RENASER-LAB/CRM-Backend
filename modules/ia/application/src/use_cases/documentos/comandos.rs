//! Los comandos de documentos: primero el permiso `documentos:manejar` con la empresa activa, después los datos con el
//! dominio ([`NuevoDocumento::validar`], [`RolesDocumento::nuevos`], los cambios de estado) y al final los puertos de
//! escritura. Devuelven la vista que lee [`LeerDocumentos`].

use super::{ErrorDocumentos, exigir_permiso};
use crate::ports::inbound::{ComandosDocumentos, SubirDocumento};
use crate::ports::outbound::{
    DocumentoVista, EmpresasDeDocumentos, GuardarDocumento, GuardarRolesDocumento, LeerDocumentos,
    ResultadoSubida, RolesDeDocumentos,
};
use ia_domain::{DatosDocumento, DocumentoId, EstadoDocumento, NuevoDocumento, RolesDocumento};
use kernel::{Actor, Autor, EmpresaId, Permiso, RolId};

/// Los comandos con su almacén (escritura y lectura de la vista), la consulta a empresas y la de roles (DIP).
pub struct ServicioComandosDocumentos<A, E, R> {
    almacen: A,
    empresas: E,
    roles: R,
}

impl<A, E, R> ServicioComandosDocumentos<A, E, R> {
    /// Arma el servicio; `apps/api` le pasa los adaptadores de `ia-outbound`.
    pub fn nuevo(almacen: A, empresas: E, roles: R) -> Self {
        Self {
            almacen,
            empresas,
            roles,
        }
    }
}

impl<A, E, R> ServicioComandosDocumentos<A, E, R>
where
    A: GuardarDocumento + GuardarRolesDocumento + LeerDocumentos,
    E: EmpresasDeDocumentos,
    R: RolesDeDocumentos,
{
    /// `documentos:manejar` ([`exigir_permiso`]) y la empresa activa: una suspendida no admite cambios.
    async fn exigir(&self, actor: &Actor, empresa: EmpresaId) -> Result<(), ErrorDocumentos> {
        let activa = exigir_permiso(&self.empresas, actor, empresa, Permiso::DocumentosManejar).await?;
        if activa {
            Ok(())
        } else {
            Err(ErrorDocumentos::EmpresaSuspendida)
        }
    }

    /// Los roles sin repetir ([`RolesDocumento::nuevos`]) y todos de la empresa, con [`RolesDeDocumentos::ids_de_roles`]:
    /// un rol de otra empresa es un dato inválido (025-R5, 025-R8).
    async fn roles_validos(
        &self,
        empresa: EmpresaId,
        roles: Vec<RolId>,
    ) -> Result<RolesDocumento, ErrorDocumentos> {
        let roles = RolesDocumento::nuevos(roles)?;
        if roles.como_lista().is_empty() {
            return Ok(roles);
        }
        let de_la_empresa = self.roles.ids_de_roles(empresa).await?;
        if roles.como_lista().iter().all(|r| de_la_empresa.contains(r)) {
            Ok(roles)
        } else {
            Err(ErrorDocumentos::dato(
                "roles",
                "hay un rol que no es de la empresa",
            ))
        }
    }

    /// La vista del documento después del cambio.
    async fn vista(
        &self,
        empresa: EmpresaId,
        documento: DocumentoId,
    ) -> Result<DocumentoVista, ErrorDocumentos> {
        self.almacen
            .ver(empresa, documento)
            .await?
            .ok_or(ErrorDocumentos::NoExiste)
    }

    /// El ciclo común de archivar, reactivar y reintentar: permiso, estado actual, el cambio que dice el dominio con
    /// `cambio` y [`GuardarDocumento::cambiar_estado`]. Si otro lo cambió en el medio, se responde con el estado nuevo como
    /// «no permite» (el cliente vuelve a leer).
    async fn cambiar(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        documento: DocumentoId,
        accion: &'static str,
        cambio: impl FnOnce(EstadoDocumento, bool) -> Result<EstadoDocumento, ia_domain::CambioNoPermitido>,
    ) -> Result<DocumentoVista, ErrorDocumentos> {
        self.exigir(actor, empresa).await?;
        let actual = self
            .almacen
            .estado_actual(empresa, documento)
            .await?
            .ok_or(ErrorDocumentos::NoExiste)?;
        let despues = cambio(actual.estado, actual.quedan_pendientes)?;
        let autor = Autor::equipo(actor);
        if !self
            .almacen
            .cambiar_estado(empresa, documento, actual.estado, despues, accion, &autor)
            .await?
        {
            let ahora = self.vista(empresa, documento).await?;
            return Err(ErrorDocumentos::EstadoNoPermite(ahora.estado));
        }
        self.vista(empresa, documento).await
    }
}

impl<A, E, R> ComandosDocumentos for ServicioComandosDocumentos<A, E, R>
where
    A: GuardarDocumento + GuardarRolesDocumento + LeerDocumentos,
    E: EmpresasDeDocumentos,
    R: RolesDeDocumentos,
{
    /// Permiso, datos del dominio, marca de la empresa y roles de la empresa; luego [`GuardarDocumento::subir`] en una sola
    /// transacción. El mismo `origen` devuelve el que ya existe sin cambiarlo (025-R1).
    async fn subir(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        pedido: SubirDocumento,
    ) -> Result<(DocumentoVista, bool), ErrorDocumentos> {
        self.exigir(actor, empresa).await?;
        let nuevo = NuevoDocumento::validar(DatosDocumento {
            titulo: pedido.titulo,
            origen: pedido.origen,
            tema: pedido.tema,
            marca: pedido.marca,
            texto: pedido.texto,
        })?;
        if let Some(marca) = nuevo.marca()
            && !self.empresas.marca_es_de(empresa, marca).await?
        {
            return Err(ErrorDocumentos::dato("marca_id", "la marca no es de la empresa"));
        }
        let roles = self.roles_validos(empresa, pedido.roles).await?;
        let resultado = self
            .almacen
            .subir(empresa, &nuevo, &roles, &Autor::equipo(actor))
            .await?;
        let (id, es_nuevo) = match resultado {
            ResultadoSubida::Creado(id) => (id, true),
            ResultadoSubida::YaExistia(id) => (id, false),
            ResultadoSubida::TopeAlcanzado => return Err(ErrorDocumentos::TopeDeDocumentos),
        };
        tracing::info!(
            empresa = %empresa.valor(),
            documento = %id.valor(),
            fragmentos = nuevo.fragmentos().len(),
            nuevo = es_nuevo,
            "documento subido"
        );
        Ok((self.vista(empresa, id).await?, es_nuevo))
    }

    /// Permiso, roles de la empresa y [`GuardarRolesDocumento::reemplazar_roles`] con su auditoría.
    async fn cambiar_roles(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        documento: DocumentoId,
        roles: Vec<RolId>,
    ) -> Result<DocumentoVista, ErrorDocumentos> {
        self.exigir(actor, empresa).await?;
        let roles = self.roles_validos(empresa, roles).await?;
        if !self
            .almacen
            .reemplazar_roles(empresa, documento, &roles, &Autor::equipo(actor))
            .await?
        {
            return Err(ErrorDocumentos::NoExiste);
        }
        self.vista(empresa, documento).await
    }

    /// [`EstadoDocumento::archivar`] por el ciclo común.
    async fn archivar(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        documento: DocumentoId,
    ) -> Result<DocumentoVista, ErrorDocumentos> {
        self.cambiar(actor, empresa, documento, "archivar", |e, _| e.archivar())
            .await
    }

    /// [`EstadoDocumento::reactivar`] por el ciclo común.
    async fn reactivar(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        documento: DocumentoId,
    ) -> Result<DocumentoVista, ErrorDocumentos> {
        self.cambiar(actor, empresa, documento, "reactivar", |e, p| e.reactivar(p))
            .await
    }

    /// [`EstadoDocumento::reintentar`] por el ciclo común.
    async fn reintentar(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        documento: DocumentoId,
    ) -> Result<DocumentoVista, ErrorDocumentos> {
        self.cambiar(actor, empresa, documento, "reintentar", |e, _| e.reintentar())
            .await
    }
}
