//! Formato, proporción y estado de una publicación: los valores que acepta la base (`publicaciones.formato`,
//! `proporcion` y `estado`, `docs/bd/modelo.txt:128-129`) y el único cambio de estado que le toca al agente.

use crate::error::ErrorPublicacion;

/// Formatos que produce el agente (spec 012). La base admite también `leads` y `reel`; esos no son del agente.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Formato {
    Carrusel,
    Imagen,
    Flyer,
}

impl Formato {
    /// Texto tal como se guarda en `publicaciones.formato`.
    pub const fn como_texto(self) -> &'static str {
        match self {
            Self::Carrusel => "carrusel",
            Self::Imagen => "imagen",
            Self::Flyer => "flyer",
        }
    }

    /// Lee el formato desde su texto. `leads` y `reel` existen en la base pero el agente no los produce: se rechazan.
    pub fn desde_texto(texto: &str) -> Result<Self, ErrorPublicacion> {
        match texto {
            "carrusel" => Ok(Self::Carrusel),
            "imagen" => Ok(Self::Imagen),
            "flyer" => Ok(Self::Flyer),
            _ => Err(ErrorPublicacion::dato(
                "formato",
                "el agente produce carrusel, imagen o flyer",
            )),
        }
    }
}

/// Proporción de las láminas (`publicaciones.proporcion`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Proporcion {
    Retrato,
    Cuadrada,
}

impl Proporcion {
    /// Texto tal como se guarda en `publicaciones.proporcion`.
    pub const fn como_texto(self) -> &'static str {
        match self {
            Self::Retrato => "retrato",
            Self::Cuadrada => "cuadrada",
        }
    }

    /// Lee la proporción desde su texto; otra cosa es un dato inválido.
    pub fn desde_texto(texto: &str) -> Result<Self, ErrorPublicacion> {
        match texto {
            "retrato" => Ok(Self::Retrato),
            "cuadrada" => Ok(Self::Cuadrada),
            _ => Err(ErrorPublicacion::dato("proporcion", "usa retrato o cuadrada")),
        }
    }
}

/// Estado de una publicación (`publicaciones.estado`). Solo `Borrador → PorAprobar` es del agente; aprobar y devolver con
/// cambios son de Coordinación ([`Estado::aprobar`] y [`Estado::devolver`], spec 023); descartar llega en otra spec.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Estado {
    Borrador,
    PorAprobar,
    ConCambios,
    Aprobada,
    Descartada,
}

