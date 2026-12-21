//! Detectores del HTML recibido. El adaptador entrega solo texto visible y campos del mismo formulario.
use time::{Date, Month};
use uuid::Uuid;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hallazgo {
    pub tipo: &'static str,
    pub bloquea: bool,
    pub cita: String,
    pub sugerencia: &'static str,
    pub ia: bool,
}

/// Limita la cita al tamaño permitido por la tabla, sin partir caracteres.
pub fn hallazgo(tipo: &'static str, bloquea: bool, cita: &str, sugerencia: &'static str) -> Hallazgo {
    Hallazgo {
        tipo,
        bloquea,
        cita: cita.chars().take(2000).collect(),
        sugerencia,
        ia: false,
    }
}

/// Una sugerencia del juez local solo entra si se puede señalar literalmente en la página.
pub fn citado(texto: &str, cita: &str) -> Option<Hallazgo> {
    let cita = cita.trim();
    if cita.is_empty() || !texto.contains(cita) {
        return None;
    }
    let mut h = hallazgo(
        "contenido",
        false,
        cita,
        "Comprueba que esta afirmación del anuncio sigue vigente.",
    );
    h.ia = true;
    Some(h)
}

/// Acepta día/mes/año, día-mes-año y el orden ISO sin confundir un teléfono con una fecha.
fn numerica(s: &str) -> Option<(i32, u8, u8)> {
    let mut partes = s.split(['/', '-']);
    let (a, m, b) = (partes.next()?, partes.next()?, partes.next()?);
    if partes.next().is_some() || m.len() > 2 {
        return None;
    }
    let (y, d) = if a.len() == 4 { (a, b) } else { (b, a) };
    if y.len() != 4 || d.len() > 2 {
        return None;
    }
    Some((y.parse().ok()?, m.parse().ok()?, d.parse().ok()?))
}

/// Lee fechas expresadas en castellano, con año opcional. El año cero representa una mención sin año.
fn escrita(p: &[&str]) -> Option<(i32, u8, u8)> {
    let d: u8 = p.first()?.parse().ok()?;
    let i = if p.get(1) == Some(&"de") { 2 } else { 1 };
    let m = [
        "enero",
        "febrero",
        "marzo",
        "abril",
        "mayo",
        "junio",
        "julio",
        "agosto",
        "septiembre",
        "octubre",
        "noviembre",
        "diciembre",
    ]
    .iter()
    .position(|v| *v == *p.get(i).unwrap_or(&""))? as u8
        + 1;
    let j = i + 1 + usize::from(matches!(p.get(i + 1), Some(&"de" | &"del")));
    let y = p
        .get(j)
        .filter(|v| v.len() == 4)
        .and_then(|v| v.parse().ok())
        .unwrap_or(0);
    Some((y, m, d))
}

/// Contrasta las menciones con la agenda completa y distingue el día fijo de las otras opciones del evento.
pub fn fechas(texto: &str, agenda: &[(Uuid, Date)], fija: Option<Uuid>) -> Vec<Hallazgo> {
    let t = texto.to_lowercase().replace("setiembre", "septiembre");
    let palabras = t
        .split(|c: char| !c.is_alphanumeric() && c != '/' && c != '-')
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>();
    let mut vista = false;
    let mut otra = false;
    let mut hallazgos = vec![];
    for (i, token) in palabras.iter().enumerate() {
        let Some((y, m, d)) = numerica(token).or_else(|| escrita(&palabras[i..])) else {
            continue;
        };
        let mut coincide = false;
        for (id, fecha) in agenda {
            if (y == 0 || y == fecha.year())
                && Month::try_from(m).ok() == Some(fecha.month())
                && d == fecha.day()
            {
                coincide = true;
                if Some(*id) == fija {
                    vista = true;
                } else {
                    otra = true;
                }
            }
        }
        if !coincide && hallazgos.len() < 20 {
            let fecha = if y == 0 {
                format!("{d:02}/{m:02}")
            } else {
                format!("{d:02}/{m:02}/{y}")
            };
            if !hallazgos.iter().any(|h: &Hallazgo| h.cita == fecha) {
                hallazgos.push(hallazgo(
                    "fecha",
                    true,
                    &fecha,
                    "La fecha no figura en la agenda del evento.",
                ));
            }
        }
    }
    if fija.is_some() && !vista {
        hallazgos.push(hallazgo(
            "dia_campana",
            true,
            "",
            "Incluye el día elegido para la campaña.",
        ));
    }
    if fija.is_some() && otra {
        hallazgos.push(hallazgo(
            "otros_dias",
            false,
            "",
            "Comprueba si quieres ofrecer también los otros días del evento.",
        ));
    }
    hallazgos
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod pruebas {
    use super::*;
    /// Cubre una fecha ajena, ausencia del día fijo, otro día válido y una cita inventada.
    #[test]
    fn comprueba_la_agenda_y_la_cita() {
        // Aceptación: 035-R2
        let a = Uuid::from_u128(1);
        let b = Uuid::from_u128(2);
        let agenda = [
            (a, Date::from_calendar_date(2027, Month::March, 5).unwrap()),
            (b, Date::from_calendar_date(2027, Month::March, 6).unwrap()),
        ];
        assert_eq!(
            fechas("El 4 de marzo de 2027", &agenda, Some(a))
                .iter()
                .filter(|h| h.bloquea)
                .count(),
            2
        );
        let h = fechas("2027-03-05 y 6 de marzo", &agenda, Some(a));
        assert_eq!(h.len(), 1);
        assert!(!h[0].bloquea);
        assert!(fechas("05/03/2027", &agenda, Some(a)).is_empty());
        assert!(citado("Fecha válida", "Fecha inventada").is_none());
        assert!(citado("Fecha válida", "Fecha").is_some());
    }
}
