//! Reglas de cada red social: cuántos hashtags y cuántos caracteres admite el texto. Las decide cada cliente y
//! llegan de fuera (`publicaciones.reglas_red`, plan 012 §P7): este módulo no fija ningún número.
//! n8n las tenía fijas por red (`build_workflows.py:722` y `:6603`); aquí son un dato de la marca.

use crate::error::ErrorPublicacion;

/// Redes donde se publica (`reglas_red.plataforma`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Plataforma {
    Instagram,
    Facebook,
    Tiktok,
}

impl Plataforma {
    /// Texto tal como se guarda.
    pub const fn como_texto(self) -> &'static str {
        match self {
            Self::Instagram => "instagram",
            Self::Facebook => "facebook",
            Self::Tiktok => "tiktok",
        }
    }

    /// Lee la red desde su texto; otra red es un dato inválido.
    pub fn desde_texto(texto: &str) -> Result<Self, ErrorPublicacion> {
        match texto {
            "instagram" => Ok(Self::Instagram),
            "facebook" => Ok(Self::Facebook),
            "tiktok" => Ok(Self::Tiktok),
            _ => Err(ErrorPublicacion::dato(
                "plataforma",
                "usa instagram, facebook o tiktok",
            )),
        }
    }
}

/// Tope de una red para una marca: máximo de hashtags y de caracteres del texto. Lo usan
/// [`crate::normalizar_hashtags`], [`crate::Caption`] y los avisos de caption.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReglaRed {
    plataforma: Plataforma,
    max_hashtags: usize,
    max_caracteres: usize,
}

impl ReglaRed {
    /// Valida la regla: el texto necesita al menos 1 caracter de tope. Cero hashtags es válido (un cliente puede no
    /// querer ninguno); el tope real de cada red lo conoce quien configura la marca, no este dominio.
    pub fn nueva(
        plataforma: Plataforma,
        max_hashtags: usize,
        max_caracteres: usize,
    ) -> Result<Self, ErrorPublicacion> {
        if max_caracteres == 0 {
            return Err(ErrorPublicacion::dato(
                "max_caracteres",
                "debe ser mayor que cero",
            ));
        }
        Ok(Self {
            plataforma,
            max_hashtags,
            max_caracteres,
        })
    }

    pub fn plataforma(&self) -> Plataforma {
        self.plataforma
    }
    pub fn max_hashtags(&self) -> usize {
        self.max_hashtags
    }
    pub fn max_caracteres(&self) -> usize {
        self.max_caracteres
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn plataforma_va_y_vuelve_como_texto() {
        for p in [Plataforma::Instagram, Plataforma::Facebook, Plataforma::Tiktok] {
            assert_eq!(Plataforma::desde_texto(p.como_texto()).unwrap(), p);
        }
        assert!(Plataforma::desde_texto("x").is_err());
    }

    #[test]
    fn la_regla_guarda_lo_que_decide_el_cliente() {
        let r = ReglaRed::nueva(Plataforma::Tiktok, 4, 1500).unwrap();
        assert_eq!((r.max_hashtags(), r.max_caracteres()), (4, 1500));
        assert_eq!(r.plataforma(), Plataforma::Tiktok);
    }

    #[test]
    fn sin_caracteres_de_tope_la_regla_no_existe() {
        assert!(ReglaRed::nueva(Plataforma::Instagram, 5, 0).is_err());
    }

    #[test]
    fn cero_hashtags_es_una_decision_valida() {
        assert!(ReglaRed::nueva(Plataforma::Facebook, 0, 5000).is_ok());
    }
}
