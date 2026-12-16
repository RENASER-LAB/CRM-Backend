//! Cita literal: comprobar que el fragmento que el modelo dice citar aparece de verdad en la fuente. Dos controles de
//! n8n, ambos en código y no en el modelo: la verificación de la investigación (`build_workflows.py:2246-2262`, WF-05)
//! y la coincidencia exacta al parsear el carrusel (`:2429-2430`, `:2451-2453`, `:2498-2500`). Usa los avisos de
//! [`crate::Aviso`] y la normalización de `texto`. La búsqueda de candidatas es de la biblioteca (otra pieza).

use crate::aviso::Aviso;
use crate::texto::{juntar_espacios_y_minusculas, largo};

/// Cuántos caracteres debe tener un fragmento (ya normalizado) para poder verificarse: más de 20 (`:2250`).
const MINIMO_CARACTERES: usize = 20;

/// Un pasaje de la biblioteca que la búsqueda devolvió como candidato, con la fuente de la que sale.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Candidata {
    pub fuente_id: String,
    pub contenido: String,
}

/// Resultado de verificar el fragmento que eligió el investigador: de qué fuente es de verdad y si se encontró.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CitaVerificada {
    pub fuente_id: String,
    pub verificada: bool,
}

/// `norm(frag).length > 20 && norm(contenido).includes(norm(frag))` (`:2250`): el fragmento aparece en el contenido
/// ignorando mayúsculas y diferencias de espacios, y no es tan corto como para coincidir por casualidad.
fn aparece(fragmento: &str, contenido: &str) -> bool {
    let buscado = juntar_espacios_y_minusculas(fragmento);
    largo(&buscado) > MINIMO_CARACTERES && juntar_espacios_y_minusculas(contenido).contains(&buscado)
}

/// Verifica el fragmento (`:2251-2255`): primero contra la candidata de la fuente que dijo el modelo; si no está, contra
/// cualquier candidata, y en ese caso corrige la fuente a la que sí lo contiene. Si no aparece en ninguna, queda sin
/// verificar y con la fuente original. Con varias candidatas de la misma fuente n8n mira la última, y aquí también.
pub fn verificar_fragmento(fuente_id: &str, fragmento: &str, candidatas: &[Candidata]) -> CitaVerificada {
    let de_la_fuente = candidatas.iter().rev().find(|c| c.fuente_id == fuente_id);
    if de_la_fuente.is_some_and(|c| aparece(fragmento, &c.contenido)) {
        return CitaVerificada {
            fuente_id: fuente_id.to_owned(),
            verificada: true,
        };
    }
    match candidatas.iter().find(|c| aparece(fragmento, &c.contenido)) {
        Some(otra) => CitaVerificada {
            fuente_id: otra.fuente_id.clone(),
            verificada: true,
        },
        None => CitaVerificada {
            fuente_id: fuente_id.to_owned(),
            verificada: false,
        },
    }
}

/// `literalFragments.some(f => f.includes(valor.trim()))` (`:2430`): el texto citado, recortado, está tal cual (sin
/// normalizar nada) dentro de alguno de los fragmentos verificados de la investigación. Igual que n8n, un valor en
/// blanco coincide con cualquier fragmento (`includes('')` es verdadero): quien la use debe exigir primero que haya cita.
pub fn cita_literal_coincide(valor: &str, fragmentos_literales: &[&str]) -> bool {
    let valor = valor.trim();
    fragmentos_literales.iter().any(|f| f.contains(valor))
}

/// Los avisos de cita de una publicación (`:2451-2453`): si el modelo dice usar una cita literal y no coincide
/// exactamente con los fragmentos investigados, y si el fragmento de la investigación no se pudo verificar. A diferencia
/// de n8n, una cita literal en blanco también avisa: con `includes('')` pasaba sin cita (el código manda sobre el
/// modelo; hallazgo del revisor).
pub fn avisos_de_cita(
    usa_cita_literal: bool,
    fragmento_citado: &str,
    fragmentos_literales: &[&str],
    investigacion_verificada: bool,
) -> Vec<Aviso> {
    let mut avisos = Vec::new();
    let en_blanco = fragmento_citado.trim().is_empty();
    if usa_cita_literal && (en_blanco || !cita_literal_coincide(fragmento_citado, fragmentos_literales)) {
        avisos.push(Aviso::CitaLiteralNoCoincide);
    }
    if !investigacion_verificada {
        avisos.push(Aviso::FragmentoSinVerificar);
    }
    avisos
}

#[cfg(test)]
mod pruebas {
    use super::*;

    const CLASE_COSTOS: &str = "Si no sabes cuánto te cuesta producir, no sabes si estás ganando.\nEl precio no se pone mirando a la competencia, se pone mirando tus costos y el margen que necesitas.";
    const CLASE_CAJA: &str =
        "El flujo de caja es la respiración del negocio: si se detiene, todo lo demás deja de importar.";

    fn candidatas() -> Vec<Candidata> {
        vec![
            Candidata {
                fuente_id: "clase-costos".into(),
                contenido: CLASE_COSTOS.into(),
            },
            Candidata {
                fuente_id: "clase-caja".into(),
                contenido: CLASE_CAJA.into(),
            },
        ]
    }