impl Estado {
    /// Texto tal como se guarda en `publicaciones.estado`.
    pub const fn como_texto(self) -> &'static str {
        match self {
            Self::Borrador => "borrador",
            Self::PorAprobar => "por_aprobar",
            Self::ConCambios => "con_cambios",
            Self::Aprobada => "aprobada",
            Self::Descartada => "descartada",
        }
    }

    /// Lee el estado desde su texto; uno desconocido es un dato inválido.
    pub fn desde_texto(texto: &str) -> Result<Self, ErrorPublicacion> {
        match texto {
            "borrador" => Ok(Self::Borrador),
            "por_aprobar" => Ok(Self::PorAprobar),
            "con_cambios" => Ok(Self::ConCambios),
            "aprobada" => Ok(Self::Aprobada),
            "descartada" => Ok(Self::Descartada),
            _ => Err(ErrorPublicacion::dato("estado", "estado desconocido")),
        }
    }

    /// El único movimiento que puede hacer el agente: `Borrador → PorAprobar`. Desde cualquier otro estado devuelve
    /// [`ErrorPublicacion::TransicionNoPermitida`]. No existe un método equivalente hacia `Aprobada` ni `Descartada`
    /// (requisito 8 de la spec 012). Lo usa [`crate::Publicacion::enviar_a_aprobacion`].
    pub fn tras_el_agente(self) -> Result<Self, ErrorPublicacion> {
        match self {
            Self::Borrador => Ok(Self::PorAprobar),
            otro => Err(ErrorPublicacion::TransicionNoPermitida {
                desde: otro.como_texto(),
                hacia: Self::PorAprobar.como_texto(),
            }),
        }
    }

    /// `PorAprobar → Aprobada`: lo aprueba Coordinación o sale directo cuando no necesita su revisión (023-R2, P1-A). Desde
    /// otro estado, [`ErrorPublicacion::CambioDeEstado`]. Lo usan los casos de uso de aprobación; el agente nunca lo llama.
    pub fn aprobar(self) -> Result<Self, ErrorPublicacion> {
        self.desde_por_aprobar(Self::Aprobada)
    }

    /// `PorAprobar → ConCambios`: Coordinación la devuelve con una nota (023-R3). Desde otro estado,
    /// [`ErrorPublicacion::CambioDeEstado`].
    pub fn devolver(self) -> Result<Self, ErrorPublicacion> {
        self.desde_por_aprobar(Self::ConCambios)
    }

    /// Las dos decisiones de Coordinación solo valen sobre lo que espera su decisión (023-R1).
    fn desde_por_aprobar(self, hacia: Self) -> Result<Self, ErrorPublicacion> {
        match self {
            Self::PorAprobar => Ok(hacia),
            otro => Err(ErrorPublicacion::CambioDeEstado {
                desde: otro.como_texto(),
                hacia: hacia.como_texto(),
            }),
        }
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn formatos_del_agente_van_y_vuelven_como_texto() {
        for f in [Formato::Carrusel, Formato::Imagen, Formato::Flyer] {
            assert_eq!(Formato::desde_texto(f.como_texto()).unwrap(), f);
        }
    }

    #[test]
    fn el_agente_no_produce_reels_ni_leads() {
        assert!(Formato::desde_texto("reel").is_err());
        assert!(Formato::desde_texto("leads").is_err());
        assert!(Formato::desde_texto("story").is_err());
    }

    #[test]
    fn proporcion_valida_y_desconocida() {
        assert_eq!(Proporcion::desde_texto("retrato").unwrap(), Proporcion::Retrato);
        assert_eq!(
            Proporcion::desde_texto("cuadrada").unwrap().como_texto(),
            "cuadrada"
        );
        assert!(Proporcion::desde_texto("horizontal").is_err());
    }

    #[test]
    fn estado_va_y_vuelve_como_texto_y_rechaza_desconocidos() {
        for e in [
            Estado::Borrador,
            Estado::PorAprobar,
            Estado::ConCambios,
            Estado::Aprobada,
            Estado::Descartada,
        ] {
            assert_eq!(Estado::desde_texto(e.como_texto()).unwrap(), e);
        }
        assert!(Estado::desde_texto("publicada").is_err());
    }

    #[test]
    fn el_agente_solo_pasa_de_borrador_a_por_aprobar() {
        assert_eq!(Estado::Borrador.tras_el_agente().unwrap(), Estado::PorAprobar);
    }

    // Aceptación: 023-R1
    #[test]
    fn coordinacion_solo_decide_lo_que_esta_por_aprobar() {
        assert_eq!(Estado::PorAprobar.aprobar().unwrap(), Estado::Aprobada);
        assert_eq!(Estado::PorAprobar.devolver().unwrap(), Estado::ConCambios);
        for desde in [
            Estado::Borrador,
            Estado::ConCambios,
            Estado::Aprobada,
            Estado::Descartada,
        ] {
            assert!(matches!(
                desde.aprobar(),
                Err(ErrorPublicacion::CambioDeEstado { .. })
            ));
            assert!(matches!(
                desde.devolver(),
                Err(ErrorPublicacion::CambioDeEstado { .. })
            ));
        }
    }

    // Aceptación: 023-R7
    #[test]
    fn el_agente_no_tiene_camino_a_aprobada_ni_a_con_cambios() {
        for desde in [
            Estado::Borrador,
            Estado::PorAprobar,
            Estado::ConCambios,
            Estado::Aprobada,
            Estado::Descartada,
        ] {
            if let Ok(hacia) = desde.tras_el_agente() {
                assert_eq!(hacia, Estado::PorAprobar, "desde {desde:?}");
            }
        }
    }

    #[test]
    fn el_agente_no_puede_aprobar_ni_descartar_ni_repetir() {
        for desde in [
            Estado::PorAprobar,
            Estado::ConCambios,
            Estado::Aprobada,
            Estado::Descartada,
        ] {
            assert!(matches!(
                desde.tras_el_agente(),
                Err(ErrorPublicacion::TransicionNoPermitida { .. })
            ));
        }
    }
}
