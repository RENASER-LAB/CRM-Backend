//! El troceo de un documento en fragmentos (spec 025, 025-R2): puro y determinista, con la biblioteca estándar (Rig 0.47.2
//! no trae un partidor de texto). Cada fragmento tiene a lo sumo `objetivo` caracteres, se corta de preferencia en un
//! párrafo, luego en una oración y luego en un espacio, nunca en medio de un carácter, y el siguiente repite hasta `solape`
//! caracteres del anterior empezando en una palabra entera. Lo usa [`crate::NuevoDocumento::validar`].

/// Cuántos caracteres tiene como máximo un documento (Q11).
pub const MAX_CARACTERES_DOCUMENTO: usize = 500_000;

/// El tamaño y el solape de los fragmentos. El solape es menor que la mitad del objetivo: así cada corte avanza.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ConfigTroceo {
    objetivo: usize,
    solape: usize,
}

impl ConfigTroceo {
    /// Unos 1000 caracteres por fragmento con 150 de solape (Q11).
    pub const POR_DEFECTO: Self = Self {
        objetivo: 1000,
        solape: 150,
    };

    /// Un tamaño propio: `objetivo` entre 2 y 20 000 (el tope del CHECK de la base) y `solape` menor que la mitad del
    /// objetivo. `None` si no se cumple.
    pub const fn nueva(objetivo: usize, solape: usize) -> Option<Self> {
        if objetivo < 2 || objetivo > 20_000 || solape > (objetivo - 1) / 2 {
            return None;
        }
        Some(Self { objetivo, solape })
    }

    /// Cuántos caracteres tiene como máximo un fragmento.
    pub const fn objetivo(self) -> usize {
        self.objetivo
    }
}

/// Por qué un texto no se puede trocear.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum ErrorTexto {
    #[error("el texto está vacío")]
    Vacio,
    #[error("el texto tiene caracteres de control")]
    CaracteresDeControl,
    #[error("el texto pasa de {MAX_CARACTERES_DOCUMENTO} caracteres")]
    MuyLargo,
}

/// Parte `texto` en fragmentos con `config`. Primero lo normaliza ([`normalizar`]); los fragmentos salen en orden y sin
/// espacios en los bordes, ninguno vacío y ninguno más largo que el objetivo.
pub fn trocear(texto: &str, config: ConfigTroceo) -> Result<Vec<String>, ErrorTexto> {
    let normal = normalizar(texto)?;
    Ok(rangos(&normal, config)
        .into_iter()
        .map(|(inicio, fin)| normal[inicio..fin].trim().to_owned())
        .collect())
}

/// Los saltos de línea `\r\n` y `\r` pasan a `\n` y se quitan los espacios de los bordes. Rechaza el texto vacío, el que
/// tiene caracteres de control (menos `\n` y `\t`) y el que pasa de [`MAX_CARACTERES_DOCUMENTO`].
pub fn normalizar(texto: &str) -> Result<String, ErrorTexto> {
    let normal = texto.replace("\r\n", "\n").replace('\r', "\n");
    if normal.chars().any(|c| c.is_control() && c != '\n' && c != '\t') {
        return Err(ErrorTexto::CaracteresDeControl);
    }
    let normal = normal.trim();
    if normal.is_empty() {
        return Err(ErrorTexto::Vacio);
    }
    if normal.chars().count() > MAX_CARACTERES_DOCUMENTO {
        return Err(ErrorTexto::MuyLargo);
    }
    Ok(normal.to_owned())
}

/// Los fragmentos como rangos de bytes del texto ya normalizado: el primero empieza en 0, el último termina al final,
/// cada uno empieza antes de que termine el anterior (el solape) y después de que empezó. Lo usa [`trocear`].
fn rangos(normal: &str, config: ConfigTroceo) -> Vec<(usize, usize)> {
    let letras: Vec<(usize, char)> = normal.char_indices().collect();
    let byte = |i: usize| letras.get(i).map_or(normal.len(), |(b, _)| *b);
    let mut rangos = Vec::new();
    let mut inicio = 0;
    while letras.len() - inicio > config.objetivo {
        let corte = mejor_corte(&letras, inicio, config.objetivo);
        rangos.push((byte(inicio), byte(corte)));
        inicio = siguiente_inicio(&letras, inicio, corte, config.solape);
    }
    rangos.push((byte(inicio), normal.len()));
    rangos
}

