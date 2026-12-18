//! Puerto de salida de la biblioteca de transcripciones propias: la búsqueda de fragmentos candidatos para la
//! investigación (WF-05 de n8n). La búsqueda es determinista (texto completo de PostgreSQL); el modelo elige el fragmento y
//! el código comprueba la cita. Lo implementa la pieza de biblioteca (spec 012, T7); aquí solo está el contrato, que el
//! arnés prueba con un doble. Lo usa `producir` en el carrusel.

use kernel::{EmpresaId, ErrorAlmacen, MarcaId, UsuarioId};
use std::future::Future;

/// Un pasaje de la biblioteca que la búsqueda devolvió, con la fuente de la que sale.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FuenteCandidata {
    /// Id de la fuente (la transcripción), como texto: varios pasajes pueden ser de la misma.
    pub fuente_id: String,
    /// La posición del pasaje dentro de su fuente; con `fuente_id` lo identifica.
    pub fragmento: i32,
    pub titulo: String,
    pub tematica: Option<String>,
    /// Enlace al video o audio de origen, si lo hay.
    pub enlace: Option<String>,
    /// El texto literal del pasaje.
    pub contenido: String,
}

/// Buscar pasajes de la biblioteca para un tema.
pub trait BuscarFuentes: Send + Sync {
    /// Hasta unos pocos pasajes candidatos para el tema y el brief de la marca, sin las fuentes que la marca ya publicó.
    /// Vacío si nada coincide. Solo de los documentos que se entregan al rol de `solicitado_por`, la persona que pidió la
    /// publicación y en cuyo nombre trabaja el agente (spec 025, Q8).
    fn buscar(
        &self,
        empresa: EmpresaId,
        solicitado_por: UsuarioId,
        marca: MarcaId,
        tema: &str,
        brief: Option<&str>,
    ) -> impl Future<Output = Result<Vec<FuenteCandidata>, ErrorAlmacen>> + Send;

    /// Marca la fuente como ya usada por la marca: la búsqueda deja de devolvérsela a ESA marca (una fuente ya publicada no
    /// se repite en la misma cuenta) y sigue disponible para las demás. Repetirlo no cambia nada. Lo llama el arnés después
    /// de dejar la publicación por aprobar.
    fn marcar_usada(
        &self,
        empresa: EmpresaId,
        marca: MarcaId,
        fuente_id: &str,
    ) -> impl Future<Output = Result<(), ErrorAlmacen>> + Send;
}
