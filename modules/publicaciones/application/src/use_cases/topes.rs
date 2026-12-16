//! Los topes de un trabajo del agente: cuántos pasos de IA, cuántas imágenes y cuánto tiempo total puede gastar. Son parámetros: el código no fija ningún número
//! (ARCH-05, plan §3). `Presupuesto` los va gastando durante un trabajo; lo usan los formatos de `producir`.

use super::error::{ErrorProducir, Tope};
use std::time::Duration;
use time::OffsetDateTime;

/// Los topes de un trabajo.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Topes {
    /// Llamadas a la IA (redactar, elegir fuente, pintar y juzgar; un reintento cuenta como otra).
    pub pasos: u16,
    /// Imágenes pedidas a la IA (las de plantilla no cuentan).
    pub imagenes: u16,
    /// Tiempo total desde que el trabajo empieza.
    pub tiempo: Duration,
}

/// Lo que ya gastó un trabajo. Cada gasto comprueba su tope antes de dejar hacer la llamada.
#[derive(Debug, Clone, Copy)]
pub struct Presupuesto {
    topes: Topes,
    empezo: OffsetDateTime,
    pasos: u16,
    imagenes: u16,
}

impl Presupuesto {
    /// Un presupuesto nuevo que empieza `ahora`.
    pub fn nuevo(topes: Topes, ahora: OffsetDateTime) -> Self {
        Self {
            topes,
            empezo: ahora,
            pasos: 0,
            imagenes: 0,
        }
    }

    /// Falla si pasó el tiempo total o ya se gastaron todos los pasos; si no, cuenta un paso.
    pub fn gastar_paso(&mut self, ahora: OffsetDateTime) -> Result<(), ErrorProducir> {
        let transcurrido = (ahora - self.empezo).unsigned_abs();
        if transcurrido > self.topes.tiempo {
            return Err(ErrorProducir::TopeSuperado(Tope::Tiempo));
        }
        if self.pasos >= self.topes.pasos {
            return Err(ErrorProducir::TopeSuperado(Tope::Pasos));
        }
        self.pasos += 1;
        Ok(())
    }

    /// Falla si ya se pidieron todas las imágenes; si no, cuenta una.
    pub fn gastar_imagen(&mut self) -> Result<(), ErrorProducir> {
        if self.imagenes >= self.topes.imagenes {
            return Err(ErrorProducir::TopeSuperado(Tope::Imagenes));
        }
        self.imagenes += 1;
        Ok(())
    }

    /// Pasos gastados.
    pub fn pasos(&self) -> u16 {
        self.pasos
    }

    /// Imágenes gastadas.
    pub fn imagenes(&self) -> u16 {
        self.imagenes
    }
}