/// Dónde se corta el fragmento que empieza en `inicio` (índice de carácter, exclusivo): entre la mitad y el objetivo, el
/// último fin de párrafo; si no hay, el último fin de oración; si no, el último espacio; y si no hay ninguno, justo en el
/// objetivo. Lo usa [`rangos`].
fn mejor_corte(letras: &[(usize, char)], inicio: usize, objetivo: usize) -> usize {
    let c = |i: usize| letras[i].1;
    let parrafo = |i: usize| i >= 2 && c(i - 1) == '\n' && c(i - 2) == '\n';
    let oracion = |i: usize| i >= 2 && c(i - 1).is_whitespace() && matches!(c(i - 2), '.' | '?' | '!' | '\n');
    let espacio = |i: usize| c(i - 1).is_whitespace();
    let fin = inicio + objetivo;
    let minimo = inicio + objetivo / 2;
    let reglas: [&dyn Fn(usize) -> bool; 3] = [&parrafo, &oracion, &espacio];
    reglas
        .iter()
        .find_map(|regla| (minimo + 1..=fin).rev().find(|&i| regla(i)))
        .unwrap_or(fin)
}

/// Dónde empieza el fragmento que sigue a `corte`: unos `solape` caracteres antes, adelantado hasta el inicio de una palabra
/// (sin pasar del corte) y sin espacios al comienzo. Siempre después de `inicio`, así el troceo avanza. Lo usa [`rangos`].
fn siguiente_inicio(letras: &[(usize, char)], inicio: usize, corte: usize, solape: usize) -> usize {
    let c = |i: usize| letras[i].1;
    let mut s = corte.saturating_sub(solape).max(inicio + 1);
    while s < corte && !(c(s - 1).is_whitespace() && !c(s).is_whitespace()) {
        s += 1;
    }
    while s < letras.len() && c(s).is_whitespace() {
        s += 1;
    }
    s
}

#[cfg(test)]
mod pruebas {
    use super::*;

    /// Prepara tamaños pequeños para comprobar los cortes de `trocear`.
    fn config(objetivo: usize, solape: usize) -> ConfigTroceo {
        ConfigTroceo::nueva(objetivo, solape).unwrap()
    }

    /// Un texto largo con párrafos, oraciones, tildes y emojis (varios bytes por carácter).
    fn texto_largo() -> String {
        let mut t = String::new();
        for p in 0..40 {
            for o in 0..6 {
                t.push_str(&format!(
                    "Párrafo {p}, oración {o}: la mañana del niño 🌱 trae ñandúes y canción. "
                ));
            }
            t.push_str("\n\n");
        }
        t
    }

    #[test]
    fn un_texto_corto_es_un_solo_fragmento() {
        // Aceptación: 025-R2
        assert_eq!(
            trocear("  Hola, mundo.  ", ConfigTroceo::POR_DEFECTO),
            Ok(vec!["Hola, mundo.".to_owned()])
        );
    }

    #[test]
    fn el_troceo_es_determinista_y_ningun_fragmento_queda_vacio_ni_pasa_el_objetivo() {
        // Aceptación: 025-R2
        let texto = texto_largo();
        let a = trocear(&texto, ConfigTroceo::POR_DEFECTO).unwrap();
        let b = trocear(&texto, ConfigTroceo::POR_DEFECTO).unwrap();
        assert_eq!(a, b, "el mismo texto da los mismos fragmentos");
        assert!(a.len() > 5);
        for f in &a {
            assert!(!f.trim().is_empty());
            assert!(f.chars().count() <= 1000, "{} caracteres", f.chars().count());
        }
    }

