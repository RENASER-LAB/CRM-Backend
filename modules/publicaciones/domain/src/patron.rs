//! Piezas mínimas para escribir las expresiones regulares de n8n como funciones sobre `&[char]`: el proyecto no tiene
//! el crate `regex` y no se agrega uno sin aprobación (`no-inventar.md`). Las usa [`crate::limpiar_texto_publico`].
//! Las palabras son solo ASCII y `\b` mira solo ASCII, como en JavaScript sin bandera `u`.

use crate::texto::es_palabra_ascii;

/// Cursor sobre el texto: letras y la posición desde donde se prueba una coincidencia.
pub(crate) type Texto<'a> = &'a [char];

/// Minúscula de un solo carácter, para comparar sin distinguir mayúsculas (bandera `i`).
pub(crate) fn minus(c: char) -> char {
    c.to_lowercase().next().unwrap_or(c)
}

/// Resto del texto desde `i`; vacío si `i` pasa del final.
pub(crate) fn desde(t: Texto<'_>, i: usize) -> Texto<'_> {
    t.get(i..).unwrap_or(&[])
}

/// Si en `i` está `palabra` (sin distinguir mayúsculas), devuelve dónde termina.
pub(crate) fn lit(t: Texto<'_>, i: usize, palabra: &str) -> Option<usize> {
    let mut j = i;
    for esperado in palabra.chars() {
        if minus(*t.get(j)?) != esperado {
            return None;
        }
        j += 1;
    }
    Some(j)
}

/// Igual que [`lit`] pero distinguiendo mayúsculas.
pub(crate) fn lit_exacto(t: Texto<'_>, i: usize, palabra: &str) -> Option<usize> {
    let mut j = i;
    for esperado in palabra.chars() {
        if *t.get(j)? != esperado {
            return None;
        }
        j += 1;
    }
    Some(j)
}

/// La primera de las `opciones` que está en `i` (sin distinguir mayúsculas).
pub(crate) fn alguna(t: Texto<'_>, i: usize, opciones: &[&str]) -> Option<usize> {
    opciones.iter().find_map(|o| lit(t, i, o))
}

/// `\b`: hay borde de palabra en `i` si un lado es de palabra y el otro no.
pub(crate) fn borde(t: Texto<'_>, i: usize) -> bool {
    let antes = i
        .checked_sub(1)
        .and_then(|k| t.get(k))
        .is_some_and(|c| es_palabra_ascii(*c));
    let despues = t.get(i).is_some_and(|c| es_palabra_ascii(*c));
    antes != despues
}

/// `\s*`: salta todos los espacios desde `i`.
pub(crate) fn espacios(t: Texto<'_>, i: usize) -> usize {
    i + desde(t, i).iter().take_while(|c| c.is_whitespace()).count()
}

/// `\s?`: salta un espacio si lo hay.
pub(crate) fn espacio_opcional(t: Texto<'_>, i: usize) -> usize {
    if t.get(i).is_some_and(|c| c.is_whitespace()) {
        i + 1
    } else {
        i
    }
}

/// Corrida de dígitos que empieza en `i`: devuelve dónde termina y cuántos son.
pub(crate) fn digitos(t: Texto<'_>, i: usize) -> (usize, usize) {
    let n = desde(t, i).iter().take_while(|c| c.is_ascii_digit()).count();
    (i + n, n)
}

/// `0*\d{1,3}` seguido de algo que no es dígito: toda la corrida de dígitos, con ceros a la izquierda y hasta tres
/// cifras después de ellos («06», «212», «0007»).
pub(crate) fn numero(t: Texto<'_>, i: usize) -> Option<usize> {
    let (fin, n) = digitos(t, i);
    let cifras = desde(t, i).iter().take(n).skip_while(|c| **c == '0').count();
    (n > 0 && cifras <= 3).then_some(fin)
}

/// Recorre el texto probando `regla` en cada posición, de izquierda a derecha; donde coincide pone el reemplazo y
/// sigue después de lo cubierto (como `replace` con bandera `g`). `regla` devuelve dónde termina y el reemplazo.
pub(crate) fn reemplazar(texto: &str, regla: impl Fn(Texto<'_>, usize) -> Option<(usize, String)>) -> String {
    let t: Vec<char> = texto.chars().collect();
    let mut salida = String::with_capacity(texto.len());
    let mut i = 0;
    while i < t.len() {
        match regla(&t, i) {
            Some((fin, reemplazo)) if fin > i => {
                salida.push_str(&reemplazo);
                i = fin;
            }
            _ => {
                if let Some(c) = t.get(i) {
                    salida.push(*c);
                }
                i += 1;
            }
        }
    }
    salida
}
