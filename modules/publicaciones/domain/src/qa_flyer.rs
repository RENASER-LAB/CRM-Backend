//! Veredicto del control de calidad de un flyer (`build_workflows.py:6827-6850`, `:6853-6870`). El juez de imagen lee
//! los datos críticos del flyer generado; el código los compara con los esperados y no confía en el veredicto del
//! modelo (constitución V de n8n). Usa [`DatosCriticos`] y el reintento de `qa` (un solo reintento, sin banderas).

use crate::flyer::DatosCriticos;
use crate::flyer_lectura::{Discrepancia, Lectura, instrucciones_de_discrepancias};

/// Lo que dijo el juez sobre el flyer, ya leído de su JSON.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct InformeQaFlyer {
    /// El juez dijo `verdict: "pass"`.
    pub pasa_segun_el_modelo: bool,
    pub instrucciones_de_correccion: String,
    /// El juez no respondió o su respuesta no se pudo leer (`qa.error`): falla y no se compara nada.
    pub fallo_del_juez: bool,
    /// `critical_data`: lo que leyó en el flyer.
    pub lecturas: Vec<Lectura>,
}

/// Resultado final del flyer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResultadoQaFlyer {
    /// Pasa si el juez la aprobó, no hay discrepancias en los datos críticos y el sistema no puso banderas.
    pub pasa: bool,
    pub discrepancias: Vec<Discrepancia>,
    /// Las correcciones del juez más las de cada dato mal escrito, unidas con un espacio (`:6848`).
    pub instrucciones_de_correccion: String,
}

/// Juzga un flyer (`:6840-6849`): compara lo leído con `esperados` ignorando solo espacios y mayúsculas. Si el juez
/// falló no se compara (el flyer no pasa de todos modos). Lo usa el caso de uso que arma el flyer, con
/// [`crate::debe_reintentar`] y [`estrategia_de_reintento`].
pub fn juzgar_flyer(
    informe: &InformeQaFlyer,
    esperados: &DatosCriticos,
    banderas: &[String],
) -> ResultadoQaFlyer {
    let discrepancias = if informe.fallo_del_juez {
        Vec::new()
    } else {
        esperados.comparar(&informe.lecturas)
    };
    let propias = instrucciones_de_discrepancias(&discrepancias);
    let instrucciones = [informe.instrucciones_de_correccion.as_str(), propias.as_str()]
        .into_iter()
        .filter(|p| !p.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    ResultadoQaFlyer {
        // Si el juez falló, no pasa aunque su respuesta diga que sí (hallazgo del revisor).
        pasa: informe.pasa_segun_el_modelo
            && !informe.fallo_del_juez
            && discrepancias.is_empty()
            && banderas.is_empty(),
        discrepancias,
        instrucciones_de_correccion: instrucciones,
    }
}

/// Cómo se rehace un flyer que no pasó (`:6853-6870`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EstrategiaDeReintento {
    /// Editar el flyer anterior cambiando solo lo que pidió el juez.
    EditarElAnterior,
    /// Generar de nuevo desde cero (sin correcciones, por ejemplo con el juez caído, o sin la imagen anterior).
    GenerarDeNuevo,
}

