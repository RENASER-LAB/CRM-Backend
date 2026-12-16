//! Utilidades de texto que comparten `caption`, `cita`, `flyer` y `limpieza`. Replican lo que hacen las funciones
//! de n8n (`_norm`, `norm`, `squash`) sin agregar crates: la biblioteca estándar no normaliza Unicode, así que las
//! tildes se resuelven con una tabla de letras del español y del latín básico.

/// Largo como lo cuenta JavaScript (`String.length`, unidades UTF-16), para que los topes de n8n (`caption.length >
/// 2200`, `c.value.length > c.max`) den lo mismo aquí. Un emoji cuenta 2.
pub(crate) fn largo(texto: &str) -> usize {
    texto.encode_utf16().count()
}

/// Carácter de palabra de una expresión regular de JavaScript sin bandera `u` (`\w`): solo ASCII, letras, dígitos y `_`.
pub(crate) fn es_palabra_ascii(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

/// Letra sin tilde, como la dejaría NFD quitando las marcas (`̀-ͯ`). Recibe minúsculas; lo demás pasa igual.
fn sin_tilde(c: char) -> char {
    match c {
        'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' => 'a',
        'ç' => 'c',
        'è' | 'é' | 'ê' | 'ë' => 'e',
        'ì' | 'í' | 'î' | 'ï' => 'i',
        'ñ' => 'n',
        'ò' | 'ó' | 'ô' | 'õ' | 'ö' => 'o',
        'ù' | 'ú' | 'û' | 'ü' => 'u',
        'ý' | 'ÿ' => 'y',
        otro => otro,
    }
}

/// Deja un texto que viene de un modelo en una sola línea, sin comillas (rectas ni tipográficas), y lo corta en `maximo`
/// caracteres con «…» si sobra. Es lo que se hace con todo texto no confiable antes de que entre a otro prompt (arquitectura
/// §5): lo usan [`crate::Discrepancia::instruccion`] y [`crate::limpiar_instruccion_del_juez`].
pub(crate) fn en_una_linea_acotada(texto: &str, maximo: usize) -> String {
    let limpio: String = texto
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .filter(|c| !matches!(c, '"' | '“' | '”'))
        .collect();
    let limpio = limpio.split_whitespace().collect::<Vec<_>>().join(" ");
    if limpio.chars().count() <= maximo {
        limpio
    } else {
        format!("{}…", limpio.chars().take(maximo).collect::<String>())
    }
}

/// `_norm` de n8n (`build_workflows.py:337`): minúsculas, sin tildes, todo lo que no sea `a-z`, `0-9` o espacio pasa
/// a espacio y los espacios se juntan. Con ella se comparan el gancho, el CTA y el cierre del caption.
pub(crate) fn para_comparar(texto: &str) -> String {
    let limpio: String = texto
        .to_lowercase()
        .chars()
        .filter(|c| !('\u{300}'..='\u{36f}').contains(c))
        .map(sin_tilde)
        .map(|c| {
            if c.is_ascii_lowercase() || c.is_ascii_digit() {
                c
            } else {
                ' '
            }
        })
        .collect();
    limpio.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// `norm` de la investigación (`:2246`): espacios juntos, sin espacios en los bordes y en minúsculas. Con ella se
/// comprueba que un fragmento aparece en la transcripción.
pub(crate) fn juntar_espacios_y_minusculas(texto: &str) -> String {
    texto
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

/// Marcas combinables y las letras que forman con ella (NFC), para el español: acento, diéresis, grave, circunflejo,
/// tilde y cedilla. Cada fila: la marca, las letras base y las letras compuestas, en el mismo orden.
const COMPOSICIONES: &[(char, &str, &str)] = &[
    ('\u{301}', "aeiouyAEIOUY", "áéíóúýÁÉÍÓÚÝ"),
    ('\u{308}', "aeiouyAEIOUY", "äëïöüÿÄËÏÖÜŸ"),
    ('\u{300}', "aeiouAEIOU", "àèìòùÀÈÌÒÙ"),
    ('\u{302}', "aeiouAEIOU", "âêîôûÂÊÎÔÛ"),
    ('\u{303}', "anoANO", "ãñõÃÑÕ"),
    ('\u{327}', "cC", "çÇ"),
];

/// Junta una letra con su marca combinable en una sola letra, si es una de las del español.
fn componer(base: char, marca: char) -> Option<char> {
    let (_, bases, compuestas) = COMPOSICIONES.iter().find(|(m, _, _)| *m == marca)?;
    let posicion = bases.chars().position(|b| b == base)?;
    compuestas.chars().nth(posicion)
}

/// `squash` de n8n (`:6608`, `:6834`): NFC, sin ningún espacio y en minúsculas. Con ella se comparan los datos
/// críticos del flyer ignorando solo espacios y mayúsculas. El NFC cubre las letras del español.
pub(crate) fn sin_espacios(texto: &str) -> String {
    let mut compuesto: Vec<char> = Vec::with_capacity(texto.len());
    for c in texto.chars() {
        let unida = compuesto.last().and_then(|&b| componer(b, c));
        match unida {
            Some(u) => {
                compuesto.pop();
                compuesto.push(u);
            }
            None => compuesto.push(c),
        }
    }
    compuesto
        .into_iter()
        .filter(|c| !c.is_whitespace())
        .collect::<String>()
        .to_lowercase()
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn largo_cuenta_como_javascript() {
        assert_eq!(largo("Gestión"), 7);
        assert_eq!(largo("hola 😀"), 7);
    }

    #[test]
    fn para_comparar_quita_tildes_signos_y_mayusculas() {
        assert_eq!(
            para_comparar("  ¡Guárdalo,   y ENVÍASELO!  "),
            "guardalo y enviaselo"
        );
        assert_eq!(para_comparar("Año 2026: más ñoño"), "ano 2026 mas nono");
    }

    #[test]
    fn para_comparar_entiende_letras_ya_descompuestas() {
        assert_eq!(para_comparar("cafe\u{301}"), "cafe");
    }

    #[test]
    fn juntar_espacios_respeta_las_tildes() {
        assert_eq!(
            juntar_espacios_y_minusculas("  El  Costo\n de   Gestión "),
            "el costo de gestión"
        );
    }

    #[test]
    fn sin_espacios_ignora_espacios_y_mayusculas_pero_no_las_tildes() {
        assert_eq!(sin_espacios("S/ 150"), "s/150");
        assert_eq!(sin_espacios("Miércoles 17"), "miércoles17");
        assert_ne!(sin_espacios("Miercoles"), sin_espacios("Miércoles"));
    }

    #[test]
    fn sin_espacios_junta_la_tilde_descompuesta_con_su_letra() {
        assert_eq!(sin_espacios("Mie\u{301}rcoles"), sin_espacios("Miércoles"));
        assert_eq!(sin_espacios("An\u{303}o"), sin_espacios("Año"));
    }
}
