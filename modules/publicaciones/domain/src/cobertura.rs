//! Cuándo el texto ya dice el gancho o el CTA (`_covered`, `_stems` y `_ctaCovered` de n8n,
//! `build_workflows.py:337-351`), para no repetirlos al armar el caption. Los usa [`crate::Caption`].

use crate::texto::para_comparar;
use std::collections::HashSet;

/// `_covered`: el texto ya dice la idea si al menos el 75 % de las palabras de más de 3 letras del gancho o CTA están
/// en él (comparando sin tildes ni signos).
pub(crate) fn cubierto(buscado: &str, pajar: &str) -> bool {
    let palabras: Vec<String> = para_comparar(buscado)
        .split(' ')
        .filter(|x| x.chars().count() > 3)
        .map(str::to_owned)
        .collect();
    let pajar = format!(" {} ", para_comparar(pajar));
    let dentro = palabras
        .iter()
        .filter(|p| pajar.contains(&format!(" {p} ")))
        .count();
    !palabras.is_empty() && dentro * 4 >= palabras.len() * 3
}

/// Raíces de 5 letras de las palabras de más de 3 letras (`_stems`).
fn raices(texto: &str) -> Vec<String> {
    para_comparar(texto)
        .split(' ')
        .filter(|x| x.chars().count() > 3)
        .map(|x| x.chars().take(5).collect())
        .collect()
}

/// `_ctaCovered`: el CTA ya está si [`cubierto`], o si el verbo principal (la primera raíz) aparece en el cierre y al
/// menos la mitad de sus raíces también («Guarda… envíaselas» ≈ «Guárdalo y envíaselo»).
pub(crate) fn cta_cubierto(cta: &str, cierre: &str) -> bool {
    if cubierto(cta, cierre) {
        return true;
    }
    let del_cta = raices(cta);
    let del_cierre: HashSet<String> = raices(cierre).into_iter().collect();
    del_cta.first().is_some_and(|p| del_cierre.contains(p))
        && del_cta.iter().filter(|r| del_cierre.contains(*r)).count() * 2 >= del_cta.len()
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn el_gancho_se_da_por_dicho_si_el_texto_trae_el_75_por_ciento_de_sus_palabras() {
        assert!(cubierto(
            "¿Sabes cuánto te cuesta cada venta?",
            "¿Sabes cuánto te cuesta realmente cada venta?"
        ));
        assert!(!cubierto(
            "Cobrar poco te cuesta clientes",
            "Tu precio dice quién eres."
        ));
    }

    #[test]
    fn sin_palabras_de_mas_de_tres_letras_nada_se_da_por_dicho() {
        assert!(!cubierto("Sí, ya", "Sí, ya está"));
        assert!(!cubierto("", "cualquier cosa"));
    }

    #[test]
    fn el_cta_se_reconoce_por_la_raiz_del_verbo_y_la_mitad_de_sus_raices() {
        assert!(cta_cubierto(
            "Guarda este post y compártelo",
            "Guárdalo y compártelo con tu equipo"
        ));
        assert!(!cta_cubierto("Agenda tu asesoría", "Revísalo hoy."));
    }

    #[test]
    fn si_el_verbo_principal_no_esta_el_cta_no_se_da_por_dicho() {
        assert!(!cta_cubierto(
            "Inscríbete hoy mismo",
            "Hoy mismo hay cupos para todos"
        ));
    }
}
