//! Comparación reproducible de dos capturas del mismo tamaño, sin redimensionarlas.
use image::{ImageFormat, ImageReader, Limits, RgbaImage};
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
    let a = leer(original, ancho, alto).ok_or("Falta el original de esta vista.")?;
    let b = leer(pagina, ancho, alto).ok_or("La captura no corresponde a la vista.")?;
    let distintos = a.pixels().zip(b.pixels()).filter(|(x, y)| x != y).count();
    let diferencia = distintos as f64 / f64::from(ancho * alto);
    if diferencia >= umbral {
        return Err("La diferencia visible requiere revisión.");
    }
    Ok(diferencia)
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use image::{DynamicImage, Rgba};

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
