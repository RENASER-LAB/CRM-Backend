//! Avisos de los textos del flyer que escribe el modelo (`build_workflows.py:6612-6622`): texto más largo de lo
//! recomendado y enlaces o teléfonos que el sistema debe poner. No bloquean. Se suman a los de `flyer` (largo de los
//! datos críticos, caption sin datos exactos) y a los de `avisos_texto` (promesas) al guardar la publicación.

use crate::aviso::Aviso;
use crate::patron::borde;

/// Máximo de palabras recomendado del kicker (`:6617`).
const PALABRAS_KICKER: usize = 9;
/// Máximo de palabras recomendado del subtítulo (`:6617`).
const PALABRAS_SUBTITULO: usize = 16;
/// Máximo de palabras recomendado de cada viñeta (`:6617`).
const PALABRAS_VINETA: usize = 8;
/// Cuántas viñetas se conservan (`:6613`: `.slice(0, 3)`).
const MAXIMO_VINETAS: usize = 3;

/// `words`: cuenta las palabras separadas por espacios.
fn palabras(texto: &str) -> usize {
    texto.split_whitespace().count()
}

/// Las viñetas del modelo, recortadas, sin vacías y solo las tres primeras (`:6613`). Las usan el aviso de abajo y la
/// especificación del flyer que se le manda a `render`.
pub fn normalizar_vinetas<S: AsRef<str>>(vinetas: &[S]) -> Vec<String> {
    vinetas
        .iter()
        .map(|v| v.as_ref().trim().to_owned())
        .filter(|v| !v.is_empty())
        .take(MAXIMO_VINETAS)
        .collect()
}

/// Aviso si el kicker pasa de 9 palabras, el subtítulo de 16 o alguna viñeta de 8 (`:6617`). Las viñetas deben venir
/// ya normalizadas con [`normalizar_vinetas`].
pub fn avisar_textos_largos(
    kicker: Option<&str>,
    subtitulo: Option<&str>,
    vinetas: &[String],
) -> Option<Aviso> {
    let largo = palabras(kicker.unwrap_or("")) > PALABRAS_KICKER
        || palabras(subtitulo.unwrap_or("")) > PALABRAS_SUBTITULO
        || vinetas.iter().any(|v| palabras(v) > PALABRAS_VINETA);
    largo.then_some(Aviso::TextosDelFlyerLargos)
}

/// `\b\d{3}[\s-]?\d{3}[\s-]?\d{3}\b`: un teléfono de nueve cifras, con espacio o guion opcional entre grupos.
fn hay_telefono(texto: &str) -> bool {
    let t: Vec<char> = texto.chars().collect();
    let tres_cifras = |i: usize| {
        t.get(i..i + 3)
            .is_some_and(|g| g.iter().all(char::is_ascii_digit))
    };
    let separador = |i: usize| i + usize::from(t.get(i).is_some_and(|c| c.is_whitespace() || *c == '-'));
    (0..t.len()).any(|i| {
        if !borde(&t, i) || !tres_cifras(i) {
            return false;
        }
        let j = separador(i + 3);
        if !tres_cifras(j) {
            return false;
        }
        let k = separador(j + 3);
        tres_cifras(k) && borde(&t, k + 3)
    })
}

/// `/https?:\/\/|wa\.me|www\.|<teléfono>/i`: verdadero si algún texto trae un enlace o un teléfono.
fn hay_enlace_o_telefono(textos: &[&str]) -> bool {
    let junto = textos.join(" ");
    let minusculas = junto.to_lowercase();
    ["http://", "https://", "wa.me", "www."]
        .iter()
        .any(|p| minusculas.contains(p))
        || hay_telefono(&junto)
}

/// Aviso si el flyer lleva un destino propio y el texto de publicación, el CTA o el botón traen un enlace o un
/// teléfono (`:6621-6622`): el enlace lo pone el sistema según la cuenta. Sin destino propio no se revisa.
pub fn avisar_enlace_o_telefono(con_destino: bool, textos: &[&str]) -> Option<Aviso> {
    (con_destino && hay_enlace_o_telefono(textos)).then_some(Aviso::EnlaceOTelefonoEnTexto)
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn las_vinetas_se_recortan_y_quedan_tres() {
        let v = normalizar_vinetas(&[
            "  Costos claros ",
            "",
            "   ",
            "Precio justo",
            "Margen sano",
            "Cuarta",
        ]);
        assert_eq!(v, vec!["Costos claros", "Precio justo", "Margen sano"]);
    }

    #[test]
    fn textos_dentro_de_lo_recomendado_no_avisan() {
        let v = normalizar_vinetas(&["Aprende a fijar tu precio"]);
        assert_eq!(
            avisar_textos_largos(Some("Taller presencial en Lima"), Some("Costos claros"), &v),
            None
        );
        assert_eq!(avisar_textos_largos(None, None, &[]), None);
    }

    #[test]
    fn kicker_subtitulo_o_vineta_largos_avisan() {
        let diez = "uno dos tres cuatro cinco seis siete ocho nueve diez";
        let diecisiete = "a b c d e f g h i j k l m n o p q";
        let nueve = "uno dos tres cuatro cinco seis siete ocho nueve";
        assert!(avisar_textos_largos(Some(diez), None, &[]).is_some());
        assert!(avisar_textos_largos(Some(nueve), None, &[]).is_none());
        assert!(avisar_textos_largos(None, Some(diecisiete), &[]).is_some());
        assert!(avisar_textos_largos(None, None, &[nueve.to_owned()]).is_some());
    }

    #[test]
    fn detecta_enlaces_y_telefonos_cuando_el_destino_es_del_sistema() {
        for texto in [
            "Entra a https://renaser.pe/taller",
            "escríbenos a WA.ME/51999999999",
            "mira www.renaser.pe hoy",
            "llama al 987 654 321 ya",
            "llama al 987-654-321",
            "WhatsApp 987654321.",
        ] {
            assert_eq!(
                avisar_enlace_o_telefono(true, &[texto, "", ""]),
                Some(Aviso::EnlaceOTelefonoEnTexto),
                "{texto}"
            );
        }
    }

    #[test]
    fn no_confunde_precios_fechas_ni_numeros_largos_con_telefonos() {
        for texto in [
            "Sábado 17 de enero, S/ 150, 7:00 p. m.",
            "Código 12345678901234",
            "DNI 12345678",
            "2026-01-17",
            "Cupos limitados, inscríbete",
        ] {
            assert_eq!(avisar_enlace_o_telefono(true, &[texto]), None, "{texto}");
        }
    }

    #[test]
    fn sin_destino_propio_no_se_revisa() {
        assert_eq!(
            avisar_enlace_o_telefono(false, &["https://renaser.pe 987654321"]),
            None
        );
    }
}
