//! La fecha de un evento: cuándo empieza y termina, modalidad, lugar, enlace y cupos. Un evento tiene una o más fechas. No
//! se puede construir una que termine antes (ni a la vez) de empezar (el CHECK `termina_en > inicia_en` del plan §2). Porta
//! `yaPaso` del frontend para separar próximos y realizados. La hora entra como dato (ARCH-05).

use crate::textos::{enlace_web, texto_corto};
use crate::{cupos::Cupos, error::ErrorEventos};
use time::OffsetDateTime;

/// Cómo se asiste: la base admite presencial, virtual o mixta.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Modalidad {
    Presencial,
    Virtual,
    Mixta,
}

impl Modalidad {
    /// El texto estable que se guarda en la base.
    pub const fn como_texto(self) -> &'static str {
        match self {
            Self::Presencial => "presencial",
            Self::Virtual => "virtual",
            Self::Mixta => "mixta",
        }
    }

    /// Lee una modalidad por su texto exacto; otra cosa es un dato inválido del campo `modalidad`.
    pub fn desde_texto(texto: &str) -> Result<Self, ErrorEventos> {
        [Self::Presencial, Self::Virtual, Self::Mixta]
            .into_iter()
            .find(|m| m.como_texto() == texto)
            .ok_or_else(|| ErrorEventos::dato("modalidad", "debe ser presencial, virtual o mixta"))
    }
}

/// Lo que se llena para agregar una fecha a un evento.
#[derive(Debug, Clone)]
pub struct NuevaFecha {
    pub inicia_en: OffsetDateTime,
    pub termina_en: Option<OffsetDateTime>,
    pub modalidad: Modalidad,
    pub lugar: Option<String>,
    pub enlace: Option<String>,
    pub cupos: Cupos,
}

/// Una fecha de evento ya validada. Campos privados: solo existe si termina después de empezar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FechaEvento {
    inicia_en: OffsetDateTime,
    termina_en: Option<OffsetDateTime>,
    modalidad: Modalidad,
    lugar: Option<String>,
    enlace: Option<String>,
    cupos: Cupos,
}

impl FechaEvento {
    /// Valida y construye: si hay hora de fin, debe ser posterior al inicio. El lugar se limpia y tiene tope
    /// ([`crate::texto_corto`]); el enlace, además, tiene que ser `http` o `https` ([`crate::enlace_web`]).
    pub fn nueva(datos: NuevaFecha) -> Result<Self, ErrorEventos> {
        if datos.termina_en.is_some_and(|fin| fin <= datos.inicia_en) {
            return Err(ErrorEventos::dato("termina_en", "debe ser posterior a inicia_en"));
        }
        Ok(Self {
            inicia_en: datos.inicia_en,
            termina_en: datos.termina_en,
            modalidad: datos.modalidad,
            lugar: texto_corto("lugar", datos.lugar)?,
            enlace: enlace_web("enlace", datos.enlace)?,
            cupos: datos.cupos,
        })
    }

    /// ¿Ya empezó? Es el `yaPaso` del frontend: separa «próximos» de «realizados».
    pub fn ya_paso(&self, ahora: OffsetDateTime) -> bool {
        self.inicia_en < ahora
    }

    /// Cuándo empieza (de aquí salen los recordatorios, ver [`crate::recordatorios_iniciales`]).
    pub const fn inicia_en(&self) -> OffsetDateTime {
        self.inicia_en
    }
    /// Cuándo termina, si se sabe.
    pub const fn termina_en(&self) -> Option<OffsetDateTime> {
        self.termina_en
    }
    /// Cómo se asiste.
    pub const fn modalidad(&self) -> Modalidad {
        self.modalidad
    }
    /// Dónde es, si se dijo.
    pub fn lugar(&self) -> Option<&str> {
        self.lugar.as_deref()
    }
    /// El enlace de la sesión virtual, si hay.
    pub fn enlace(&self) -> Option<&str> {
        self.enlace.as_deref()
    }
    /// Sus cupos (para [`crate::cupos_libres`]).
    pub const fn cupos(&self) -> Cupos {
        self.cupos
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use crate::hora_de_prueba::lima;

    fn datos(inicia: OffsetDateTime, termina: Option<OffsetDateTime>) -> NuevaFecha {
        NuevaFecha {
            inicia_en: inicia,
            termina_en: termina,
            modalidad: Modalidad::Presencial,
            lugar: Some("  Auditorio  ".into()),
            enlace: Some("   ".into()),
            cupos: Cupos::limitados(30).unwrap(),
        }
    }

    #[test]
    fn una_fecha_que_termina_antes_de_empezar_no_se_construye() {
        // Aceptación: 020-E7
        let inicio = lima(2026, 12, 7, 18, 0);
        assert!(FechaEvento::nueva(datos(inicio, Some(lima(2026, 12, 7, 17, 59)))).is_err());
        assert!(
            FechaEvento::nueva(datos(inicio, Some(inicio))).is_err(),
            "a la misma hora tampoco"
        );
        assert!(
            FechaEvento::nueva(datos(inicio, Some(lima(2026, 12, 7, 18, 1)))).is_ok(),
            "el borde de un minuto sí"
        );
        assert!(
            FechaEvento::nueva(datos(inicio, None)).is_ok(),
            "sin hora de fin vale"
        );
    }

    #[test]
    fn la_fecha_limpia_el_lugar_y_el_enlace() {
        // Aceptación: 020-E7
        let f = FechaEvento::nueva(datos(lima(2026, 12, 7, 18, 0), None)).unwrap();
        assert_eq!(f.lugar(), Some("Auditorio"));
        assert_eq!(f.enlace(), None, "un enlace en blanco es «sin enlace»");
        assert_eq!(f.cupos().valor(), Some(30));
        assert_eq!(f.modalidad().como_texto(), "presencial");
        assert_eq!(f.termina_en(), None);
    }

    #[test]
    fn la_modalidad_se_lee_por_su_texto() {
        // Aceptación: 020-E7
        for m in [Modalidad::Presencial, Modalidad::Virtual, Modalidad::Mixta] {
            assert_eq!(Modalidad::desde_texto(m.como_texto()), Ok(m));
        }
        assert!(Modalidad::desde_texto("híbrida").is_err());
    }

    #[test]
    fn ya_paso_separa_proximos_de_realizados() {
        // Aceptación: 020-E7
        let f = FechaEvento::nueva(datos(lima(2026, 12, 7, 18, 0), None)).unwrap();
        assert!(!f.ya_paso(lima(2026, 12, 7, 17, 59)));
        assert!(
            !f.ya_paso(lima(2026, 12, 7, 18, 0)),
            "justo a la hora aún no pasó"
        );
        assert!(f.ya_paso(lima(2026, 12, 7, 18, 1)));
    }
}