    #[test]
    fn los_rangos_cubren_todo_el_texto_en_orden_y_con_solape() {
        // Aceptación: 025-R2
        let texto = normalizar(&texto_largo()).unwrap();
        let r = rangos(&texto, ConfigTroceo::POR_DEFECTO);
        assert_eq!(r.first().unwrap().0, 0);
        assert_eq!(r.last().unwrap().1, texto.len());
        for par in r.windows(2) {
            assert!(par[1].0 > par[0].0, "avanza");
            assert!(par[1].0 < par[0].1, "con solape y sin huecos: {par:?}");
        }
        // Quitando el solape, la unión es el texto.
        let mut unido = String::new();
        let mut hasta = 0;
        for (inicio, fin) in r {
            unido.push_str(&texto[hasta.max(inicio)..fin]);
            hasta = fin;
        }
        assert_eq!(unido, texto);
    }

    #[test]
    fn se_corta_en_el_parrafo_antes_que_en_la_oracion() {
        let texto = format!("{}. y más.\n\n{}", "a".repeat(55), "b ".repeat(40));
        let f = trocear(&texto, config(80, 10)).unwrap();
        assert_eq!(f[0], format!("{}. y más.", "a".repeat(55)));
    }

    #[test]
    fn una_palabra_mas_larga_que_el_objetivo_se_corta_sin_partir_un_caracter() {
        let texto = "ñ".repeat(250);
        let f = trocear(&texto, config(100, 20)).unwrap();
        assert!(f.len() >= 3);
        assert!(f.iter().all(|x| x.chars().count() <= 100));
        assert!(f.iter().all(|x| x.chars().all(|c| c == 'ñ')));
        assert_eq!(f.iter().map(|x| x.chars().count()).sum::<usize>(), 250);
    }

    #[test]
    fn el_texto_vacio_o_de_espacios_se_rechaza() {
        // Aceptación: 025-R2
        assert_eq!(trocear("", ConfigTroceo::POR_DEFECTO), Err(ErrorTexto::Vacio));
        assert_eq!(
            trocear(" \n\t \r\n ", ConfigTroceo::POR_DEFECTO),
            Err(ErrorTexto::Vacio)
        );
    }

    #[test]
    fn los_caracteres_de_control_se_rechazan_menos_el_salto_y_el_tabulador() {
        // Seguridad: un documento con caracteres de control no entra (025-R10).
        for malo in ["hola\u{0}mundo", "a\u{1b}[31mrojo", "x\u{7f}y", "fin\u{85}"] {
            assert_eq!(
                trocear(malo, ConfigTroceo::POR_DEFECTO),
                Err(ErrorTexto::CaracteresDeControl),
                "{malo:?}"
            );
        }
        assert!(trocear("a\tb\r\nc", ConfigTroceo::POR_DEFECTO).is_ok());
        assert_eq!(normalizar("a\r\nb\rc"), Ok("a\nb\nc".to_owned()));
    }

    #[test]
    fn un_texto_que_pasa_el_tope_se_rechaza() {
        // Aceptación: 025-R12
        let largo = "a ".repeat(MAX_CARACTERES_DOCUMENTO / 2 + 1);
        assert_eq!(
            trocear(&largo, ConfigTroceo::POR_DEFECTO),
            Err(ErrorTexto::MuyLargo)
        );
    }

    #[test]
    fn la_configuracion_exige_un_solape_menor_que_la_mitad() {
        assert!(ConfigTroceo::nueva(1000, 150).is_some());
        assert!(ConfigTroceo::nueva(100, 50).is_none());
        assert!(ConfigTroceo::nueva(101, 50).is_some());
        assert!(ConfigTroceo::nueva(100, usize::MAX).is_none());
        assert!(ConfigTroceo::nueva(1, 0).is_none());
        assert!(ConfigTroceo::nueva(20_001, 10).is_none());
        assert_eq!(ConfigTroceo::POR_DEFECTO.objetivo(), 1000);
    }
}
