//! El pago: lo que entró por una pasarela o una captura. Los de pasarela nacen aprobados; los de captura (yape,
//! transferencia) nacen por revisar y los valida o rechaza una persona. Solo los aprobados cuentan como pagado.

use crate::error::ErrorVentas;
use crate::monto::Monto;
use kernel::UsuarioId;
use time::OffsetDateTime;
use uuid::Uuid;

/// Por dónde llegó el pago (`pagos.via`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Via {
    Niubiz,
    Hotmart,
    Yape,
    Transferencia,
}

impl Via {
    /// El texto que se guarda en la base.
    pub const fn como_texto(self) -> &'static str {
        match self {
            Self::Niubiz => "niubiz",
            Self::Hotmart => "hotmart",
            Self::Yape => "yape",
            Self::Transferencia => "transferencia",
        }
    }

    /// Lee el texto de la base; otro valor es un dato inválido del campo `via`.
    pub fn desde_texto(texto: &str) -> Result<Self, ErrorVentas> {
        [Self::Niubiz, Self::Hotmart, Self::Yape, Self::Transferencia]
            .into_iter()
            .find(|v| v.como_texto() == texto)
            .ok_or_else(|| ErrorVentas::dato("via", "debe ser niubiz, hotmart, yape o transferencia"))
    }

    /// ¿Lo confirma una pasarela? Entonces el pago nace aprobado; el resto necesita revisión humana.
    pub const fn es_pasarela(self) -> bool {
        matches!(self, Self::Niubiz | Self::Hotmart)
    }
}

/// En qué punto de su revisión está un pago.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EstadoPago {
    PorRevisar,
    Aprobado,
    Rechazado,
}

impl EstadoPago {
    /// El texto que se guarda en la base.
    pub const fn como_texto(self) -> &'static str {
        match self {
            Self::PorRevisar => "por_revisar",
            Self::Aprobado => "aprobado",
            Self::Rechazado => "rechazado",
        }
    }

    /// Lee el texto de la base; otro valor es un dato inválido del campo `estado`.
    pub fn desde_texto(texto: &str) -> Result<Self, ErrorVentas> {
        [Self::PorRevisar, Self::Aprobado, Self::Rechazado]
            .into_iter()
            .find(|e| e.como_texto() == texto)
            .ok_or_else(|| ErrorVentas::dato("estado", "debe ser por_revisar, aprobado o rechazado"))
    }
}

/// Un pago tal como está guardado: los datos con los que los repositorios arman un [`Pago`] al leerlo.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PagoGuardado {
    pub id: Uuid,
    pub via: Via,
    pub monto: Monto,
    pub estado: EstadoPago,
    pub recibido_en: OffsetDateTime,
    pub revisado_por: Option<UsuarioId>,
    pub revisado_en: Option<OffsetDateTime>,
}

/// Un pago recibido. Su estado solo cambia por [`Pago::aprobar`] y [`Pago::rechazar`], y solo desde «por revisar».
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Pago {
    id: Uuid,
    via: Via,
    monto: Monto,
    estado: EstadoPago,
    recibido_en: OffsetDateTime,
    revisado_por: Option<UsuarioId>,
    revisado_en: Option<OffsetDateTime>,
}

impl Pago {
    /// Registra un pago que llegó en `ahora`: aprobado si lo confirma una pasarela, por revisar si es una captura. La usa el
    /// caso de uso de registrar pago.
    pub fn recibir(id: Uuid, via: Via, monto: Monto, ahora: OffsetDateTime) -> Self {
        let estado = if via.es_pasarela() {
            EstadoPago::Aprobado
        } else {
            EstadoPago::PorRevisar
        };
        Self {
            id,
            via,
            monto,
            estado,
            recibido_en: ahora,
            revisado_por: None,
            revisado_en: None,
        }
    }

    /// Arma el pago con lo que ya estaba guardado, para aplicarle una revisión o contarlo en el cobro.
    pub const fn desde_guardado(g: PagoGuardado) -> Self {
        Self {
            id: g.id,
            via: g.via,
            monto: g.monto,
            estado: g.estado,
            recibido_en: g.recibido_en,
            revisado_por: g.revisado_por,
            revisado_en: g.revisado_en,
        }
    }

    /// El id del pago.
    pub const fn id(&self) -> Uuid {
        self.id
    }

    /// Por dónde llegó.
    pub const fn via(&self) -> Via {
        self.via
    }

    /// Cuánto es.
    pub const fn monto(&self) -> Monto {
        self.monto
    }

    /// Su estado de revisión.
    pub const fn estado(&self) -> EstadoPago {
        self.estado
    }

    /// Cuándo llegó.
    pub const fn recibido_en(&self) -> OffsetDateTime {
        self.recibido_en
    }

    /// Quién lo revisó, si lo revisó una persona.
    pub const fn revisado_por(&self) -> Option<UsuarioId> {
        self.revisado_por
    }

    /// Cuándo lo revisó, si lo revisó una persona.
    pub const fn revisado_en(&self) -> Option<OffsetDateTime> {
        self.revisado_en
    }

    /// ¿Cuenta como pagado? Solo el aprobado: uno por revisar o rechazado no suma (020-V2).
    pub const fn cuenta(&self) -> bool {
        matches!(self.estado, EstadoPago::Aprobado)
    }

    /// Valida la captura: pasa de por revisar a aprobado y anota quién y cuándo. Desde otro estado falla.
    pub fn aprobar(&mut self, por: UsuarioId, ahora: OffsetDateTime) -> Result<(), ErrorVentas> {
        self.revisar(EstadoPago::Aprobado, por, ahora)
    }

    /// Rechaza la captura: pasa de por revisar a rechazado y anota quién y cuándo. Desde otro estado falla.
    pub fn rechazar(&mut self, por: UsuarioId, ahora: OffsetDateTime) -> Result<(), ErrorVentas> {
        self.revisar(EstadoPago::Rechazado, por, ahora)
    }

    /// Aplica la revisión si el pago sigue por revisar; la comparten [`Pago::aprobar`] y [`Pago::rechazar`].
    fn revisar(
        &mut self,
        resultado: EstadoPago,
        por: UsuarioId,
        ahora: OffsetDateTime,
    ) -> Result<(), ErrorVentas> {
        if self.estado != EstadoPago::PorRevisar {
            return Err(ErrorVentas::TransicionInvalida {
                de: self.estado.como_texto(),
                a: resultado.como_texto(),
            });
        }
        self.estado = resultado;
        self.revisado_por = Some(por);
        self.revisado_en = Some(ahora);
        Ok(())
    }
}
