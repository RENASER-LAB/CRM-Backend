//! Caption final de una publicación: `composeCaption` de n8n (`build_workflows.py:330-357`) y los avisos que n8n
//! deja al parsear el texto del modelo (`:724-733`). Arma el texto sin repetir gancho ni CTA, con los hashtags una
//! sola vez al final y el enlace de WhatsApp en su línea. No bloquea: los avisos los decide la persona que aprueba.
//! Usa [`crate::Hashtags`] (ya normalizados), [`crate::limpiar_texto_publico`] (lo llama quien arma la entrada) y
//! [`crate::ReglaRed`] para el tope de caracteres.

use crate::cobertura::{cta_cubierto, cubierto};
use crate::hashtags::Hashtags;
use crate::red::ReglaRed;
use crate::texto::largo;

/// Lo que da el modelo para armar el texto: el caption, y opcionalmente el gancho y el CTA, más los hashtags.
#[derive(Debug, Clone, Copy)]
pub struct EntradaCaption<'a> {
    pub caption: &'a str,
    pub gancho: Option<&'a str>,
    pub cta: Option<&'a str>,
    pub hashtags: &'a Hashtags,
}

/// El texto final listo para guardar en `publicaciones.texto`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Caption(String);

impl Caption {
    /// `composeCaption(v, wa)`: quita las líneas que son solo hashtags, junta saltos de línea de más, antepone el
    /// gancho si el primer párrafo no lo dice, agrega el CTA si el cierre no lo dice (con el enlace de WhatsApp si hay)
    /// y termina con los hashtags. Sin CTA propio, el enlace va como «Escríbenos por WhatsApp: …».
    pub fn armar(entrada: &EntradaCaption<'_>, enlace_whatsapp: Option<&str>) -> Self {
        let cuerpo = juntar_saltos(
            &entrada
                .caption
                .split('\n')
                .filter(|l| !es_linea_de_hashtags(l))
                .collect::<Vec<_>>()
                .join("\n"),
        );
        let cuerpo = cuerpo.trim();
        let parrafos = separar_parrafos(cuerpo);
        let primero = parrafos.first().copied().unwrap_or("");
        let cierre = parrafos[parrafos.len().saturating_sub(2)..].join(" ");
        let enlace = enlace_whatsapp.filter(|e| !e.is_empty());
        let mut partes: Vec<String> = Vec::new();
        if let Some(g) = entrada.gancho.filter(|g| !g.is_empty())
            && !cubierto(g, primero)
        {
            partes.push(g.to_owned());
        }
        partes.push(cuerpo.to_owned());
        match (entrada.cta.filter(|c| !c.is_empty()), enlace) {
            (Some(cta), e) if !cta_cubierto(cta, &cierre) => partes.push(match e {
                Some(e) => format!("{cta} {e}"),
                None => cta.to_owned(),
            }),
            (_, Some(e)) => partes.push(format!("Escríbenos por WhatsApp: {e}")),
            _ => {}
        }
        partes.push(entrada.hashtags.como_texto());
        Self(
            partes
                .into_iter()
                .filter(|p| !p.is_empty())
                .collect::<Vec<_>>()
                .join("\n\n"),
        )
    }

    /// El texto armado.
    pub fn como_texto(&self) -> &str {
        &self.0
    }

    /// Largo contado como lo cuenta n8n (unidades UTF-16): lo que se compara con el tope de la red.
    pub fn largo(&self) -> usize {
        largo(&self.0)
    }

    /// Verdadero si pasa del tope de la red. n8n corta la publicación aquí (`:4820`, «El texto supera 2200
    /// caracteres»); si se corta o solo se avisa lo decide el caso de uso.
    pub fn excede(&self, regla: &ReglaRed) -> bool {
        self.largo() > regla.max_caracteres()
    }
}

/// `/^\s*(#[\p{L}\p{N}_]+[\s,]*)+$/u`: una línea hecha solo de hashtags separados por espacios o comas.
fn es_linea_de_hashtags(linea: &str) -> bool {
    let t: Vec<char> = linea.chars().collect();
    let mut i = t.iter().take_while(|c| c.is_whitespace()).count();
    let mut grupos = 0;
    while t.get(i) == Some(&'#') {
        let letras = t[i + 1..]
            .iter()
            .take_while(|c| c.is_alphanumeric() || **c == '_')
            .count();
        if letras == 0 {
            return false;
        }
        i += 1 + letras;
        i += t[i..]
            .iter()
            .take_while(|c| c.is_whitespace() || **c == ',')
            .count();
        grupos += 1;
    }
    grupos > 0 && i == t.len()
}

/// `.replace(/\n{3,}/g, '\n\n')`: tres o más saltos seguidos pasan a dos.
fn juntar_saltos(texto: &str) -> String {
    let mut salida = String::with_capacity(texto.len());
    let mut seguidos = 0;
    for c in texto.chars() {
        if c == '\n' {
            seguidos += 1;
            if seguidos > 2 {
                continue;
            }
        } else {
            seguidos = 0;
        }
        salida.push(c);
    }
    salida
}