    #[test]
    fn el_fragmento_exacto_de_su_fuente_se_verifica() {
        let r = verificar_fragmento(
            "clase-costos",
            "El precio no se pone mirando a la competencia, se pone mirando tus costos",
            &candidatas(),
        );
        assert_eq!(
            r,
            CitaVerificada {
                fuente_id: "clase-costos".into(),
                verificada: true
            }
        );
    }

    #[test]
    fn ignora_mayusculas_y_espacios_de_mas() {
        let r = verificar_fragmento(
            "clase-costos",
            "EL PRECIO no se pone   mirando a la\ncompetencia",
            &candidatas(),
        );
        assert!(r.verificada);
    }

    #[test]
    fn si_la_fuente_es_otra_pero_el_fragmento_esta_en_una_candidata_corrige_la_fuente() {
        let r = verificar_fragmento(
            "clase-costos",
            "El flujo de caja es la respiración del negocio",
            &candidatas(),
        );
        assert_eq!(
            r,
            CitaVerificada {
                fuente_id: "clase-caja".into(),
                verificada: true
            }
        );
    }

    #[test]
    fn un_fragmento_inventado_no_se_verifica_y_conserva_la_fuente() {
        let r = verificar_fragmento(
            "clase-costos",
            "Los clientes siempre pagan más cuando el producto es rosado",
            &candidatas(),
        );
        assert_eq!(
            r,
            CitaVerificada {
                fuente_id: "clase-costos".into(),
                verificada: false
            }
        );
    }

    #[test]
    fn un_fragmento_demasiado_corto_no_se_verifica_aunque_este() {
        assert!(!verificar_fragmento("clase-costos", "tus costos", &candidatas()).verificada);
        assert!(!verificar_fragmento("clase-costos", "", &candidatas()).verificada);
        // Con 22 caracteres ya alcanza; con 20 (el espacio final se recorta) no.
        assert!(verificar_fragmento("clase-costos", "mirando tus costos y e", &candidatas()).verificada);
        assert!(!verificar_fragmento("clase-costos", "mirando tus costos y ", &candidatas()).verificada);
    }

    #[test]
    fn sin_candidatas_no_hay_verificacion() {
        assert!(!verificar_fragmento("x", "un fragmento largo que nadie puede confirmar", &[]).verificada);
    }

    #[test]
    fn con_varias_candidatas_de_la_misma_fuente_se_mira_la_ultima_y_luego_las_demas() {
        let c = vec![
            Candidata {
                fuente_id: "f".into(),
                contenido: "Primer pasaje sobre márgenes y precios en pymes".into(),
            },
            Candidata {
                fuente_id: "f".into(),
                contenido: "Segundo pasaje sobre flujo de caja semanal".into(),
            },
        ];
        let r = verificar_fragmento("f", "Primer pasaje sobre márgenes y precios", &c);
        assert_eq!(
            r,
            CitaVerificada {
                fuente_id: "f".into(),
                verificada: true
            }
        );
    }

    #[test]
    fn la_cita_literal_debe_estar_tal_cual_en_algun_fragmento() {
        let literales = [CLASE_COSTOS, CLASE_CAJA];
        assert!(cita_literal_coincide(
            "  se pone mirando tus costos y el margen que necesitas  ",
            &literales
        ));
    }

    #[test]
    fn la_cita_literal_no_coincide_si_cambia_una_palabra_o_las_mayusculas() {
        let literales = [CLASE_COSTOS];
        assert!(!cita_literal_coincide(
            "se pone mirando tus costos y el margen que quieres",
            &literales
        ));
        assert!(!cita_literal_coincide("Se Pone Mirando Tus Costos", &literales));
        assert!(!cita_literal_coincide("algo", &[]));
    }

    #[test]
    fn una_cita_en_blanco_coincide_como_en_n8n() {
        assert!(cita_literal_coincide("   ", &[CLASE_CAJA]));
        assert!(!cita_literal_coincide("   ", &[]));
    }

    #[test]
    fn una_cita_literal_en_blanco_avisa_aunque_coincida_con_todo() {
        assert_eq!(
            avisos_de_cita(true, "   ", &[CLASE_CAJA], true),
            vec![Aviso::CitaLiteralNoCoincide]
        );
        assert!(avisos_de_cita(false, "", &[CLASE_CAJA], true).is_empty());
    }

    #[test]
    fn avisos_de_cita_cubren_los_dos_casos_de_n8n() {
        let literales = [CLASE_COSTOS];
        assert_eq!(
            avisos_de_cita(true, "se pone mirando tus costos", &literales, true),
            vec![]
        );
        assert_eq!(
            avisos_de_cita(true, "frase que no existe", &literales, true),
            vec![Aviso::CitaLiteralNoCoincide]
        );
        assert_eq!(
            avisos_de_cita(false, "frase que no existe", &literales, false),
            vec![Aviso::FragmentoSinVerificar]
        );
        assert_eq!(
            avisos_de_cita(true, "frase que no existe", &literales, false),
            vec![Aviso::CitaLiteralNoCoincide, Aviso::FragmentoSinVerificar]
        );
    }
}
