//! Adaptador de la biblioteca de fuentes: implementa [`BuscarFuentes`] con [`ia_api::BibliotecaIa`], la API pública de la
//! biblioteca de IA (búsqueda de texto completo y fuentes ya usadas por cada marca). Solo traduce: el documento es la fuente
//! y su posición, el pasaje. La búsqueda ya excluye lo que la marca usó y respeta la marca; aquí se arma la consulta con el tema y el brief. Lo conecta
//! `apps/api` (T9); lo usa `producir` en la investigación del carrusel.

use ia_api::BibliotecaIa;
use kernel::{EmpresaId, ErrorAlmacen, MarcaId, UsuarioId};
use publicaciones_application::ports::outbound::{BuscarFuentes, FuenteCandidata};
use uuid::Uuid;

/// Cuántos pasajes se piden a la biblioteca por investigación (los 10 candidatos de WF-05 en n8n).
const MAX_CANDIDATOS: u16 = 10;

/// La biblioteca de IA como fuente de investigación.
#[derive(Clone)]
pub struct FuentesDeBiblioteca<B> {
    biblioteca: B,
}

impl<B> FuentesDeBiblioteca<B> {
    /// Envuelve la biblioteca de IA que arma `apps/api`.
    pub fn nuevo(biblioteca: B) -> Self {
        Self { biblioteca }
    }
}

impl<B: BibliotecaIa> BuscarFuentes for FuentesDeBiblioteca<B> {
    /// Busca con el tema y el brief juntos (como WF-05) en la marca dada y para quien pidió la publicación (la biblioteca
    /// filtra por su rol, spec 025), y devuelve cada fragmento como candidato: su
    /// documento es la fuente, su posición el pasaje y su título el de la fuente. Sin enlace ni temática: la biblioteca no
    /// los guarda.
    async fn buscar(
        &self,
        empresa: EmpresaId,
        solicitado_por: UsuarioId,
        marca: MarcaId,
        tema: &str,
        brief: Option<&str>,
    ) -> Result<Vec<FuenteCandidata>, ErrorAlmacen> {
        let consulta = [tema, brief.unwrap_or("")]
            .iter()
            .map(|t| t.trim())
            .filter(|t| !t.is_empty())
            .collect::<Vec<_>>()
            .join(" ");
        let encontrados = self
            .biblioteca
            .buscar(empresa, solicitado_por, Some(marca), &consulta, MAX_CANDIDATOS)
            .await?;
        Ok(encontrados
            .into_iter()
            .map(|f| FuenteCandidata {
                fuente_id: f.documento.to_string(),
                fragmento: f.orden,
                titulo: f.titulo,
                tematica: None,
                enlace: None,
                contenido: f.texto,
            })
            .collect())
    }

    /// Marca la fuente como usada por la marca en la biblioteca. Un id de fuente que no es un documento es un error
    /// interno (lo armó este mismo adaptador en `buscar`).
    async fn marcar_usada(
        &self,
        empresa: EmpresaId,
        marca: MarcaId,
        fuente_id: &str,
    ) -> Result<(), ErrorAlmacen> {
        let documento = Uuid::parse_str(fuente_id).map_err(|_| {
            ErrorAlmacen::Interno("el id de la fuente no es un documento de la biblioteca".into())
        })?;
        self.biblioteca.marcar_usado(empresa, marca, documento).await
    }
}
