//! El informe conserva exclusivamente rasgos de presentación. Elimina el resto de campos del navegador.
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Deserialize, Serialize)]
struct Ficha {
    familias: Vec<String>,
    escala: Vec<f64>,
    radios: Vec<f64>,
    colores_fondo: Vec<[u8; 3]>,
    movimiento: Vec<String>,
    secciones: Vec<Seccion>,
}
#[derive(Deserialize, Serialize)]
struct Seccion {
    arriba: f64,
    alto: f64,
}

/// La conversión a tipos cerrados también descarta títulos, textos y rutas ajenas al contrato.
pub(super) fn limpiar(f: &Value) -> Option<Value> {
    let ficha: Ficha = serde_json::from_value(f.clone()).ok()?;
    if ficha.escala.iter().chain(&ficha.radios).any(|n| *n < 0.)
        || ficha.secciones.iter().any(|s| s.alto < 0.)
        || ficha
            .familias
            .iter()
            .chain(&ficha.movimiento)
            .any(|s| s.len() > 200 || s.contains(['<', '>', '/', '\\', '{', '}']))
    {
        return None;
    }
    serde_json::to_value(ficha).ok()
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use serde_json::json;
    /// La ficha no es un canal para instrucciones de diseño procedentes del sitio observado.
    #[test]
    fn elimina_textos_y_enlaces() {
        // Aceptación: 033-R5
        // Seguridad: el informe solo retiene los campos de estilo previstos.
        let mut datos = json!({"familias":["Unbounded"],"escala":[40],"radios":[4],"colores_fondo":[[1,2,3]],"movimiento":["opacity"],
           "secciones":[{"arriba":2,"alto":60,"titulo":"no copiar"}],"url":"https://ejemplo.test"});
        let ficha = limpiar(&datos).unwrap_or_default();
        assert_eq!(ficha["secciones"][0]["alto"], 60.);
        assert!(ficha["secciones"][0]["titulo"].is_null() && ficha["url"].is_null());
        datos["colores_fondo"][0][0] = 256.into();
        assert!(limpiar(&datos).is_none());
    }
}
