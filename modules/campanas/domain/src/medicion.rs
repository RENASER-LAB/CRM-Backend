//! La medición de una landing (R28): el prefijo de los eventos y hasta 7 etapas del embudo, cada una con su disparador. El nombre
//! que va al Pixel es `Etapa_<prefijo>_<Nombre>` y no pasa de 50 caracteres. Se guarda entero en `landings.etapas`.

use crate::error::{ErrorCampanas, dato};
use std::collections::HashSet;

/// Cuántas etapas puede tener una landing.
pub const MAX_ETAPAS: usize = 7;
const NOMBRE_PIXEL_MAX: usize = 50;

/// Una etapa: su nombre y cuándo se dispara.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Etapa {
    pub nombre: String,
    pub disparador: String,
}

/// ¿Solo letras ASCII, dígitos o `_`, de 1 a `max`?
fn palabra(t: &str, max: usize) -> bool {
    !t.is_empty() && t.len() <= max && t.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

/// El prefijo de los eventos: de 1 a 20 letras, dígitos o `_`.
pub fn validar_prefijo(prefijo: &str) -> Result<(), ErrorCampanas> {
    if palabra(prefijo, 20) {
        Ok(())
    } else {
        Err(dato("prefijo_eventos", "de 1 a 20 letras, dígitos o _"))
    }
}

/// El nombre que llega al Pixel.
pub fn nombre_de_etapa(prefijo: &str, etapa: &str) -> String {
    format!("Etapa_{prefijo}_{etapa}")
}

/// ¿El disparador es uno de los de hoy? `entro`, `seccion:<id>`, `bajo:25|50|75|100`, `clic:registro|whatsapp|pago`,
/// `formulario`, `paso:<n>`, `registro` o `califico`.
fn disparador_valido(d: &str) -> bool {
    match d.split_once(':') {
        None => matches!(d, "entro" | "formulario" | "registro" | "califico"),
        Some(("seccion", id)) => {
            !id.is_empty()
                && id.len() <= 40
                && id
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        }
        Some(("bajo", p)) => matches!(p, "25" | "50" | "75" | "100"),
        Some(("clic", c)) => matches!(c, "registro" | "whatsapp" | "pago"),
        Some(("paso", n)) => n.parse::<u8>().is_ok_and(|n| (1..=20).contains(&n)) && !n.starts_with('0'),
        Some(_) => false,
    }
}

/// Revisa las etapas: hasta 7, nombres sin repetir y de letras, dígitos o `_`, el nombre del Pixel de hasta 50 caracteres y
/// un disparador conocido.
pub fn validar_etapas(prefijo: &str, etapas: &[Etapa]) -> Result<(), ErrorCampanas> {
    validar_prefijo(prefijo)?;
    if etapas.len() > MAX_ETAPAS {
        return Err(dato("etapas", "hasta 7 etapas"));
    }
    let mut vistos = HashSet::new();
    for e in etapas {
        if !palabra(&e.nombre, 40) || !vistos.insert(e.nombre.as_str()) {
            return Err(dato(
                "etapas.nombre",
                "nombres de letras, dígitos o _, sin repetir",
            ));
        }
        if nombre_de_etapa(prefijo, &e.nombre).len() > NOMBRE_PIXEL_MAX {
            return Err(dato(
                "etapas.nombre",
                "el nombre del evento del Pixel no pasa de 50 caracteres",
            ));
        }
        if !disparador_valido(&e.disparador) {
            return Err(dato("etapas.disparador", "disparador desconocido"));
        }
    }
    Ok(())
}

#[cfg(test)]
mod pruebas {
    use super::*;

    fn e(n: &str, d: &str) -> Etapa {
        Etapa {
            nombre: n.into(),
            disparador: d.into(),
        }
    }

    #[test]
    fn las_etapas_se_validan() {
        let ok = vec![
            e("Entro", "entro"),
            e("Bajo50", "bajo:50"),
            e("Paso2", "paso:2"),
            e("Precio", "seccion:precio"),
        ];
        assert!(validar_etapas("Taller", &ok).is_ok());
        assert!(validar_etapas("Taller", &vec![e("A", "entro"); 8]).is_err());
        assert!(validar_etapas("Taller", &[e("A", "entro"), e("A", "registro")]).is_err());
        for malo in [
            "bajo:30",
            "clic:otro",
            "paso:0",
            "paso:07",
            "seccion:",
            "seccion:Mayús",
            "nada",
            "entro:",
        ] {
            assert!(validar_etapas("T", &[e("A", malo)]).is_err(), "{malo}");
        }
        assert!(
            validar_etapas("Taller2026", &[e(&"N".repeat(40), "entro")]).is_err(),
            "pasa de 50"
        );
        assert!(validar_etapas("con espacio", &ok).is_err());
        assert_eq!(nombre_de_etapa("Taller", "Entro"), "Etapa_Taller_Entro");
    }
}
