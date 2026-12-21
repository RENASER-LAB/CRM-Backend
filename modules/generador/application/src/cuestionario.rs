//! El simulador de texto solo sugiere preguntas. La validación final usa las reglas de campañas.
use super::{Actor, Destino, Error, Puertos, Servicio};
use serde::Serialize;

#[derive(Serialize)]
pub struct Opcion {
    pub texto: String,
    pub descalifica: bool,
    pub puntos: i32,
}

#[derive(Serialize)]
pub struct Pregunta {
    pub paso: i16,
    pub orden: i16,
    pub etiqueta: String,
    pub tipo: &'static str,
    pub obligatoria: bool,
    pub opciones: Vec<Opcion>,
}

#[derive(Serialize)]
pub struct Introduccion {
    pub etiqueta: &'static str,
    pub texto: &'static str,
}

#[derive(Serialize)]
pub struct Propuesta {
    pub titulo: &'static str,
    pub intro: Introduccion,
    pub preguntas: Vec<Pregunta>,
    pub filtro: bool,
    pub puntaje_minimo: Option<i16>,
    pub avisos: Vec<String>,
}

/// El simulador solo añade preguntas de este catálogo. Ningún fragmento libre se devuelve como sugerencia.
fn permitida(texto: &str) -> bool {
    let texto = texto.to_lowercase().replace('ó', "o");
    let texto = texto.split_whitespace().collect::<Vec<_>>().join(" ");
    matches!(
        texto.trim_start_matches('¿').trim_end_matches('?'),
        "tu nombre"
            | "tu whatsapp"
            | "como te enteraste del evento"
            | "qué te gustaría aprender en el taller"
            | "puedes asistir a la sesion"
            | "es tu primer taller"
            | "tienes tarjeta de presentacion"
            | "tienes tarjetas de presentacion"
            | "traerás tarjeta de presentacion"
            | "traerás tarjetas de presentacion"
    )
}

/// Simula la salida del modelo local con cuatro pasos y una pregunta opcional del equipo.
fn simular(indicaciones: &str) -> Vec<Pregunta> {
    let crear = |paso, etiqueta: &str, tipo| Pregunta {
        paso,
        orden: 0,
        etiqueta: etiqueta.into(),
        tipo,
        obligatoria: true,
        opciones: vec![],
    };
    let mut preguntas = vec![
        crear(1, "Tu nombre", "nombre"),
        crear(1, "Tu WhatsApp", "whatsapp"),
        crear(2, "¿Cómo te enteraste del evento?", "texto_corto"),
        crear(3, "¿Qué te gustaría aprender en el taller?", "texto_largo"),
    ];
    if !indicaciones.is_empty() {
        let mut extra = crear(3, indicaciones, "texto_corto");
        extra.obligatoria = false;
        preguntas.push(extra);
    }
    let mut asistencia = crear(4, "¿Puedes asistir a la sesión?", "opcion_unica");
    asistencia.opciones = vec![
        Opcion {
            texto: "Sí".into(),
            descalifica: false,
            puntos: 1,
        },
        Opcion {
            texto: "No".into(),
            descalifica: true,
            puntos: 0,
        },
    ];
    preguntas.push(asistencia);
    preguntas
}

/// Una pregunta descartada no deja huecos de orden ni se reproduce en los avisos.
fn limpiar(mut preguntas: Vec<Pregunta>, filtro: bool) -> Propuesta {
    let mut avisos = vec![];
    preguntas.retain(|p| {
        let excluir = !permitida(&p.etiqueta)
            || p.opciones
                .iter()
                .any(|o| !matches!(o.texto.as_str(), "Sí" | "No"));
        if excluir {
            avisos
                .push("Se omitió una pregunta fuera del catálogo para evitar pedir datos sensibles.".into());
        }
        !excluir
    });
    for (orden, p) in (1i16..).zip(&mut preguntas) {
        p.orden = orden;
        if !filtro {
            for o in &mut p.opciones {
                o.descalifica = false;
            }
        }
    }
    let (titulo, texto) = if filtro {
        (
            "Solicita tu inscripción al taller",
            "Cuéntanos qué te gustaría aprender y confirma si puedes asistir. Revisaremos tus respuestas antes de confirmar tu inscripción.",
        )
    } else {
        (
            "Inscríbete en el taller",
            "Déjanos tus datos y cuéntanos qué te gustaría aprender. Tus respuestas nos ayudarán a preparar el taller.",
        )
    };
    Propuesta {
        titulo,
        intro: Introduccion {
            etiqueta: "Antes de empezar",
            texto,
        },
        preguntas,
        filtro,
        puntaje_minimo: None,
        avisos,
    }
}

impl<P: Puertos> Servicio<P> {
    /// Autoriza sobre la campaña antes de simular y devuelve la propuesta sin cambiar la landing.
    pub async fn proponer(
        &self,
        actor: &Actor,
        d: Destino,
        indicaciones: &str,
        filtro: bool,
    ) -> Result<Propuesta, Error> {
        self.0.autorizar_propuesta(actor, d).await?;
        let texto = indicaciones.trim();
        if texto.chars().count() > 500 || texto.contains(['<', '>', '\0']) {
            return Err(Error::Dato(
                "indicaciones",
                "Escribe una pregunta de hasta 500 caracteres de texto.",
            ));
        }
        let propuesta = limpiar(simular(texto), filtro);
        self.0.validar_propuesta(&propuesta.preguntas)?;
        Ok(propuesta)
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;
    /// Comprueba el filtro sin depender de la base ni del diseño de la página.
    #[test]
    fn el_filtro_se_aplica_despues_de_excluir_datos_sensibles() {
        // Seguridad: el texto rechazado no vuelve en las preguntas ni en los avisos.
        for texto in [
            "Sí",
            "No",
            "¿Tienes diabetes?",
            "Indica tu IBAN",
            "¿Cuál es tu fe?",
            "¿Traerás tarjetas de presentación? Indica el código de seguridad.",
            "Salud",
            "¿Religión?",
            "¿Número de cuenta?",
            "¿Tienes alergias?",
            "¿Eres alérgica?",
            "¿Tu tarjeta de débito?",
            "¿Tus TARJETAS DE CREDITO?",
            "Tu tarjeta de presentación y la tarjeta de crédito",
        ] {
            let p = limpiar(simular(texto), false);
            assert_eq!(p.avisos.len(), 1);
            assert_eq!(p.preguntas.len(), 5);
            assert!(
                !p.preguntas
                    .iter()
                    .flat_map(|q| &q.opciones)
                    .any(|o| o.descalifica)
            );
        }
        for texto in [
            "¿Es tu primer taller?",
            "¿Tienes tarjeta de presentación?",
            "¿Traerás tarjetas de presentacion?",
        ] {
            let propuesta = limpiar(simular(texto), true);
            assert!(propuesta.avisos.is_empty());
            assert_eq!(propuesta.preguntas[4].etiqueta, texto);
        }
        let p = limpiar(simular(""), true);
        assert!(
            p.preguntas
                .iter()
                .flat_map(|q| &q.opciones)
                .any(|o| o.descalifica)
        );
    }
}
