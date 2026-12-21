//! La biblioteca de fuentes del agente. Valida la consulta con el dominio (`Consulta`, `LimiteBusqueda`) y delega en los
//! puertos de leer y de marcar fuentes usadas por una marca; implementa `ia_api::BibliotecaIa`, que es lo que ve `publicaciones`. No conoce SQL:
//! el texto completo es asunto del adaptador de `ia-outbound`.

use crate::ports::outbound::{GuardarUsoFuente, LeerBiblioteca, RolesDeDocumentos};
use ia_api::{BibliotecaIa, FragmentoEncontrado};
use ia_domain::{Consulta, LimiteBusqueda};
use kernel::{EmpresaId, ErrorAlmacen, MarcaId, UsuarioId};
use uuid::Uuid;

/// La biblioteca con sus puertos, genéricos (DIP): leer, marcar usos y saber el rol de quien recibe (spec 025).
pub struct ServicioBiblioteca<L, G, R> {
    leer: L,
    guardar: G,
    roles: R,
}

impl<L: LeerBiblioteca, G: GuardarUsoFuente, R: RolesDeDocumentos> ServicioBiblioteca<L, G, R> {
    /// Arma el servicio con el adaptador de lectura, el de marcar usos (los dos de `ia-outbound`) y la consulta de roles.
    pub fn nuevo(leer: L, guardar: G, roles: R) -> Self {
        Self { leer, guardar, roles }
    }
}

impl<L: LeerBiblioteca, G: GuardarUsoFuente, R: RolesDeDocumentos> BibliotecaIa
    for ServicioBiblioteca<L, G, R>
{
    /// Una consulta vacía o corta, o un destinatario sin rol activo en la empresa ([`RolesDeDocumentos::rol_activo`]),
    /// responde «sin resultados» sin buscar; si vale, pide hasta `limite` (acotado por el dominio) solo de los documentos
    /// de ese rol y, por si un adaptador se pasa, corta la lista a ese límite.
    async fn buscar(
        &self,
        empresa: EmpresaId,
        destinatario: UsuarioId,
        marca: Option<MarcaId>,
        consulta: &str,
        limite: u16,
    ) -> Result<Vec<FragmentoEncontrado>, ErrorAlmacen> {
        let Ok(consulta) = Consulta::nueva(consulta) else {
            return Ok(Vec::new());
        };
        let Some(rol) = self.roles.rol_activo(empresa, destinatario).await? else {
            return Ok(Vec::new());
        };
        let limite = LimiteBusqueda::desde(limite);
        let mut encontrados = self.leer.buscar(empresa, rol, marca, &consulta, limite).await?;
        encontrados.truncate(usize::from(limite.valor()));
        Ok(encontrados)
    }

    /// Anota con el puerto de escritura que la marca usó la fuente.
    async fn marcar_usado(
        &self,
        empresa: EmpresaId,
        marca: MarcaId,
        documento: Uuid,
    ) -> Result<(), ErrorAlmacen> {
        self.guardar.marcar_usada(empresa, marca, documento).await
    }
}
