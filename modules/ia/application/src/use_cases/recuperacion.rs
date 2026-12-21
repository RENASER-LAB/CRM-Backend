//! La búsqueda por significado (RAG, spec 025): implementa `ia_api::RecuperacionIa`. Primero el rol del destinatario (sin
//! rol no se llama a ningún modelo ni se consulta nada), después el vector de la pregunta con el modelo vigente de la ruta
//! (sin transacción abierta, ARCH-06) y al final la consulta con el filtro de empresa, marca, rol, modelo y estado, que vive
//! en la base (025-R6, 025-R7).

use super::embeber::VolverVectores;
use crate::ports::outbound::{BuscarSimilares, FiltroSimilitud, RolesDeDocumentos};
use ia_api::{ErrorIa, FragmentoSimilar, RecuperacionIa};
use ia_domain::{Consulta, K_POR_DEFECTO, LimiteBusqueda};
use kernel::{EmpresaId, MarcaId, UsuarioId};

/// La búsqueda con quien vuelve vectores, la consulta de roles y la de similitud (DIP).
pub struct ServicioRecuperacion<V, R, B> {
    vectores: V,
    roles: R,
    similares: B,
}

impl<V, R, B> ServicioRecuperacion<V, R, B> {
    /// Arma la búsqueda; `apps/api` le pasa el ejecutor de IA con el proveedor de embeddings y los adaptadores de
    /// `ia-outbound`.
    pub fn nuevo(vectores: V, roles: R, similares: B) -> Self {
        Self {
            vectores,
            roles,
            similares,
        }
    }
}

impl<V: VolverVectores, R: RolesDeDocumentos, B: BuscarSimilares> RecuperacionIa
    for ServicioRecuperacion<V, R, B>
{
    /// La pregunta se limpia con [`Consulta::nueva`] y `k` se acota con [`LimiteBusqueda`]. El rol sale de
    /// [`RolesDeDocumentos::rol_activo`]; el vector, de [`VolverVectores::vectores`]; los fragmentos, de
    /// [`BuscarSimilares::buscar`]. Las trazas llevan ids y conteos, nunca la pregunta ni los textos.
    async fn buscar_similares(
        &self,
        empresa: EmpresaId,
        destinatario: UsuarioId,
        marca: Option<MarcaId>,
        pregunta: &str,
        k: u16,
    ) -> Result<Vec<FragmentoSimilar>, ErrorIa> {
        let Ok(consulta) = Consulta::nueva(pregunta) else {
            return Ok(Vec::new());
        };
        let Some(rol) = self.roles.rol_activo(empresa, destinatario).await? else {
            tracing::info!(
                empresa = %empresa.valor(),
                usuario = %destinatario.valor(),
                "búsqueda sin rol activo: no se entrega ningún documento"
            );
            return Ok(Vec::new());
        };
        let k = LimiteBusqueda::desde(if k == 0 { K_POR_DEFECTO } else { k }).valor();
        let (modelo, mut vectores) = self
            .vectores
            .vectores(empresa, marca, &[consulta.como_texto().to_owned()])
            .await?;
        let vector = vectores.pop().ok_or(ErrorIa::SalidaInvalida)?;
        // La llamada al modelo puede tardar. Si el rol cambió durante la espera, descartamos la búsqueda.
        if self.roles.rol_activo(empresa, destinatario).await? != Some(rol) {
            return Ok(Vec::new());
        }
        let filtro = FiltroSimilitud {
            rol,
            marca,
            modelo,
            k,
        };
        let mut encontrados = self.similares.buscar(empresa, &filtro, &vector).await?;
        encontrados.truncate(usize::from(k));
        tracing::info!(empresa = %empresa.valor(), encontrados = encontrados.len(), "búsqueda por similitud");
        Ok(encontrados)
    }
}
