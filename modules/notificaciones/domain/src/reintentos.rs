//! La política de reintentos y lo que se decide tras cada intento de envío.

use std::time::Duration;

/// Por qué no se mandó un correo, en una frase corta fija y sin datos sensibles: nunca el correo del destinatario, la
/// clave ni el texto que devolvió el servidor. Es lo que se guarda como último error y lo que va a las trazas.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Motivo(String);

impl Motivo {
    pub const MAX: usize = 200;

    /// Deja el motivo en una sola línea (los caracteres de control pasan a espacios) y lo corta a [`Self::MAX`].
    pub fn nuevo(texto: &str) -> Self {
        let una_linea: String = texto
            .chars()
            .map(|c| if c.is_control() { ' ' } else { c })
            .take(Self::MAX)
            .collect();
        Self(una_linea)
    }

    /// El motivo como texto.
    pub fn como_texto(&self) -> &str {
        &self.0
    }
}

/// El motivo de un envío que ya no tiene intentos y se tomó otra vez (el servicio se cayó en cada intento).
pub const MOTIVO_SIN_INTENTOS: &str = "se agotaron los intentos sin confirmar el envío";

/// Cómo falló un intento de envío. Lo decide el adaptador de salida según lo que respondió el servidor de correo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FalloEnvio {
    /// Puede arreglarse esperando: sin conexión, tiempo agotado, respuesta 4xx o TLS que no se pudo establecer.
    Transitorio(Motivo),
    /// No se arregla reintentando: el servidor rechazó el correo (5xx) o la dirección no es válida.
    Permanente(Motivo),
}

/// Cuántas veces se intenta y cuánto se espera entre intentos: la espera se duplica en cada intento hasta un máximo.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PoliticaReintentos {
    tope_intentos: u32,
    espera_base: Duration,
    espera_maxima: Duration,
}

impl PoliticaReintentos {
    /// El tope se lleva a 1 como mínimo y la espera máxima a la base como mínimo.
    pub fn nueva(tope_intentos: u32, espera_base: Duration, espera_maxima: Duration) -> Self {
        Self {
            tope_intentos: tope_intentos.max(1),
            espera_base,
            espera_maxima: espera_maxima.max(espera_base),
        }
    }

    /// El máximo de intentos de un envío, contando el primero.
    pub const fn tope_intentos(&self) -> u32 {
        self.tope_intentos
    }

    /// Cuánto esperar tras el intento número `intentos` (1 es el primero): la base, el doble, el cuádruple… sin pasar de
    /// la espera máxima.
    pub fn espera_tras(&self, intentos: u32) -> Duration {
        let factor = 1u32.checked_shl(intentos.saturating_sub(1)).unwrap_or(u32::MAX);
        self.espera_base
            .checked_mul(factor)
            .map_or(self.espera_maxima, |e| e.min(self.espera_maxima))
    }
}

/// Qué sigue para un envío después de un intento. La aplica el almacén de la cola.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Decision {
    /// El servidor lo aceptó: queda `enviado`.
    Enviado,
    /// Falló por algo pasajero: vuelve a `pendiente` y se reintenta tras la espera.
    Reintentar { espera: Duration, motivo: Motivo },
    /// No se intenta más: queda `fallido`.
    Fallido { motivo: Motivo },
}

#[cfg(test)]
mod pruebas {
    use super::*;

    // Aceptación: 010-R5
    #[test]
    fn la_espera_se_duplica_y_no_pasa_del_maximo() {
        let p = PoliticaReintentos::nueva(8, Duration::from_secs(30), Duration::from_secs(300));
        let esperas: Vec<u64> = (1..=6).map(|i| p.espera_tras(i).as_secs()).collect();
        assert_eq!(esperas, vec![30, 60, 120, 240, 300, 300]);
    }

    #[test]
    fn un_numero_de_intento_enorme_no_desborda() {
        let p = PoliticaReintentos::nueva(8, Duration::from_secs(30), Duration::from_secs(300));
        assert_eq!(p.espera_tras(u32::MAX), Duration::from_secs(300));
        assert_eq!(p.espera_tras(0), Duration::from_secs(30));
    }

    #[test]
    fn la_politica_corrige_valores_imposibles() {
        let p = PoliticaReintentos::nueva(0, Duration::from_secs(10), Duration::from_secs(1));
        assert_eq!(p.tope_intentos(), 1);
        assert_eq!(p.espera_tras(1), Duration::from_secs(10));
    }

    // Aceptación: 010-R14
    #[test]
    fn el_motivo_queda_en_una_linea_y_corto() {
        let m = Motivo::nuevo(&format!("a\r\nb{}", "x".repeat(500)));
        assert!(!m.como_texto().contains('\n'));
        assert_eq!(m.como_texto().chars().count(), Motivo::MAX);
    }
}
