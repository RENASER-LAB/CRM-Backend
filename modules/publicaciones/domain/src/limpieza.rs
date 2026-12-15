//! Texto público sin códigos internos: `cleanPublic` de n8n (`build_workflows.py:2418-2427`). Quita «día 06 -»,
//! «fila 212», «fase II:» y los títulos de clase gritados en mayúsculas antes de guardar caption, gancho, CTA y el
//! texto de cada lámina. n8n lo hace con siete expresiones regulares; el proyecto no tiene el crate `regex`, así que
//! cada una se escribió como una pequeña función sobre `&[char]` con el mismo significado (las palabras son solo
//! ASCII, como `\b` de JavaScript sin bandera `u`). Lo usan [`crate::Caption`] y quien guarda las láminas.

use crate::patron::{
    Texto, alguna, borde, desde, digitos, espacio_opcional, espacios, lit, lit_exacto, minus, numero,
    reemplazar,
};
use crate::texto::es_palabra_ascii;

/// «en el día 12, «…»» pasa a «En la clase «…»» (`:2419`): `\ben\s+(?:el\s+)?d[ií]a\s?0*\d{1,3}\s*,?\s*(?=[«"“])`.
fn en_el_dia(t: Texto<'_>, i: usize) -> Option<(usize, String)> {
    if !borde(t, i) {
        return None;
    }
    let tras_en = lit(t, i, "en")?;
    let inicio = espacios(t, tras_en);
    if inicio == tras_en {
        return None;
    }
    let con_el = lit(t, inicio, "el").and_then(|p| {
        let q = espacios(t, p);
        (q > p).then_some(q)
    });
    [con_el, Some(inicio)]
        .into_iter()
        .flatten()
        .find_map(|j| cola_en_el_dia(t, j))
        .map(|fin| (fin, "En la clase ".to_owned()))
}

/// Lo que sigue a «en [el] »: `día`, número, coma opcional y una comilla que sigue sin consumirse.
fn cola_en_el_dia(t: Texto<'_>, j: usize) -> Option<usize> {
    let j = alguna(t, j, &["dia", "día"])?;
    let j = numero(t, espacio_opcional(t, j))?;
    let j = espacios(t, j);
    let j = if t.get(j) == Some(&',') { j + 1 } else { j };
    let j = espacios(t, j);
    matches!(t.get(j), Some('«' | '"' | '“')).then_some(j)
}

/// «Día 06 - », «Fila 212: », «Módulo 3 · » se quitan (`:2420`):
/// `\b(?:d[ií]a|fila|clase|m[oó]dulo)\s?0*\d{1,3}\s*[-–:·]\s*`.
fn dia_con_separador(t: Texto<'_>, i: usize) -> Option<(usize, String)> {
    if !borde(t, i) {
        return None;
    }
    let j = alguna(t, i, &["dia", "día", "fila", "clase", "modulo", "módulo"])?;
    let j = numero(t, espacio_opcional(t, j))?;
    let j = espacios(t, j);
    matches!(t.get(j), Some('-' | '–' | ':' | '·')).then_some((espacios(t, j + 1), String::new()))
}

/// «DIA 12, » en mayúsculas se quita (`:2421`, sí distingue mayúsculas): `\b(?:DIA|DÍA)\s?\d{1,3}\b\s*,?\s*`.
fn dia_en_mayusculas(t: Texto<'_>, i: usize) -> Option<(usize, String)> {
    if !borde(t, i) {
        return None;
    }
    let j = lit_exacto(t, i, "DIA").or_else(|| lit_exacto(t, i, "DÍA"))?;
    let (fin, n) = digitos(t, espacio_opcional(t, j));
    let termina_bien = !t.get(fin).is_some_and(|c| es_palabra_ascii(*c));
    if !(1..=3).contains(&n) || !termina_bien {
        return None;
    }
    let j = espacios(t, fin);
    let j = if t.get(j) == Some(&',') { j + 1 } else { j };
    Some((espacios(t, j), String::new()))
}

/// « (fila 12)», « (Excel…)», « (día 3)» se quitan con el espacio que los precede (`:2422`):
/// `\s?\(\s*(?:fila|excel|archivo|d[ií]a|clase|m[oó]dulo)\b[^)]*\)`.
fn parentesis_interno(t: Texto<'_>, i: usize) -> Option<(usize, String)> {
    let abre = espacio_opcional(t, i);
    if t.get(abre) != Some(&'(') {
        return None;
    }
    let j = espacios(t, abre + 1);
    let j = alguna(
        t,
        j,
        &[
            "fila", "excel", "archivo", "dia", "día", "clase", "modulo", "módulo",
        ],
    )?;
    if !borde(t, j) {
        return None;
    }
    let cierra = desde(t, j).iter().position(|c| *c == ')')?;
    Some((j + cierra + 1, String::new()))
}