/// Elige entre editar el flyer anterior o generarlo de nuevo: edita solo si hay correcciones y la imagen anterior.
pub fn estrategia_de_reintento(
    instrucciones_de_correccion: &str,
    hay_imagen_anterior: bool,
) -> EstrategiaDeReintento {
    if !instrucciones_de_correccion.is_empty() && hay_imagen_anterior {
        EstrategiaDeReintento::EditarElAnterior
    } else {
        EstrategiaDeReintento::GenerarDeNuevo
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use crate::flyer::EventoFlyer;

    fn esperados() -> DatosCriticos {
        DatosCriticos::del_evento(
            &EventoFlyer {
                titulo: Some("Taller de costos"),
                fecha: Some("Sábado 17 de enero"),
                hora: Some("7:00 p. m."),
                lugar: Some("Miraflores"),
                precio: Some("S/ 150"),
                ..Default::default()
            },
            true,
        )
    }

    fn leer(campo: &str, valor: &str) -> Lectura {
        Lectura {
            campo: Some(campo.into()),
            encontrado: valor.into(),
        }
    }

    fn todo_bien() -> Vec<Lectura> {
        vec![
            leer("Título", "TALLER DE COSTOS"),
            leer("Fecha", "Sábado 17 de enero"),
            leer("Hora", "7:00 p.m."),
            leer("Lugar", "Miraflores"),
            leer("Precio", "S/150"),
        ]
    }

    #[test]
    fn pasa_si_el_juez_aprueba_y_los_datos_coinciden() {
        let informe = InformeQaFlyer {
            pasa_segun_el_modelo: true,
            lecturas: todo_bien(),
            ..Default::default()
        };
        let r = juzgar_flyer(&informe, &esperados(), &[]);
        assert!(r.pasa && r.discrepancias.is_empty());
        assert_eq!(r.instrucciones_de_correccion, "");
    }

    #[test]
    fn un_dato_mal_escrito_reprueba_aunque_el_juez_diga_pass() {
        let mut lecturas = todo_bien();
        lecturas[4] = leer("Precio", "S/ 105");
        let informe = InformeQaFlyer {
            pasa_segun_el_modelo: true,
            lecturas,
            ..Default::default()
        };
        let r = juzgar_flyer(&informe, &esperados(), &[]);
        assert!(!r.pasa);
        assert_eq!(r.discrepancias.len(), 1);
        assert_eq!(
            r.instrucciones_de_correccion,
            "Precio debe decir exactamente \"S/ 150\" (se leyó \"S/ 105\")"
        );
    }

    #[test]
    fn las_correcciones_del_juez_van_antes_que_las_de_los_datos() {
        let mut lecturas = todo_bien();
        lecturas.truncate(3);
        let informe = InformeQaFlyer {
            pasa_segun_el_modelo: false,
            instrucciones_de_correccion: "Acomoda el botón.".into(),
            lecturas,
            ..Default::default()
        };
        let r = juzgar_flyer(&informe, &esperados(), &[]);
        assert_eq!(
            r.instrucciones_de_correccion,
            "Acomoda el botón. Lugar debe decir exactamente \"Miraflores\" (no aparece); Precio debe decir exactamente \"S/ 150\" (no aparece)"
        );
    }

    #[test]
    fn el_juez_que_reprueba_no_pasa_aunque_los_datos_esten_bien() {
        let informe = InformeQaFlyer {
            pasa_segun_el_modelo: false,
            lecturas: todo_bien(),
            ..Default::default()
        };
        assert!(!juzgar_flyer(&informe, &esperados(), &[]).pasa);
    }

    #[test]
    fn si_el_juez_fallo_no_se_compara_y_no_pasa() {
        let informe = InformeQaFlyer {
            // Aunque su respuesta diga que pasa: si el juez falló, no pasa.
            pasa_segun_el_modelo: true,
            lecturas: todo_bien(),
            fallo_del_juez: true,
            ..Default::default()
        };
        let r = juzgar_flyer(&informe, &esperados(), &[]);
        assert!(!r.pasa);
        assert!(r.discrepancias.is_empty());
        assert_eq!(r.instrucciones_de_correccion, "");
    }

    #[test]
    fn una_bandera_del_sistema_impide_pasar() {
        let informe = InformeQaFlyer {
            pasa_segun_el_modelo: true,
            lecturas: todo_bien(),
            ..Default::default()
        };
        assert!(!juzgar_flyer(&informe, &esperados(), &["falta_foto_autorizada".to_owned()]).pasa);
    }

    #[test]
    fn edita_el_anterior_solo_con_correcciones_y_con_imagen_anterior() {
        assert_eq!(
            estrategia_de_reintento("Cambia la hora.", true),
            EstrategiaDeReintento::EditarElAnterior
        );
        assert_eq!(
            estrategia_de_reintento("", true),
            EstrategiaDeReintento::GenerarDeNuevo
        );
        assert_eq!(
            estrategia_de_reintento("Cambia la hora.", false),
            EstrategiaDeReintento::GenerarDeNuevo
        );
    }
}
