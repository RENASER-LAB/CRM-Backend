//! Correcciones del diseñador de ensayo. Una revisión opcional nunca reemplaza una candidata válida por una rota.
use crate::Error;
use generador_domain::revision::Revision;
use serde::Serialize;
use std::{collections::BTreeMap, future::Future};

pub type Fuentes = BTreeMap<String, String>;

pub struct Candidata {
    pub sitio: BTreeMap<String, Vec<u8>>,
    pub fuentes: Fuentes,
    pub controles: Revision,
    pub capturas: BTreeMap<String, Vec<u8>>,
    pub ronda: String,
    pub ficha: serde_json::Value,
}

#[derive(Serialize)]
pub struct Hallazgo {
    pub pagina: String,
    pub vista: String,
    pub gravedad: &'static str,
    pub tipo: &'static str,
    pub lugar: &'static str,
    pub arreglo: &'static str,
    pub detalle: &'static str,
}

#[derive(Default, Serialize)]
pub struct InformeVisual {
    pub intentos: u8,
    pub hallazgos: Vec<Vec<Hallazgo>>,
    pub avisos: Vec<&'static str>,
}

/// El diseñador de ensayo puede reordenar componentes o cambiar el acento. Conserva todos los datos del kit.
fn corregir(actual: &Fuentes, hallazgos: &[Hallazgo]) -> Fuentes {
    let mut propuestas = actual.clone();
    for h in hallazgos.iter().filter(|h| h.gravedad != "baja") {
        if h.tipo == "contraste" {
            propuestas.insert("tema.css".to_owned(), ":root { --rn-acento: #fad85d; }".into());
        } else if let Some(p) = propuestas.get_mut("landing/index.html") {
            // Una composición alternativa conserva las fotos, los datos y las reglas del editor.
            let a = "{{ Ponente() }}{{ Sesiones() }}";
            let b = "{{ Sesiones() }}{{ Ponente() }}";
            *p = if p.contains(a) {
                p.replace(a, b)
            } else {
                p.replace(b, a)
            };
        }
    }
    propuestas
}

/// Cada intento recompone y vuelve a medir el sitio. Al fallar se recuperan juntos el informe, las fuentes y los bytes.
pub async fn revisar<F, Fut>(
    mut actual: Candidata,
    juez: impl Fn(&Candidata) -> Option<Vec<Hallazgo>>,
    medir: F,
) -> (Candidata, InformeVisual)
where
    F: Fn(Fuentes) -> Fut,
    Fut: Future<Output = Result<Candidata, Error>>,
{
    let mut informe = InformeVisual::default();
    loop {
        let Some(hallazgos) = juez(&actual) else {
            informe
                .avisos
                .push("No se pudo ejecutar el juez visual. Se conserva la última versión válida.");
            break;
        };
        let corregible = hallazgos.iter().any(|h| matches!(h.gravedad, "alta" | "media"));
        let propuesta = corregir(&actual.fuentes, &hallazgos);
        informe.hallazgos.push(hallazgos);
        if !corregible || informe.intentos >= 2 {
            break;
        }
        informe.intentos += 1;
        let anterior = actual.ronda.clone();
        match medir(propuesta).await {
            Ok(nueva) if nueva.ronda != anterior && nueva.controles.bloqueo().is_none() => actual = nueva,
            _ => {
                informe
                    .avisos
                    .push("La corrección visual no pasó la revisión. Se conservó el diseño anterior.");
                break;
            }
        }
    }
    (actual, informe)
}

#[cfg(test)]
mod pruebas {
    use super::*;
    /// Versión de ensayo identificable incluso cuando el siguiente intento falla.
    fn candidata(ronda: &str) -> Candidata {
        Candidata {
            sitio: Default::default(),
            fuentes: Default::default(),
            controles: Revision::default(),
            capturas: Default::default(),
            ronda: ronda.into(),
            ficha: serde_json::Value::Null,
        }
    }

    /// Una respuesta repetida, una desconexión y una corrección mala nunca se convierten en una entrega rota.
    #[tokio::test]
    async fn conserva_la_ultima_valida() {
        // Aceptación: 033-R8 033-R9
        let hallazgo = |_: &Candidata| {
            Some(vec![Hallazgo {
                pagina: "landing".into(),
                vista: "movil".into(),
                tipo: "contraste",
                gravedad: "media",
                detalle: "Contraste bajo.",
                lugar: "Texto",
                arreglo: "Revisar acento",
            }])
        };
        let (c, i) = revisar(candidata("1"), hallazgo, |_| async { Err(Error::Conflicto) }).await;
        assert_eq!(c.ronda, "1");
        assert_eq!(i.intentos, 1);
        let (c, i) = revisar(c, |_| None, |_| async { Err(Error::Conflicto) }).await;
        assert_eq!(i.intentos, 0);
        assert_eq!(i.avisos.len(), 1);
        let n = std::sync::atomic::AtomicU8::new(2);
        let (c, i) = revisar(c, hallazgo, |_| async {
            Ok(candidata(
                &n.fetch_add(1, std::sync::atomic::Ordering::Relaxed).to_string(),
            ))
        })
        .await;
        assert_eq!(c.ronda, "3");
        assert_eq!(i.intentos, 2);
        assert_eq!(i.hallazgos.len(), 3);
    }
}
