//! Subtítulos en formato ASS: pasa las palabras de cada material al tiempo del video final según los cortes, las junta en
//! grupos cortos y arma el documento dentro de la zona segura del formato. [`super::filtros`] lo quema en el video.

use studios_application::ports::outbound::MaterialParaMontar;
use studios_domain::{Corte, Formato};

/// Palabras por grupo como máximo.
const PALABRAS_POR_GRUPO: usize = 4;
/// Caracteres por grupo como máximo (caben en dos renglones dentro de la zona segura).
const CARACTERES_POR_GRUPO: usize = 28;
/// Una pausa más larga que esta corta el grupo.
const PAUSA_MAXIMA_MS: u64 = 500;
/// Largo máximo de una palabra: 24 letras mayúsculas caben en el ancho útil del formato más angosto; lo que pase se recorta.
const LARGO_PALABRA: usize = 24;

/// Un grupo de palabras con su tiempo en el video final.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Linea {
    pub inicio_ms: u64,
    pub fin_ms: u64,
    pub texto: String,
}

/// Neutraliza el texto para el campo de diálogo de ASS: las llaves abren códigos de estilo, la barra invertida escribe
/// `\N` o `\h`, y un salto de línea abriría otra línea del archivo. Se cambian por signos inocuos y se recorta el largo.
pub(crate) fn escapar_ass(texto: &str) -> String {
    let limpio: String = texto
        .chars()
        .map(|c| match c {
            '{' => '(',
            '}' => ')',
            '\\' => '/',
            c if c.is_control() => ' ',
            c => c,
        })
        .take(LARGO_PALABRA)
        .collect();
    limpio.trim().to_owned()
}

/// Las líneas de subtítulo de todo el plan: cada palabra que cae entera dentro de un corte se mueve al instante que tendrá
/// en el video: `inicios_ms[i]` (cuándo empieza el corte `i` en el video final, el mismo tiempo que usa el montaje en
/// [`super::filtros::tramos`]) más su distancia al inicio del corte. Se usa desde [`super::montar`].
pub(crate) fn lineas(cortes: &[Corte], materiales: &[MaterialParaMontar], inicios_ms: &[u64]) -> Vec<Linea> {
    let mut lineas = Vec::new();
    for (corte, desplazamiento) in cortes.iter().zip(inicios_ms) {
        let mut palabras: Vec<(u64, u64, String)> = Vec::new();
        for p in materiales
            .iter()
            .filter(|m| m.id == corte.material)
            .flat_map(|m| &m.palabras)
        {
            let texto = escapar_ass(&p.texto);
            if texto.is_empty()
                || p.inicio_ms < corte.inicio_ms
                || p.fin_ms > corte.fin_ms
                || p.fin_ms <= p.inicio_ms
            {
                continue;
            }
            palabras.push((
                desplazamiento + u64::from(p.inicio_ms - corte.inicio_ms),
                desplazamiento + u64::from(p.fin_ms - corte.inicio_ms),
                texto,
            ));
        }
        lineas.extend(agrupar(palabras));
    }
    lineas
}

/// Junta palabras seguidas en grupos de pocas palabras, cortando por cantidad, por largo y por pausas. Se llama una vez por
/// corte: un cambio de plano siempre abre un grupo nuevo.
fn agrupar(palabras: Vec<(u64, u64, String)>) -> Vec<Linea> {
    let mut grupos: Vec<Linea> = Vec::new();
    let mut cuenta = 0;
    for (inicio, fin, texto) in palabras {
        let cabe = grupos.last().is_some_and(|g| {
            cuenta < PALABRAS_POR_GRUPO
                && g.texto.chars().count() + 1 + texto.chars().count() <= CARACTERES_POR_GRUPO
                && inicio.saturating_sub(g.fin_ms) <= PAUSA_MAXIMA_MS
        });
        if let (true, Some(g)) = (cabe, grupos.last_mut()) {
            g.texto.push(' ');
            g.texto.push_str(&texto);
            g.fin_ms = fin;
            cuenta += 1;
        } else {
            grupos.push(Linea {
                inicio_ms: inicio,
                fin_ms: fin,
                texto,
            });
            cuenta = 1;
        }
    }
    grupos
}

/// Un tiempo en milisegundos como `H:MM:SS.cc` (centésimas), el formato de ASS.
fn tiempo_ass(ms: u64) -> String {
    let cs = ms / 10;
    format!(
        "{}:{:02}:{:02}.{:02}",
        cs / 360_000,
        cs / 6000 % 60,
        cs / 100 % 60,
        cs % 100
    )
}

/// El nombre de la fuente sin las comas ni saltos que romperían la línea de estilo.
fn fuente_segura(fuente: &str) -> String {
    fuente.chars().filter(|c| !c.is_control() && *c != ',').collect()
}

