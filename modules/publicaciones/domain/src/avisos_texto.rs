//! Avisos de texto que n8n deja al parsear lo que escribió el modelo (`build_workflows.py:724-733`, `:6610`):
//! promesas prohibidas, marcadores `[COMPLETAR` sin llenar y caption más largo que el tope de la red. Devuelven un
//! [`Aviso`] y no bloquean. Los usan el parseo del carrusel, de la imagen y del flyer, junto con [`crate::Caption`].

use crate::aviso::Aviso;
use crate::red::ReglaRed;
use crate::texto::largo;

/// Verdadero si algún texto promete lo que la marca no puede prometer: `/garantizad|100\s?%|hazte rico|sin
/// esfuerzo|dinero f[aá]cil/i` (`:724`, `:6610`). Se revisan juntos, separados por un espacio, como en n8n.
pub fn hay_promesa_prohibida(textos: &[&str]) -> bool {
    let t = textos.join(" ").to_lowercase();
    [
        "garantizad",
        "hazte rico",
        "sin esfuerzo",
        "dinero fácil",
        "dinero facil",
    ]
    .iter()
    .any(|p| t.contains(p))
        || cien_por_ciento(&t)
}

/// `100\s?%`: «100%» o «100 %».
fn cien_por_ciento(texto: &str) -> bool {
    texto.match_indices("100").any(|(i, cien)| {
        let mut resto = texto[i + cien.len()..].chars();
        match resto.next() {
            Some('%') => true,
            Some(c) if c.is_whitespace() => resto.next() == Some('%'),
            _ => false,
        }
    })
}

/// Aviso si hay una promesa prohibida en gancho, caption (y subtítulo en el flyer) (`:732`, `:6620`).
pub fn avisar_promesa_prohibida(textos: &[&str]) -> Option<Aviso> {
    hay_promesa_prohibida(textos).then_some(Aviso::PromesaNoPermitida)
}

/// Aviso si quedó un marcador `[COMPLETAR` en gancho, caption o CTA (`:733`); ignora mayúsculas.
pub fn avisar_datos_por_completar(textos: &[&str]) -> Option<Aviso> {
    textos
        .join(" ")
        .to_lowercase()
        .contains("[completar")
        .then_some(Aviso::FaltanDatosPorCompletar)
}

/// Aviso si el caption que dio el modelo pasa del tope de la red (`:731`). Se mide antes de agregar los hashtags,
/// como n8n al parsear; el texto final se mide con [`Caption::excede`].
pub fn avisar_largo(caption: &str, regla: &ReglaRed) -> Option<Aviso> {
    (largo(caption) > regla.max_caracteres()).then_some(Aviso::CaptionSuperaLimite {
        max: regla.max_caracteres(),
    })
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use crate::red::Plataforma;

    fn regla(max_caracteres: usize) -> ReglaRed {
        ReglaRed::nueva(Plataforma::Instagram, 10, max_caracteres).unwrap()
    }

    #[test]
    fn detecta_promesas_prohibidas() {
        assert!(hay_promesa_prohibida(&["Resultados garantizados en 30 días"]));
        assert!(hay_promesa_prohibida(&["Éxito 100% seguro"]));
        assert!(hay_promesa_prohibida(&["Éxito 100 % seguro"]));
        assert!(hay_promesa_prohibida(&["Hazte Rico sin salir de casa"]));
        assert!(hay_promesa_prohibida(&["Ganas SIN ESFUERZO"]));
        assert!(hay_promesa_prohibida(&["Dinero fácil", ""]));
        assert!(hay_promesa_prohibida(&["Dinero FACIL"]));
        assert!(hay_promesa_prohibida(&["más de 100", "% de descuento"]));
    }

    #[test]
    fn no_confunde_textos_normales_con_promesas() {
        assert!(!hay_promesa_prohibida(&[
            "Aprende a cobrar mejor",
            "Tiene 100 alumnos"
        ]));
        assert!(!hay_promesa_prohibida(&["Descuento del 10%"]));
        assert_eq!(avisar_promesa_prohibida(&["Calcula tu margen"]), None);
        assert_eq!(
            avisar_promesa_prohibida(&["Hazte rico"]),
            Some(Aviso::PromesaNoPermitida)
        );
    }

    #[test]
    fn detecta_el_marcador_completar_sin_importar_mayusculas() {
        assert_eq!(
            avisar_datos_por_completar(&["Inscríbete en [COMPLETAR: enlace]"]),
            Some(Aviso::FaltanDatosPorCompletar)
        );
        assert!(avisar_datos_por_completar(&["x", "[completar fecha]"]).is_some());
        assert_eq!(avisar_datos_por_completar(&["Fecha por confirmar"]), None);
        assert_eq!(avisar_datos_por_completar(&["COMPLETAR sin corchete"]), None);
    }
    #[test]
    fn avisa_si_el_caption_del_modelo_pasa_del_tope() {
        assert_eq!(
            avisar_largo(&"a".repeat(2201), &regla(2200)),
            Some(Aviso::CaptionSuperaLimite { max: 2200 })
        );
        assert_eq!(avisar_largo(&"a".repeat(2200), &regla(2200)), None);
    }
}
