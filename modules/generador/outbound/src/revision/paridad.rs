//! Comparación reproducible de dos capturas del mismo tamaño, sin redimensionarlas.
use image::{ImageFormat, ImageReader, Limits, RgbaImage};
use serde_json::{Value, json};
use std::io::Cursor;

/// Limita el decodificador antes de leer los píxeles que el servicio declaró para la vista.
pub(super) fn leer(png: &[u8], ancho: u32, alto: u32) -> Option<RgbaImage> {
    let mut lector = ImageReader::with_format(Cursor::new(png), ImageFormat::Png);
    let mut topes = Limits::default();
    topes.max_image_width = Some(ancho.min(1440));
    topes.max_image_height = Some(alto.min(900));
    topes.max_alloc = Some(16 * 1024 * 1024);
    lector.limits(topes);
    let imagen = lector.decode().ok()?.into_rgba8();
    (imagen.dimensions() == (ancho, alto)).then_some(imagen)
}

/// Compara todos los píxeles de una vista contra el original previamente aprobado para esa pantalla.
pub fn comparar(
    original: &[u8],
    pagina: &[u8],
    ancho: u32,
    alto: u32,
    umbral: f64,
) -> Result<f64, &'static str> {
    if !umbral.is_finite() || umbral <= 0.0 || umbral >= 1.0 {
        return Err("Umbral de paridad inválido.");
    }
    let diferencia = diferencia(original, pagina, ancho, alto)?;
    if diferencia >= umbral {
        return Err("La diferencia visible requiere revisión.");
    }
    Ok(diferencia)
}

/// Calcula la fracción exacta de píxeles que cambiaron sin interpolar ni modificar las capturas.
fn diferencia(original: &[u8], pagina: &[u8], ancho: u32, alto: u32) -> Result<f64, &'static str> {
    let a = leer(original, ancho, alto).ok_or("Falta el original de esta vista.")?;
    let b = leer(pagina, ancho, alto).ok_or("La captura no corresponde a la vista.")?;
    let distintos = a.pixels().zip(b.pixels()).filter(|(x, y)| x != y).count();
    let diferencia = distintos as f64 / f64::from(ancho * alto);
    Ok(diferencia)
}

/// El último tramo puede ser más corto. Todo tramo conserva el ancho de la vista.
pub(super) fn alto_tramo(png: &[u8], ancho: u32, alto: u32) -> Option<u32> {
    let (w, h) = ImageReader::with_format(Cursor::new(png), ImageFormat::Png)
        .into_dimensions()
        .ok()?;
    (w == ancho && (1..=alto).contains(&h)).then_some(h)
}

/// La portada empieza en png_hex y continúa en los tramos de su propia medida.
fn portada(r: &Value, ancho: u32, alto: u32) -> Option<Vec<&str>> {
    let vistas = r["vistas"].as_array()?;
    if vistas.len() != 2 {
        return None;
    }
    let v = vistas.iter().find(|v| v["ancho"] == ancho && v["alto"] == alto)?;
    let m = v["medidas"]
        .as_array()?
        .iter()
        .find(|m| m["pagina"] == "landing")?;
    if !m["avisos"].as_array()?.is_empty() {
        return None;
    }
    let resto = m["tramos_png_hex"].as_array()?;
    let mut todos = vec![v["png_hex"].as_str()?];
    for trama in resto {
        todos.push(trama.as_str()?);
    }
    Some(todos)
}

