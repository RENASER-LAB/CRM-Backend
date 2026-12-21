//! Las correcciones conservan el diseño elegido. Las indicaciones se quedan en la cola privada.
use super::{Dato, Seleccion};
use serde_json::{Value, json};

/// Revisa la entrada antes de escaparla como JSON y el conjunto antes de aceptar la selección.
pub(super) fn validar_indicaciones(texto: &str) -> Result<(), Dato> {
    if texto.chars().count() > 5000 || texto.contains('\0') {
        return Err(Dato(
            "indicaciones",
            "Las indicaciones admiten hasta 5 000 caracteres de texto.",
        ));
    }
    Ok(())
}

/// La primera línea del formulario pertenece al selector de estilos, fuera de la redacción.
fn separar(texto: &str) -> (Option<&str>, &str) {
    if texto.starts_with("Estilos: ") {
        let (estilos, resto) = texto.split_once('\n').unwrap_or((texto, ""));
        (Some(estilos), resto)
    } else {
        (None, texto)
    }
}

/// Extrae únicamente la clave que valida el kit. Una portada nula también debe pasar por su rechazo.
fn portada(texto: &str) -> Option<Value> {
    let mut documento = serde_json::from_str::<Value>(texto.trim()).ok()?;
    documento.as_object_mut()?.remove("portada")
}

impl Seleccion {
    /// Sobre el último trabajo autorizado, sustituye solo la corrección o la portada elegida explícitamente.
    pub fn corregir(mut self, indicaciones: String) -> Result<Self, Dato> {
        validar_indicaciones(&indicaciones)?;
        let (estilos, nueva) = separar(&indicaciones);
        let (anteriores, previa) = separar(&self.indicaciones);
        let documento = if let Some(reemplazo) = portada(nueva) {
            json!({"portada": reemplazo})
        } else if let Some(original) = portada(previa) {
            json!({"portada": original, "correccion": nueva})
        } else {
            self.indicaciones = indicaciones;
            return Ok(self);
        };
        self.indicaciones = match estilos.or(anteriores) {
            Some(linea) => format!("{linea}\n{documento}"),
            None => documento.to_string(),
        };
        validar_indicaciones(&self.indicaciones)?;
        Ok(self)
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use crate::Referencia;
    use uuid::Uuid;

    /// Emplea los textos de T004 y una selección ya recuperada por destino.
    fn ejemplo() -> Seleccion {
        let textos: Value =
            serde_json::from_str(include_str!("../../../../specs/033-revision-local/portada.json")).unwrap();
        let documento = json!({"portada":textos, "extra":"Nunca se hereda"});
        Seleccion {
            ponentes: vec![Uuid::nil()],
            fotos: vec![Uuid::nil()],
            videos: vec![Uuid::nil()],
            referencias: vec![Referencia {
                referencia: "ejemplo".into(),
                modo: "modelo".into(),
            }],
            indicaciones: format!("Estilos: energia\n{documento}"),
            ..Seleccion::default()
        }
    }

    /// Lee la forma privada que el adaptador recibe tras separar los estilos.
    fn documento(s: &Seleccion) -> Value {
        serde_json::from_str(separar(&s.indicaciones).1).unwrap()
    }

    // Aceptación: 033-R11. El segundo pedido cambia solo el comentario y la línea de estilos elegida.
    #[test]
    fn dos_correcciones_sobre_la_portada_conservan_seleccion_y_textos() -> Result<(), Dato> {
        let previa = ejemplo();
        let original = documento(&previa);
        let primera = previa.corregir("Ajustar el ritmo".into())?;
        assert_eq!(primera.estilos(), ["energia"]);
        assert_eq!(
            documento(&primera),
            json!({"portada":original["portada"],"correccion":"Ajustar el ritmo"})
        );
        let nueva = "Usar el título \"Taller\"\nsin mostrar esta nota";
        let segunda = primera.corregir(format!("Estilos: sobrio\n{nueva}"))?;
        segunda.validar()?;
        assert_eq!(segunda.estilos(), ["sobrio"]);
        assert_eq!(
            documento(&segunda),
            json!({"portada":original["portada"],"correccion":nueva})
        );
        assert_eq!(segunda.ponentes, [Uuid::nil()]);
        assert_eq!(segunda.fotos, [Uuid::nil()]);
        assert_eq!(segunda.videos, [Uuid::nil()]);
        assert_eq!(segunda.referencias[0].referencia, "ejemplo");
        Ok(())
    }

    // Seguridad: al sustituir la portada ningún otro campo del JSON se agrega a la selección.
    #[test]
    fn portada_explicita_sustituye_a_la_previa_sin_arrastrar_otras_claves() -> Result<(), Dato> {
        let previa = ejemplo().corregir("Nota anterior".into())?;
        let mut nueva = documento(&previa);
        nueva["portada"]["pregunta"] = "¿Qué quieres aprender?".into();
        nueva["precio"] = "0".into();
        let siguiente = previa.corregir(format!("Estilos: \n{nueva}"))?;
        assert_eq!(documento(&siguiente), json!({"portada":nueva["portada"]}));
        assert!(siguiente.estilos().is_empty());
        let nula = siguiente.corregir(r#"{"portada":null}"#.into())?;
        assert_eq!(documento(&nula), json!({"portada":null}));
        Ok(())
    }

    // Seguridad: se cuenta el documento completo y se rechaza un nulo antes de escaparlo.
    #[test]
    fn la_correccion_respeta_el_presupuesto_conjunto() -> Result<(), Dato> {
        let previa = ejemplo();
        let minimo = previa.clone().corregir("a".into())?;
        let espacio = 5001 - minimo.indicaciones.chars().count();
        let exacta = previa.clone().corregir("ñ".repeat(espacio))?;
        assert_eq!(exacta.indicaciones.chars().count(), 5000);
        for texto in ["ñ".repeat(espacio + 1), "a\0b".to_string(), "\"".repeat(espacio)] {
            assert!(matches!(
                previa.clone().corregir(texto),
                Err(Dato("indicaciones", _))
            ));
        }
        Ok(())
    }

    // Aceptación: 033-R11. Una indicación corriente no activa el diseño del ejemplo.
    #[test]
    fn texto_libre_sin_portada_conserva_el_flujo_actual() -> Result<(), Dato> {
        let previa = Seleccion {
            indicaciones: "Sin selección de portada".into(),
            ..ejemplo()
        };
        let texto = "Estilos: premium\nTexto privado";
        let actual = previa.corregir(texto.into())?;
        assert_eq!(actual.indicaciones, texto);
        assert_eq!(actual.estilos(), ["premium"]);
        Ok(())
    }
}
