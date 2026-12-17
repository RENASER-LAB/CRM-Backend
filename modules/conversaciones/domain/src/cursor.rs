//! Los cursores de las páginas de chats: dónde quedó la página para pedir la siguiente. Viajan como texto opaco por la API.

use kernel::{ConversacionId, MensajeId};
use std::fmt;
use std::str::FromStr;
use time::OffsetDateTime;
use uuid::Uuid;

/// El cursor que llegó no se puede leer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("el cursor no es válido")]
pub struct CursorInvalido;

/// Convierte microsegundos desde 1970 en una fecha; `None` si se sale del rango.
fn desde_micros(micros: i128) -> Option<OffsetDateTime> {
    OffsetDateTime::from_unix_timestamp_nanos(micros.checked_mul(1000)?).ok()
}

/// Microsegundos desde 1970 de una fecha: PostgreSQL guarda microsegundos, así que no se pierde nada.
fn micros(fecha: OffsetDateTime) -> i128 {
    fecha.unix_timestamp_nanos() / 1000
}

/// Dónde quedó una página de la bandeja: el puesto del estado, el último mensaje y el id del último chat devuelto. Viaja
/// como `<puesto>_<microsegundos>_<uuid>`. La bandeja va por puesto ascendente y, dentro de cada uno, del más reciente al
/// más antiguo.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CursorBandeja {
    pub rango: u8,
    pub ultimo_mensaje_en: OffsetDateTime,
    pub id: ConversacionId,
}

impl fmt::Display for CursorBandeja {
    /// `<puesto>_<microsegundos>_<uuid>`.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}_{}_{}", self.rango, micros(self.ultimo_mensaje_en), self.id)
    }
}

impl FromStr for CursorBandeja {
    type Err = CursorInvalido;

    /// Lee lo que escribe [`fmt::Display`]; cualquier otra cosa es [`CursorInvalido`].
    fn from_str(texto: &str) -> Result<Self, CursorInvalido> {
        let mut partes = texto.splitn(3, '_');
        let (Some(rango), Some(m), Some(id)) = (partes.next(), partes.next(), partes.next()) else {
            return Err(CursorInvalido);
        };
        let rango: u8 = rango.parse().map_err(|_| CursorInvalido)?;
        if rango > 2 {
            return Err(CursorInvalido);
        }
        let m: i128 = m.parse().map_err(|_| CursorInvalido)?;
        Ok(Self {
            rango,
            ultimo_mensaje_en: desde_micros(m).ok_or(CursorInvalido)?,
            id: ConversacionId::desde(Uuid::parse_str(id).map_err(|_| CursorInvalido)?),
        })
    }
}

/// Dónde quedó una página de mensajes: la fecha y el id del mensaje más antiguo que se devolvió. Los mensajes se piden de
/// los más nuevos hacia atrás; la página siguiente trae los anteriores a este punto. Viaja como `<microsegundos>_<uuid>`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CursorMensajes {
    pub enviado_en: OffsetDateTime,
    pub id: MensajeId,
}

impl fmt::Display for CursorMensajes {
    /// `<microsegundos>_<uuid>`.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}_{}", micros(self.enviado_en), self.id)
    }
}

impl FromStr for CursorMensajes {
    type Err = CursorInvalido;

    /// Lee lo que escribe [`fmt::Display`]; cualquier otra cosa es [`CursorInvalido`].
    fn from_str(texto: &str) -> Result<Self, CursorInvalido> {
        let (m, id) = texto.split_once('_').ok_or(CursorInvalido)?;
        let m: i128 = m.parse().map_err(|_| CursorInvalido)?;
        Ok(Self {
            enviado_en: desde_micros(m).ok_or(CursorInvalido)?,
            id: MensajeId::desde(Uuid::parse_str(id).map_err(|_| CursorInvalido)?),
        })
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn el_cursor_de_la_bandeja_ida_y_vuelta() {
        let c = CursorBandeja {
            rango: 2,
            ultimo_mensaje_en: OffsetDateTime::from_unix_timestamp_nanos(1_765_000_000_123_456_000).unwrap(),
            id: ConversacionId::desde(Uuid::from_u128(7)),
        };
        assert_eq!(c.to_string().parse::<CursorBandeja>(), Ok(c));
    }

    #[test]
    fn el_cursor_de_mensajes_ida_y_vuelta() {
        let c = CursorMensajes {
            enviado_en: OffsetDateTime::from_unix_timestamp_nanos(1_765_000_000_999_999_000).unwrap(),
            id: MensajeId::desde(Uuid::from_u128(9)),
        };
        assert_eq!(c.to_string().parse::<CursorMensajes>(), Ok(c));
    }

    #[test]
    fn un_cursor_inventado_se_rechaza() {
        let id = Uuid::from_u128(1);
        for malo in [
            "",
            "x",
            "1_2",
            "9_5_x",
            // Los rangos son 0 (esperando), 1 (equipo) y 2 (cerrada): el 3 era del bot, retirado.
            &format!("3_5_{id}"),
            &format!("4_5_{id}"),
            &format!("0_abc_{id}"),
            &format!("0__{id}"),
        ] {
            assert_eq!(malo.parse::<CursorBandeja>(), Err(CursorInvalido), "{malo}");
        }
        for malo in ["", "x", "1_x", "x_1", &format!("{}_{id}", i128::MAX)] {
            assert_eq!(malo.parse::<CursorMensajes>(), Err(CursorInvalido), "{malo}");
        }
    }
}
