//! La biblioteca de fuentes del agente. Valida la consulta con el dominio (`Consulta`, `LimiteBusqueda`) y delega en los
//! puertos de leer y de marcar usados; implementa `ia_api::BibliotecaIa`, que es lo que ve `publicaciones`. No conoce SQL:
//! el texto completo es asunto del adaptador de `ia-outbound`.

use crate::ports::outbound::{GuardarUsoFragmento, LeerBiblioteca};
use ia_api::{BibliotecaIa, FragmentoEncontrado};
use ia_domain::{Consulta, LimiteBusqueda};
use kernel::{EmpresaId, ErrorAlmacen, MarcaId};
use uuid::Uuid;

/// La biblioteca con sus dos puertos, genéricos (DIP).
pub struct ServicioBiblioteca<L, G> {
    leer: L,
    guardar: G,
}

impl<L: LeerBiblioteca, G: GuardarUsoFragmento> ServicioBiblioteca<L, G> {
    /// Arma el servicio con el adaptador de lectura y el de marcar usos (los dos de `ia-outbound`).
    pub fn nuevo(leer: L, guardar: G) -> Self {
        Self { leer, guardar }
    }
}

impl<L: LeerBiblioteca, G: GuardarUsoFragmento> BibliotecaIa for ServicioBiblioteca<L, G> {
    /// Una consulta vacía o corta responde «sin resultados» sin tocar el almacén; si vale, pide hasta `limite` (acotado por
    /// el dominio) y, por si un adaptador se pasa, corta la lista a ese límite.
    async fn buscar(
        &self,
        empresa: EmpresaId,
        marca: Option<MarcaId>,
        consulta: &str,
        limite: u16,
    ) -> Result<Vec<FragmentoEncontrado>, ErrorAlmacen> {
        let Ok(consulta) = Consulta::nueva(consulta) else {
            return Ok(Vec::new());
        };
        let limite = LimiteBusqueda::desde(limite);
        let mut encontrados = self.leer.buscar(empresa, marca, &consulta, limite).await?;
        encontrados.truncate(usize::from(limite.valor()));
        Ok(encontrados)
    }

    /// Marca el fragmento como usado con el puerto de escritura.
    async fn marcar_usado(
        &self,
        empresa: EmpresaId,
        documento: Uuid,
        orden: i32,
    ) -> Result<(), ErrorAlmacen> {
        self.guardar.marcar_usado(empresa, documento, orden).await
    }
}