/// La comparación distingue el umbral técnico de una aprobación humana. Ningún píxel diferente se da por aceptado.
pub fn contrastar(original: &Value, pagina: &Value, umbral: f64) -> Result<Vec<Value>, &'static str> {
    if !umbral.is_finite() || umbral <= 0. || umbral >= 1. {
        return Err("Umbral de paridad inválido.");
    }
    let mut informe = Vec::new();
    for (ancho, alto) in super::VISTAS {
        let (Some(a), Some(b)) = (portada(original, ancho, alto), portada(pagina, ancho, alto)) else {
            informe
                .push(json!({"ancho":ancho,"coincide":false,"motivo":"Faltan vistas completas sin avisos."}));
            continue;
        };
        if a.len() != b.len() {
            informe.push(
                json!({"ancho":ancho,"coincide":false,"tramos_original":a.len(),"tramos_pagina":b.len()}),
            );
        }
        for (n, (x, y)) in a.iter().zip(&b).enumerate() {
            let medir = || {
                let x = hex::decode(x).ok()?;
                let y = hex::decode(y).ok()?;
                let h = if n > 0 && n + 1 == a.len() {
                    alto_tramo(&x, ancho, alto)?
                } else {
                    alto
                };
                diferencia(&x, &y, ancho, h).ok()
            };
            let d = medir();
            informe.push(json!({"ancho":ancho,"tramo":n+1,"diferencia":d,
                "bajo_umbral":d.is_some_and(|valor|valor<umbral),"coincide":d==Some(0.)}));
        }
    }
    Ok(informe)
}
#[cfg(test)]
mod pruebas {
    use super::*;
    use image::{DynamicImage, Rgba};

    /// Un último tramo más corto sigue siendo obligatorio y se compara íntegramente.
    #[test]
    fn falta_un_tramo() -> Result<(), Box<dyn std::error::Error>> {
        // Aceptación: 033-R11
        let mut vistas = Vec::new();
        for (ancho, alto) in super::super::VISTAS {
            let png = |h| -> image::ImageResult<String> {
                let mut buffer = Cursor::new(Vec::new());
                DynamicImage::new_rgb8(ancho, h).write_to(&mut buffer, ImageFormat::Png)?;
                Ok(hex::encode(buffer.into_inner()))
            };
            vistas.push(json!({"ancho":ancho,"alto":alto,"png_hex":png(alto)?,
                "medidas":[{"pagina":"landing","avisos":[],"tramos_png_hex":[png(50)?]}]}));
        }
        let a = json!({"vistas":vistas});
        let mut b = a.clone();
        assert!(contrastar(&a, &b, 0.01)?.iter().all(|v| v["coincide"] == true));
        b["vistas"][0]["medidas"][0]["tramos_png_hex"] = json!([]);
        assert!(contrastar(&a, &b, 0.01)?.iter().any(|v| v["coincide"] == false));
        Ok(())
    }

    /// Genera dos vistas en memoria y cambia una franja que la comparación debe detectar.
    #[test]
    fn un_cambio_de_color_no_pasa_por_paridad() -> Result<(), Box<dyn std::error::Error>> {
        // Aceptación: 033-R11
        for (ancho, alto) in [(390, 844), (1440, 900)] {
            let mut imagen = RgbaImage::new(ancho, alto);
            let png = |foto: RgbaImage| -> image::ImageResult<Vec<u8>> {
                let mut bytes = Cursor::new(Vec::new());
                DynamicImage::ImageRgba8(foto).write_to(&mut bytes, ImageFormat::Png)?;
                Ok(bytes.into_inner())
            };
            let a = png(imagen.clone())?;
            for pixel in imagen.pixels_mut().take((ancho * 10) as usize) {
                *pixel = Rgba([255, 0, 0, 255]);
            }
            let b = png(imagen)?;
            assert_eq!(comparar(&a, &a, ancho, alto, 0.001)?, 0.);
            assert!(comparar(&a, &b, ancho, alto, 0.001).is_err());
            assert!(comparar(&a, &b, ancho, alto, 0.05).is_ok());
            assert!(comparar(&a, &b, ancho, alto - 1, 0.05).is_err());
            assert!(comparar(&a, &b, ancho, alto, f64::NAN).is_err());
            assert!(comparar(&[], &b, ancho, alto, 0.05).is_err());
        }
        Ok(())
    }
}