/// «TÍTULO DE LA CLASE» entre comillas angulares pasa a «Título de la clase» (`:2423-2424`): solo si el texto no
/// tiene minúsculas y trae tres mayúsculas seguidas; el largo va de 6 a 120 caracteres.
fn titulo_gritado(t: Texto<'_>, i: usize) -> Option<(usize, String)> {
    if t.get(i) != Some(&'«') {
        return None;
    }
    let largo = desde(t, i + 1).iter().position(|c| *c == '»')?;
    if !(6..=120).contains(&largo) {
        return None;
    }
    let fin = i + 1 + largo + 1;
    let q: String = t.get(i + 1..fin - 1)?.iter().collect();
    let seguidas = q
        .chars()
        .map(|c| "ABCDEFGHIJKLMNOPQRSTUVWXYZÁÉÍÓÚÑ".contains(c))
        .collect::<Vec<_>>()
        .windows(3)
        .any(|w| w.iter().all(|x| *x));
    if q.to_uppercase() != q || !seguidas {
        return Some((fin, t.get(i..fin)?.iter().collect()));
    }
    let mut letras = q.chars();
    let primera = letras.next()?;
    let resto = letras.as_str().to_lowercase();
    Some((fin, format!("«{primera}{resto}»")))
}

/// «Fase II (Cimientos): » se quita (`:2425`): `\bfase\s+[ivx\d]+\s*(?:\([^)]*\))?\s*[:·-]\s*`.
fn fase(t: Texto<'_>, i: usize) -> Option<(usize, String)> {
    if !borde(t, i) {
        return None;
    }
    let j = lit(t, i, "fase")?;
    let k = espacios(t, j);
    if k == j {
        return None;
    }
    let fin_id = k + desde(t, k)
        .iter()
        .take_while(|c| matches!(minus(**c), 'i' | 'v' | 'x') || c.is_ascii_digit())
        .count();
    if fin_id == k {
        return None;
    }
    let j = espacios(t, fin_id);
    let con_grupo = (t.get(j) == Some(&'(')).then(|| {
        desde(t, j)
            .iter()
            .position(|c| *c == ')')
            .map(|p| espacios(t, j + p + 1))
    });
    [con_grupo.flatten(), Some(j)]
        .into_iter()
        .flatten()
        .find(|p| matches!(t.get(*p), Some(':' | '·' | '-')))
        .map(|p| (espacios(t, p + 1), String::new()))
}

