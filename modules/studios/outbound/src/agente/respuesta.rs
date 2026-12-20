//! Lee la respuesta del agente: un DTO propio con la forma del plan. Solo comprueba la forma (tipos, ids y números), no las
//! reglas del plan: esas son de `PlanEdicion::comprobar`. La usa [`super::PlanificadorIa::planear`].

use serde::Deserialize;
use studios_application::ports::outbound::ErrorPaso;
use studios_domain::Corte;
use uuid::Uuid;

/// La respuesta cruda; `deny_unknown_fields` rechaza cualquier campo que el esquema no pida.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct PlanJson {
    titulo: String,
    con_subtitulos: bool,
    cortes: Vec<CorteJson>,
}

/// Un corte crudo: el material como texto y los tiempos como enteros.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct CorteJson {
    material: String,
    inicio_ms: u32,
    fin_ms: u32,
    es_gancho: bool,
}

/// El plan ya leído, sin comprobar.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct PlanLeido {
    pub titulo: String,
    pub cortes: Vec<Corte>,
    pub con_subtitulos: bool,
}

/// Convierte el texto de la IA en un plan leído. Cualquier otro formato (no es JSON, falta un campo, un id que no es UUID,
/// un tiempo negativo) es [`ErrorPaso::Invalido`]: el texto de la respuesta no se registra ni se devuelve.
pub(crate) fn leer(texto: &str) -> Result<PlanLeido, ErrorPaso> {
    let malo = ErrorPaso::Invalido("la respuesta de la IA no tiene el formato del plan");
    let crudo: PlanJson = serde_json::from_str(texto.trim()).map_err(|_| malo.clone())?;
    let cortes = crudo
        .cortes
        .into_iter()
        .map(|c| {
            Ok::<Corte, ErrorPaso>(Corte {
                material: Uuid::parse_str(&c.material).map_err(|_| malo.clone())?,
                inicio_ms: c.inicio_ms,
                fin_ms: c.fin_ms,
                es_gancho: c.es_gancho,
            })
        })
        .collect::<Result<Vec<_>, _>>()?;
    Ok(PlanLeido {
        titulo: crudo.titulo,
        cortes,
        con_subtitulos: crudo.con_subtitulos,
    })
}

#[cfg(test)]
mod pruebas {
    use super::*;

    const ID: &str = "018f0000-0000-7000-8000-000000000001";

    /// Un plan bien formado se lee.
    #[test]
    fn lee_un_plan() {
        let t = format!(
            r#"{{"titulo":"T","con_subtitulos":true,"cortes":[{{"material":"{ID}","inicio_ms":0,"fin_ms":900,"es_gancho":true}}]}}"#
        );
        let p = leer(&t).unwrap();
        assert_eq!(
            (p.cortes.len(), p.titulo.as_str(), p.con_subtitulos),
            (1, "T", true)
        );
    }

    // Aceptación: 041-R7
    /// Otro formato (prosa, campos de más o de menos, ids o tiempos inválidos) es inválido.
    #[test]
    fn rechaza_otros_formatos() {
        for malo in [
            "Claro, aquí está tu plan".to_owned(),
            r#"{"titulo":"T"}"#.to_owned(),
            r#"{"titulo":"T","con_subtitulos":true,"cortes":[],"extra":1}"#.to_owned(),
            r#"{"titulo":"T","con_subtitulos":true,"cortes":[{"material":"no-es-uuid","inicio_ms":0,"fin_ms":9,"es_gancho":true}]}"#.to_owned(),
            format!(r#"{{"titulo":"T","con_subtitulos":true,"cortes":[{{"material":"{ID}","inicio_ms":-5,"fin_ms":9,"es_gancho":true}}]}}"#),
            format!(r#"{{"titulo":"T","con_subtitulos":true,"cortes":[{{"material":"{ID}","inicio_ms":0.5,"fin_ms":9,"es_gancho":true}}]}}"#),
        ] {
            assert!(matches!(leer(&malo), Err(ErrorPaso::Invalido(_))), "{malo}");
        }
    }
}