/// El documento ASS completo. Las medidas del guion son las del formato, así los márgenes son píxeles reales: 8 % a los
/// lados y, abajo, 22 % en los formatos altos (donde las redes tapan con sus botones) o 10 % en los demás.
pub(crate) fn documento_ass(lineas: &[Linea], formato: Formato, fuente: &str) -> String {
    let (ancho, alto) = formato.medidas();
    let tamano = ancho.min(alto) / 15;
    let lado = ancho * 8 / 100;
    let abajo = match formato {
        Formato::Vertical | Formato::Retrato => alto * 22 / 100,
        Formato::Cuadrado | Formato::Horizontal => alto * 10 / 100,
    };
    let mut doc = format!(
        "[Script Info]\nScriptType: v4.00+\nPlayResX: {ancho}\nPlayResY: {alto}\nWrapStyle: 0\nScaledBorderAndShadow: yes\n\n\
         [V4+ Styles]\nFormat: Name, Fontname, Fontsize, PrimaryColour, SecondaryColour, OutlineColour, BackColour, Bold, Italic, \
         Underline, StrikeOut, ScaleX, ScaleY, Spacing, Angle, BorderStyle, Outline, Shadow, Alignment, MarginL, MarginR, MarginV, \
         Encoding\nStyle: Principal,{},{tamano},&H00FFFFFF,&H000000FF,&H00000000,&H80000000,-1,0,0,0,100,100,0,0,1,{},1,2,{lado},{lado},{abajo},1\n\n\
         [Events]\nFormat: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\n",
        fuente_segura(fuente),
        tamano / 14 + 2,
    );
    for l in lineas {
        doc.push_str(&format!(
            "Dialogue: 0,{},{},Principal,,0,0,0,,{}\n",
            tiempo_ass(l.inicio_ms),
            tiempo_ass(l.fin_ms),
            l.texto
        ));
    }
    doc
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use studios_domain::Palabra;
    use uuid::Uuid;

    const M: Uuid = Uuid::from_u128(7);

    /// Una palabra de prueba.
    fn p(texto: &str, i: u32, f: u32) -> Palabra {
        Palabra {
            texto: texto.into(),
            inicio_ms: i,
            fin_ms: f,
        }
    }

    /// El material de prueba con las palabras dadas.
    fn material(palabras: Vec<Palabra>) -> MaterialParaMontar {
        MaterialParaMontar {
            id: M,
            ruta: "/x.mp4".into(),
            duracion_ms: 60_000,
            palabras,
        }
    }

    /// Un corte del material de prueba.
    fn corte(i: u32, f: u32, g: bool) -> Corte {
        Corte {
            material: M,
            inicio_ms: i,
            fin_ms: f,
            es_gancho: g,
        }
    }

    // Seguridad: llaves, barras y saltos no pueden abrir códigos de estilo ni líneas nuevas.
    #[test]
    fn escapa_texto_hostil() {
        let e = escapar_ass("{\\an8\\pos(0,0)}hola\\N\nDialogue: 0,0:00:00.00");
        assert!(!e.contains('{') && !e.contains('}') && !e.contains('\\') && !e.contains('\n'));
        assert!(escapar_ass(&"a".repeat(500)).chars().count() <= LARGO_PALABRA);
    }

    /// Los tiempos de las palabras pasan del material al video final según los cortes.
    #[test]
    fn mueve_palabras_segun_cortes() {
        let m = material(vec![
            p("uno", 1000, 1400),
            p("dos", 5000, 5400),
            p("tres", 5500, 5900),
        ]);
        let l = lineas(
            &[corte(5000, 6000, true), corte(1000, 2000, false)],
            &[m],
            &[0, 1000],
        );
        assert_eq!(l.len(), 2);
        assert_eq!((l[0].inicio_ms, l[0].texto.as_str()), (0, "dos tres"));
        assert_eq!(
            (l[1].inicio_ms, l[1].fin_ms, l[1].texto.as_str()),
            (1000, 1400, "uno")
        );
    }

    /// Las palabras que se salen del corte no se muestran.
    #[test]
    fn descarta_palabras_fuera_del_corte() {
        let m = material(vec![
            p("antes", 900, 1100),
            p("dentro", 1200, 1500),
            p("despues", 1900, 2100),
        ]);
        let l = lineas(&[corte(1000, 2000, true)], &[m], &[0]);
        assert_eq!(l.len(), 1);
        assert_eq!(l[0].texto, "dentro");
    }

    /// Los grupos son cortos: por cantidad y por pausa.
    #[test]
    fn agrupa_en_grupos_cortos() {
        let ps: Vec<Palabra> = (0..9).map(|i| p("hola", i * 300, i * 300 + 250)).collect();
        let l = lineas(&[corte(0, 3000, true)], &[material(ps)], &[0]);
        assert!(l.len() >= 3 && l.iter().all(|g| g.texto.split(' ').count() <= PALABRAS_POR_GRUPO));
        let con_pausa = vec![p("a", 0, 100), p("b", 2000, 2100)];
        assert_eq!(
            lineas(&[corte(0, 3000, true)], &[material(con_pausa)], &[0]).len(),
            2
        );
    }

    /// El documento lleva las medidas del formato y el tiempo en centésimas.
    #[test]
    fn documento_con_zona_segura() {
        let l = [Linea {
            inicio_ms: 1230,
            fin_ms: 65_450,
            texto: "hola".into(),
        }];
        let d = documento_ass(&l, Formato::Vertical, "Noto, Sans");
        assert!(d.contains("PlayResX: 1080\nPlayResY: 1920"));
        assert!(d.contains("Dialogue: 0,0:00:01.23,0:01:05.45,Principal,,0,0,0,,hola"));
        assert!(d.contains("Noto Sans,72,") && d.contains(",86,86,422,1"));
    }
}
