//! Fechas de prueba: la hora de Lima (UTC-5) sin la macro `datetime!`, que pide un `feature` de `time` no aprobado.

use time::{Date, Month, OffsetDateTime, PrimitiveDateTime, Time, UtcOffset};

/// El instante `año-mes-día hora:minuto` en Lima (UTC-5).
pub(crate) fn lima(anio: i32, mes: u8, dia: u8, hora: u8, minuto: u8) -> OffsetDateTime {
    let fecha = Date::from_calendar_date(anio, Month::try_from(mes).unwrap(), dia).unwrap();
    let momento = PrimitiveDateTime::new(fecha, Time::from_hms(hora, minuto, 0).unwrap());
    momento.assume_offset(UtcOffset::from_hms(-5, 0, 0).unwrap())
}