/// `.split(/\n\s*\n/)`: corta donde hay un salto, espacios y otro salto (el separador llega hasta el último salto de
/// ese tramo de espacios). Siempre devuelve al menos un párrafo, aunque sea vacío.
fn separar_parrafos(texto: &str) -> Vec<&str> {
    let mut parrafos = Vec::new();
    let mut desde = 0;
    let mut posicion = 0;
    let indices: Vec<(usize, char)> = texto.char_indices().collect();
    while posicion < indices.len() {
        let (inicio, c) = indices[posicion];
        if c == '\n' {
            let tramo = indices[posicion + 1..]
                .iter()
                .take_while(|(_, x)| x.is_whitespace())
                .count();
            let ultimo = indices[posicion + 1..posicion + 1 + tramo]
                .iter()
                .rposition(|(_, x)| *x == '\n');
            if let Some(k) = ultimo {
                let (fin, _) = indices[posicion + 1 + k];
                parrafos.push(&texto[desde..inicio]);
                desde = fin + 1;
                posicion += k + 2;
                continue;
            }
        }
        posicion += 1;
    }
    parrafos.push(&texto[desde..]);
    parrafos
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use crate::hashtags::normalizar_hashtags;
    use crate::red::Plataforma;

    fn regla(max_caracteres: usize) -> ReglaRed {
        ReglaRed::nueva(Plataforma::Instagram, 10, max_caracteres).unwrap()
    }

    fn tags(lista: &[&str]) -> Hashtags {
        normalizar_hashtags(None, lista, &regla(2200))
    }

    const CAPTION: &str = "¿Sabes cuánto te cuesta realmente cada venta?\n\nMuchos negocios en Lima venden bien pero no ganan, porque no calculan sus costos fijos.\n\nGuárdalo y envíaselo a quien emprende contigo.\n\n#Gestion #Pymes";

    #[test]
    fn no_repite_el_gancho_ni_el_cta_que_el_caption_ya_dice() {
        let h = tags(&["#Gestión", "#Pymes"]);
        let c = Caption::armar(
            &EntradaCaption {
                caption: CAPTION,
                gancho: Some("¿Sabes cuánto te cuesta cada venta?"),
                cta: Some("Guárdalo y envíaselo a quien emprende contigo"),
                hashtags: &h,
            },
            None,
        );
        assert_eq!(
            c.como_texto(),
            "¿Sabes cuánto te cuesta realmente cada venta?\n\nMuchos negocios en Lima venden bien pero no ganan, porque no calculan sus costos fijos.\n\nGuárdalo y envíaselo a quien emprende contigo.\n\n#Gestion #Pymes"
        );
    }

    #[test]
    fn antepone_el_gancho_y_agrega_el_cta_con_el_enlace_cuando_faltan() {
        let h = tags(&["#Ventas"]);
        let c = Caption::armar(
            &EntradaCaption {
                caption: "Tu precio dice quién eres.\n\nRevísalo hoy.",
                gancho: Some("Cobrar poco te cuesta clientes"),
                cta: Some("Agenda tu asesoría"),
                hashtags: &h,
            },
            Some("https://wa.me/51999999999"),
        );
        assert_eq!(
            c.como_texto(),
            "Cobrar poco te cuesta clientes\n\nTu precio dice quién eres.\n\nRevísalo hoy.\n\nAgenda tu asesoría https://wa.me/51999999999\n\n#Ventas"
        );
    }

    #[test]
    fn el_cta_se_reconoce_por_la_raiz_del_verbo() {
        let h = tags(&[]);
        let c = Caption::armar(
            &EntradaCaption {
                caption: "Ordena tu caja.\n\nGuárdalo y compártelo con tu equipo.",
                gancho: None,
                cta: Some("Guarda este post y compártelo"),
                hashtags: &h,
            },
            None,
        );
        assert_eq!(
            c.como_texto(),
            "Ordena tu caja.\n\nGuárdalo y compártelo con tu equipo."
        );
    }

    #[test]
    fn sin_cta_el_enlace_va_en_su_propia_linea() {
        let h = tags(&["#Ventas"]);
        let c = Caption::armar(
            &EntradaCaption {
                caption: "Cobra mejor.",
                gancho: None,
                cta: None,
                hashtags: &h,
            },
            Some("https://wa.me/51999999999?text=Hola"),
        );
        assert_eq!(
            c.como_texto(),
            "Cobra mejor.\n\nEscríbenos por WhatsApp: https://wa.me/51999999999?text=Hola\n\n#Ventas"
        );
    }

    #[test]
    fn quita_lineas_de_solo_hashtags_y_junta_saltos_de_mas() {
        let h = tags(&["#Ventas"]);
        let c = Caption::armar(
            &EntradaCaption {
                caption: "Primera idea.\n\n\n\nSegunda idea.\n#viejo #otro,\n  #tercero",
                gancho: None,
                cta: None,
                hashtags: &h,
            },
            None,
        );
        assert_eq!(c.como_texto(), "Primera idea.\n\nSegunda idea.\n\n#Ventas");
    }

    #[test]
    fn una_linea_con_hashtags_y_texto_se_conserva() {
        assert!(es_linea_de_hashtags("  #uno #dos, #tres  "));
        assert!(!es_linea_de_hashtags("Mira #uno hoy"));
        assert!(!es_linea_de_hashtags("#"));
        assert!(!es_linea_de_hashtags(""));
    }

    #[test]
    fn separa_parrafos_por_saltos_con_espacios_en_medio() {
        assert_eq!(separar_parrafos("a\n\nb\n \nc"), vec!["a", "b", "c"]);
        assert_eq!(separar_parrafos("a\nb"), vec!["a\nb"]);
        assert_eq!(separar_parrafos(""), vec![""]);
    }

    #[test]
    fn excede_compara_con_el_tope_de_la_red() {
        let h = tags(&[]);
        let c = Caption::armar(
            &EntradaCaption {
                caption: "x".repeat(50).as_str(),
                gancho: None,
                cta: None,
                hashtags: &h,
            },
            None,
        );
        assert!(c.excede(&regla(49)));
        assert!(!c.excede(&regla(50)));
    }
}
