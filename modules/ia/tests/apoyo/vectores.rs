//! Doble que comparten los casos de uso, la base, la API y el E2E de la spec 025.
use ia_domain::{DIMENSION_EMBEDDING, Embedding};

/// Cada palabra suma uno en una dimensión fija. La primera nunca queda en cero, así se puede calcular el coseno.
#[allow(clippy::unwrap_used)]
pub fn vector_de(texto: &str) -> Embedding {
    let mut v = vec![0.0_f32; DIMENSION_EMBEDDING];
    for palabra in texto
        .split(|c: char| !c.is_alphanumeric())
        .filter(|p| !p.is_empty())
    {
        let h = palabra
            .to_lowercase()
            .bytes()
            .fold(7_usize, |h, b| h.wrapping_mul(31).wrapping_add(usize::from(b)));
        v[h % DIMENSION_EMBEDDING] += 1.0;
    }
    v[0] += 0.01;
    Embedding::desde_f32(v).unwrap()
}
