//! La lista de espera de una fecha llena: se ofrece el cupo al más antiguo sin oferta, solo si hay cupo libre, y la oferta
//! dura 12 horas. Porta `siguienteEnEspera` y `ofrecerCupo` de `pagos/reglas.ts` y suma el plazo (decisión 6 de la spec 020).
//! La hora entra como dato (ARCH-05). Una oferta vencida no se repite: el cupo pasa al siguiente. Usa [`crate::cupos_libres`].

use crate::error::ErrorEventos;
use kernel::ContactoId;
use time::{Duration, OffsetDateTime};

/// Cuánto dura la oferta de un cupo (decisión 6 de la spec 020): 12 horas.
pub const DURACION_OFERTA: Duration = Duration::hours(12);

/// Un cupo ofrecido: desde cuándo y hasta cuándo es suyo. Vigente mientras `ahora < hasta` (a las 12 horas justas ya venció).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Oferta {
    ofrecida_en: OffsetDateTime,
    hasta: OffsetDateTime,
}

impl Oferta {
    /// Una oferta que empieza en `ahora` y dura [`DURACION_OFERTA`].
    pub fn nueva(ahora: OffsetDateTime) -> Result<Self, ErrorEventos> {
        let hasta = ahora.checked_add(DURACION_OFERTA).ok_or(ErrorEventos::Desborde)?;
        Ok(Self {
            ofrecida_en: ahora,
            hasta,
        })
    }

    /// Vuelve a armar una oferta guardada; `hasta` debe ser posterior a `ofrecida_en` (el CHECK de la base).
    pub fn restaurar(ofrecida_en: OffsetDateTime, hasta: OffsetDateTime) -> Result<Self, ErrorEventos> {
        if hasta <= ofrecida_en {
            return Err(ErrorEventos::dato(
                "ofrecido_hasta",
                "debe ser posterior a ofrecido_en",
            ));
        }
        Ok(Self { ofrecida_en, hasta })
    }

    /// ¿Sigue siendo de la persona? Sí mientras no llegue `hasta`.
    pub fn vigente(&self, ahora: OffsetDateTime) -> bool {
        ahora < self.hasta
    }

    /// Cuándo se ofreció.
    pub const fn ofrecida_en(&self) -> OffsetDateTime {
        self.ofrecida_en
    }

    /// Hasta cuándo es suyo el cupo.
    pub const fn hasta(&self) -> OffsetDateTime {
        self.hasta
    }
}

/// Quien espera cupo en una fecha, en orden de llegada (`desde`), con su oferta si ya la recibió.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EsperaDeCupo {
    contacto: ContactoId,
    desde: OffsetDateTime,
    oferta: Option<Oferta>,
}

impl EsperaDeCupo {
    /// Alguien entra a la lista, sin oferta.
    pub const fn nueva(contacto: ContactoId, desde: OffsetDateTime) -> Self {
        Self {
            contacto,
            desde,
            oferta: None,
        }
    }

    /// Vuelve a armar una fila guardada.
    pub const fn restaurar(contacto: ContactoId, desde: OffsetDateTime, oferta: Option<Oferta>) -> Self {
        Self {
            contacto,
            desde,
            oferta,
        }
    }

    /// Le ofrece el cupo desde `ahora` por 12 horas; si ya tuvo oferta (vigente o vencida) no se repite.
    pub fn ofrecer(&mut self, ahora: OffsetDateTime) -> Result<(), ErrorEventos> {
        if self.oferta.is_some() {
            return Err(ErrorEventos::YaOfrecida);
        }
        self.oferta = Some(Oferta::nueva(ahora)?);
        Ok(())
    }

    /// ¿Tiene una oferta que aún vale? La cuenta [`crate::cupos_libres`] como cupo reservado.
    pub fn tiene_oferta_vigente(&self, ahora: OffsetDateTime) -> bool {
        self.oferta.is_some_and(|o| o.vigente(ahora))
    }

    /// ¿Tuvo una oferta que ya venció? Entonces el cupo pasa al siguiente.
    pub fn oferta_vencida(&self, ahora: OffsetDateTime) -> bool {
        self.oferta.is_some_and(|o| !o.vigente(ahora))
    }

    /// Quién espera.
    pub const fn contacto(&self) -> ContactoId {
        self.contacto
    }
    /// Desde cuándo espera.
    pub const fn desde(&self) -> OffsetDateTime {
        self.desde
    }
    /// Su oferta, si la tiene.
    pub const fn oferta(&self) -> Option<Oferta> {
        self.oferta
    }
}

/// A quién toca ofrecerle el cupo: el más antiguo (`desde`) que aún no tuvo oferta. En un empate, el primero de la lista.
pub fn siguiente_a_ofrecer(espera: &[EsperaDeCupo]) -> Option<usize> {
    espera
        .iter()
        .enumerate()
        .filter(|(_, e)| e.oferta.is_none())
        .min_by_key(|(_, e)| e.desde)
        .map(|(i, _)| i)
}

/// Ofrece el cupo al siguiente de la lista, solo si queda al menos un cupo libre (`libres`); con la fecha llena no hace
/// nada. Devuelve a quién se lo ofreció. Combina [`siguiente_a_ofrecer`] y [`EsperaDeCupo::ofrecer`].
pub fn ofrecer_cupo(
    espera: &mut [EsperaDeCupo],
    libres: u32,
    ahora: OffsetDateTime,
) -> Result<Option<ContactoId>, ErrorEventos> {
    let Some(elegido) = (libres > 0)
        .then(|| siguiente_a_ofrecer(espera))
        .flatten()
        .and_then(|i| espera.get_mut(i))
    else {
        return Ok(None);
    };
    elegido.ofrecer(ahora)?;
    Ok(Some(elegido.contacto))
}

/// Quiénes tienen una oferta vencida en `ahora`: el trabajo supervisado los libera y ofrece al siguiente.
pub fn ofertas_vencidas(espera: &[EsperaDeCupo], ahora: OffsetDateTime) -> Vec<ContactoId> {
    espera
        .iter()
        .filter(|e| e.oferta_vencida(ahora))
        .map(|e| e.contacto)
        .collect()
}