/// Deja el texto listo para publicar (`cleanPublic`): aplica las seis limpiezas en orden, junta espacios y tabs
/// repetidos, quita el espacio tras un salto de línea, recorta los bordes y pone mayúscula inicial si la primera
/// letra es minúscula. Un texto vacío sigue vacío.
pub fn limpiar_texto_publico(texto: &str) -> String {
    let t = reemplazar(texto, en_el_dia);
    let t = reemplazar(&t, dia_con_separador);
    let t = reemplazar(&t, dia_en_mayusculas);
    let t = reemplazar(&t, parentesis_interno);
    let t = reemplazar(&t, titulo_gritado);
    let t = reemplazar(&t, fase);
    let t = reemplazar(&t, |t, i| {
        let n = desde(t, i)
            .iter()
            .take_while(|c| **c == ' ' || **c == '\t')
            .count();
        (n >= 2).then(|| (i + n, " ".to_owned()))
    });
    let t = t.replace("\n ", "\n");
    let t = t.trim();
    let mut letras = t.chars();
    match letras.next() {
        Some(c) if "abcdefghijklmnopqrstuvwxyzáéíóúñ".contains(c) => {
            c.to_uppercase().chain(letras).collect()
        }
        _ => t.to_owned(),
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn en_el_dia_con_cita_pasa_a_en_la_clase() {
        assert_eq!(
            limpiar_texto_publico("En el día 12, «La regla del 20%» te cambia la forma de cobrar."),
            "En la clase «La regla del 20%» te cambia la forma de cobrar."
        );
        assert_eq!(
            limpiar_texto_publico("en dia 3 \"Costos fijos\" explica todo"),
            "En la clase \"Costos fijos\" explica todo"
        );
    }

    #[test]
    fn en_el_dia_sin_cita_no_se_toca() {
        assert_eq!(
            limpiar_texto_publico("En el día 12 vamos a ver costos"),
            "En el día 12 vamos a ver costos"
        );
    }

    #[test]
    fn quita_el_codigo_de_dia_fila_o_modulo_con_su_separador() {
        assert_eq!(
            limpiar_texto_publico("Día 06 - Cómo fijar tu precio"),
            "Cómo fijar tu precio"
        );
        assert_eq!(
            limpiar_texto_publico("Fila 212: ventas sin descuentos"),
            "Ventas sin descuentos"
        );
        assert_eq!(limpiar_texto_publico("Módulo 3 · Flujo de caja"), "Flujo de caja");
        assert_eq!(limpiar_texto_publico("DIA007 – margen"), "Margen");
    }

    #[test]
    fn no_toca_dia_ni_clase_sin_numero_ni_separador() {
        assert_eq!(
            limpiar_texto_publico("Aprende en 3 clases"),
            "Aprende en 3 clases"
        );
        assert_eq!(limpiar_texto_publico("Cada día 5 minutos"), "Cada día 5 minutos");
        assert_eq!(limpiar_texto_publico("Día 1234 - raro"), "Día 1234 - raro");
    }

    #[test]
    fn quita_dia_en_mayusculas_con_coma() {
        assert_eq!(
            limpiar_texto_publico("DÍA 12, el precio justo"),
            "El precio justo"
        );
        assert_eq!(limpiar_texto_publico("DIA 5 , ordena tu caja"), "Ordena tu caja");
    }

    #[test]
    fn dia_en_mayusculas_exige_borde_tras_el_numero() {
        assert_eq!(limpiar_texto_publico("DIA12abc"), "DIA12abc");
        assert_eq!(limpiar_texto_publico("DIA 1234"), "DIA 1234");
    }

    #[test]
    fn quita_parentesis_internos_con_su_espacio() {
        assert_eq!(
            limpiar_texto_publico("Mira esto (Fila 212) ahora"),
            "Mira esto ahora"
        );
        assert_eq!(
            limpiar_texto_publico("Cobra mejor (excel de costos)."),
            "Cobra mejor."
        );
        assert_eq!(limpiar_texto_publico("Cobra ( módulo 4 )"), "Cobra");
    }

    #[test]
    fn deja_los_parentesis_normales() {
        assert_eq!(
            limpiar_texto_publico("Cobra (sin miedo) y archivos (adjuntos)"),
            "Cobra (sin miedo) y archivos (adjuntos)"
        );
        assert_eq!(
            limpiar_texto_publico("Mira (excelente idea)"),
            "Mira (excelente idea)"
        );
    }

    #[test]
    fn titulos_gritados_pasan_a_minusculas_menos_la_primera() {
        assert_eq!(
            limpiar_texto_publico("Lo vimos en «FLUJO DE CAJA PARA PYMES» ayer"),
            "Lo vimos en «Flujo de caja para pymes» ayer"
        );
        assert_eq!(
            limpiar_texto_publico("«ÁNIMO EMPRENDEDOR»"),
            "«Ánimo emprendedor»"
        );
    }

    #[test]
    fn titulos_cortos_o_con_minusculas_no_se_tocan() {
        assert_eq!(limpiar_texto_publico("Dijo «SÍ» claro"), "Dijo «SÍ» claro");
        assert_eq!(
            limpiar_texto_publico("Dijo «Flujo de Caja» claro"),
            "Dijo «Flujo de Caja» claro"
        );
        assert_eq!(
            limpiar_texto_publico("Dijo «AB CD EF 12» claro"),
            "Dijo «AB CD EF 12» claro"
        );
    }

    #[test]
    fn quita_la_fase_con_su_nombre_opcional() {
        assert_eq!(
            limpiar_texto_publico("Fase II (Cimientos): organiza tus cuentas"),
            "Organiza tus cuentas"
        );
        assert_eq!(limpiar_texto_publico("Fase 3 - vende más"), "Vende más");
        assert_eq!(
            limpiar_texto_publico("La fase inicial importa"),
            "La fase inicial importa"
        );
    }

    #[test]
    fn junta_espacios_recorta_y_capitaliza() {
        assert_eq!(
            limpiar_texto_publico("  hola   mundo\t\tigual \n  fin  "),
            "Hola mundo igual \nfin"
        );
        assert_eq!(limpiar_texto_publico("ñandú rápido"), "Ñandú rápido");
        assert_eq!(limpiar_texto_publico(""), "");
    }

    #[test]
    fn el_resultado_no_cambia_si_se_limpia_dos_veces() {
        let una = limpiar_texto_publico("Día 06 - «COSTOS FIJOS Y VARIABLES» (Fila 8)  explicados");
        assert_eq!(una, "«Costos fijos y variables» explicados");
        assert_eq!(limpiar_texto_publico(&una), una);
    }

    /// Casos límite comparados con la salida real de `cleanPublic` ejecutada en Node 22 con el código de n8n.
    #[test]
    fn casos_limite_dan_lo_mismo_que_el_codigo_de_n8n() {
        assert_eq!(limpiar_texto_publico("Día 0 - cero"), "Cero");
        assert_eq!(limpiar_texto_publico("clase 000: x"), "X");
        assert_eq!(
            limpiar_texto_publico("en el día 5«Texto largo»"),
            "En la clase «Texto largo»"
        );
        // Con tres espacios entre «día» y el número la expresión original no coincide.
        assert_eq!(
            limpiar_texto_publico("En   el   día   5 ,  «abc defg»"),
            "En el día 5 , «abc defg»"
        );
    }
}
