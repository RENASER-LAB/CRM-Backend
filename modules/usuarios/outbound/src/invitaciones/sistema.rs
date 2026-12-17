//! Lo que el caso de uso pide de afuera y no es de nadie más: la hora del sistema y el generador de tokens.

use std::fmt::Write as _;
use time::OffsetDateTime;
use usuarios_application::ports::outbound::{GeneradorDeTokens, Reloj};
use uuid::Uuid;

/// [`Reloj`] con la hora del sistema.
#[derive(Debug, Clone, Copy, Default)]
pub struct RelojDeInvitaciones;

impl Reloj for RelojDeInvitaciones {
    /// La hora de ahora, en UTC.
    fn ahora(&self) -> OffsetDateTime {
        OffsetDateTime::now_utc()
    }
}

/// [`GeneradorDeTokens`] con dos `Uuid::new_v4` (el generador aleatorio del sistema operativo, vía `getrandom`): 64 caracteres
/// hexadecimales con 244 bits al azar. No se escribe criptografía a mano ni se suma un crate (`no-inventar.md`).
#[derive(Debug, Clone, Copy, Default)]
pub struct TokensAleatorios;

impl GeneradorDeTokens for TokensAleatorios {
    /// Une dos UUID v4 sin guiones. Cada llamada da un token distinto.
    fn nuevo(&self) -> String {
        let mut t = String::with_capacity(64);
        for _ in 0..2 {
            // Escribir en un `String` nunca falla.
            let _ = write!(t, "{}", Uuid::new_v4().simple());
        }
        t
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn el_token_mide_64_hexadecimales_y_nunca_se_repite() {
        let g = TokensAleatorios;
        let (a, b) = (g.nuevo(), g.nuevo());
        assert_eq!(a.len(), 64);
        assert!(a.chars().all(|c| c.is_ascii_hexdigit()));
        assert_ne!(a, b);
    }

    #[test]
    fn el_reloj_da_la_hora_de_ahora() {
        let antes = OffsetDateTime::now_utc();
        assert!(RelojDeInvitaciones.ahora() >= antes);
    }
}
