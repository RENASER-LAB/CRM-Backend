//! La lista de espera de una fecha llena: se ofrece el cupo a quien toca, solo si hay cupo libre, y la oferta dura 12 horas.
//! Porta `siguienteEnEspera` y `ofrecerCupo` de `pagos/reglas.ts` y suma el plazo (decisión 6 de la spec 020). La hora entra
//! como dato (ARCH-05). Quien deja vencer su oferta vuelve al final de la cola y se le puede ofrecer otra vez (aclarado 14).
//! Usa [`crate::cupos_libres`].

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

    /// Le ofrece el cupo desde `ahora` por 12 horas. Si su oferta anterior ya venció, la reemplaza (vuelve al final de la
    /// cola); si aún vale no se repite.
    pub fn ofrecer(&mut self, ahora: OffsetDateTime) -> Result<(), ErrorEventos> {
        if self.tiene_oferta_vigente(ahora) {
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

/// Su turno en la cola: primero quienes nunca tuvieron oferta, por orden de llegada (`desde`); después quienes la dejaron
/// vencer, por el instante en que venció. `None` si hoy tiene una oferta vigente (no recibe otra).
fn turno(e: &EsperaDeCupo, ahora: OffsetDateTime) -> Option<(bool, OffsetDateTime)> {
    match e.oferta {
        None => Some((false, e.desde)),
        Some(o) if !o.vigente(ahora) => Some((true, o.hasta)),
        Some(_) => None,
    }
}

/// A quién toca ofrecerle el cupo: el de menor [`turno`]. En un empate, el primero de la lista.
pub fn siguiente_a_ofrecer(espera: &[EsperaDeCupo], ahora: OffsetDateTime) -> Option<usize> {
    espera
        .iter()
        .enumerate()
        .filter_map(|(i, e)| turno(e, ahora).map(|t| (t, i)))
        .min()
        .map(|(_, i)| i)
}

/// La cola completa en orden de turno: los índices de quienes esperan (sin oferta vigente), el primero al frente. Quienes tienen
/// una oferta vigente no están en la cola. La usa la consulta de la lista de espera para mostrar la posición de cada uno.
pub fn orden_de_cola(espera: &[EsperaDeCupo], ahora: OffsetDateTime) -> Vec<usize> {
    let mut cola: Vec<_> = espera
        .iter()
        .enumerate()
        .filter_map(|(i, e)| turno(e, ahora).map(|t| (t, i)))
        .collect();
    cola.sort();
    cola.into_iter().map(|(_, i)| i).collect()
}

/// Ofrece el cupo al siguiente de la cola, solo si queda al menos un cupo libre (`libres`); con la fecha llena no hace
/// nada. Devuelve a quién se lo ofreció. Combina [`siguiente_a_ofrecer`] y [`EsperaDeCupo::ofrecer`].
pub fn ofrecer_cupo(
    espera: &mut [EsperaDeCupo],
    libres: u32,
    ahora: OffsetDateTime,
) -> Result<Option<ContactoId>, ErrorEventos> {
    let Some(elegido) = (libres > 0)
        .then(|| siguiente_a_ofrecer(espera, ahora))
        .flatten()
        .and_then(|i| espera.get_mut(i))
    else {
        return Ok(None);
    };
    elegido.ofrecer(ahora)?;
    Ok(Some(elegido.contacto))
}

/// Quiénes tienen una oferta vencida en `ahora`: ya no reservan cupo y están de vuelta en la cola, al final.
pub fn ofertas_vencidas(espera: &[EsperaDeCupo], ahora: OffsetDateTime) -> Vec<ContactoId> {
    espera
        .iter()
        .filter(|e| e.oferta_vencida(ahora))
        .map(|e| e.contacto)
        .collect()
}
