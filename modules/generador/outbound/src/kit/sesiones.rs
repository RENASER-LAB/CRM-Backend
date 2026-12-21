//! Los datos de agenda salen del CRM. La vista previa y la página publicada muestran el mismo horario.
use serde_json::Value;
use time::{OffsetDateTime, UtcOffset, format_description::well_known::Rfc3339};

/// Prepara los campos de Dato y distingue el inicio del final para la cuenta regresiva.
pub(crate) fn preparar(c: &mut Value) -> Result<(), String> {
    let Some(sesiones) = c["sesiones"].as_array_mut() else {
        return Ok(());
    };
    for s in sesiones {
        let inicio = lima(&s["inicia_en"])?;
        s["fecha"] = fecha(inicio).into();
        s["hora_inicio"] = hora(inicio).into();
        if !s["termina_en"].is_null() {
            s["hora_fin"] = hora(lima(&s["termina_en"])?).into();
        }
        if !s["hora_registro"].is_null() {
            s["registro_en"] = s["hora_registro"].clone();
            s["hora_registro"] = hora(lima(&s["registro_en"])?).into();
        }
    }
    Ok(())
}

/// Convierte el instante explícito de la API a la zona peruana del sitio de referencia.
fn lima(valor: &Value) -> Result<OffsetDateTime, String> {
    let error = "La sesión necesita fecha y hora con zona.";
    let zona = UtcOffset::from_hms(-5, 0, 0).map_err(|_| error)?;
    OffsetDateTime::parse(valor.as_str().ok_or(error)?, &Rfc3339)
        .map_err(|_| error)?
        .checked_to_offset(zona)
        .ok_or_else(|| error.to_owned())
}

/// Reproduce la fecha larga del cartel original, incluso al cambiar el día entre UTC y Lima.
fn fecha(t: OffsetDateTime) -> String {
    let dias = [
        "lunes",
        "martes",
        "miércoles",
        "jueves",
        "viernes",
        "sábado",
        "domingo",
    ];
    let meses = [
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
    ];
    let dia = dias[usize::from(t.weekday().number_days_from_monday())];
    let mes = meses[usize::from(u8::from(t.month())) - 1];
    format!("{dia} {} de {mes}", t.day())
}

/// Usa espacios inseparables para evitar que la indicación de mañana o tarde quede partida.
fn hora(t: OffsetDateTime) -> String {
    let periodo = if t.hour() < 12 { "a." } else { "p." };
    let h = (t.hour() + 11) % 12 + 1;
    format!("{h}:{:02}\u{a0}{periodo}\u{a0}m.", t.minute())
}
