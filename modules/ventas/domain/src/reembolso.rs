//! El reembolso: devolver todo o parte de un pago aprobado. Lo registra una persona y lo aprueba o lo rechaza otra con permiso, una
//! sola vez. Uno rechazado libera su monto: ya no cuenta como reservado (aclarado 24 de la spec 020).

use crate::error::ErrorVentas;
use crate::monto::Monto;
use crate::pago::{EstadoPago, Pago};
use kernel::UsuarioId;
use time::OffsetDateTime;
use uuid::Uuid;

/// El motivo más largo que se acepta, en caracteres.
pub const MAX_MOTIVO: usize = 500;

/// Un reembolso de un pago. Existe solo si su monto es mayor que 0, el pago estaba aprobado y, con los demás reembolsos de ese
/// pago, no pasa de lo que se pagó (020-V7).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reembolso {
    pago: Uuid,
    monto: Monto,
    motivo: String,
    solicitado_por: UsuarioId,
    aprobado: Option<(UsuarioId, OffsetDateTime)>,
    rechazado: Option<Rechazo>,
}

/// Quién rechazó un reembolso, cuándo y por qué.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rechazo {
    pub por: UsuarioId,
    pub en: OffsetDateTime,
    pub motivo: String,
}

/// Limpia y valida un motivo (el de pedir la devolución o el de rechazarla): obligatorio y de hasta [`MAX_MOTIVO`] caracteres.
fn motivo_valido(campo: &'static str, motivo: &str) -> Result<String, ErrorVentas> {
    let motivo = motivo.trim();
    if motivo.is_empty() || motivo.chars().count() > MAX_MOTIVO {
        return Err(ErrorVentas::dato(
            campo,
            "es obligatorio y de hasta 500 caracteres",
        ));
    }
    Ok(motivo.to_owned())
}

impl Reembolso {
    /// Registra un reembolso de `pago` por `monto`. `anteriores` son los montos de los demás reembolsos de ese pago (aprobados o
    /// por aprobar): se cuentan todos para que dos pedidos a la vez no pasen del pago. La usa el caso de uso de reembolsar.
    pub fn solicitar(
        pago: &Pago,
        anteriores: &[Monto],
        monto: Monto,
        motivo: &str,
        solicitado_por: UsuarioId,
    ) -> Result<Self, ErrorVentas> {
        if pago.estado() != EstadoPago::Aprobado {
            return Err(ErrorVentas::PagoNoAprobado);
        }
        if monto.es_cero() {
            return Err(ErrorVentas::dato("monto", "debe ser mayor que 0"));
        }
        let motivo = motivo_valido("motivo", motivo)?;
        let devuelto = anteriores
            .iter()
            .try_fold(monto, |suma, anterior| suma.sumar(*anterior))?;
        if devuelto.comparar(pago.monto())?.is_gt() {
            return Err(ErrorVentas::ReembolsoExcedido);
        }
        Ok(Self {
            pago: pago.id(),
            monto,
            motivo,
            solicitado_por,
            aprobado: None,
            rechazado: None,
        })
    }

    /// Arma el reembolso con lo que ya estaba guardado, para aprobarlo o rechazarlo. No vuelve a validar el pago: eso se hizo al
    /// solicitarlo.
    pub fn desde_guardado(
        pago: Uuid,
        monto: Monto,
        motivo: String,
        solicitado_por: UsuarioId,
        aprobado: Option<(UsuarioId, OffsetDateTime)>,
        rechazado: Option<Rechazo>,
    ) -> Self {
        Self {
            pago,
            monto,
            motivo,
            solicitado_por,
            aprobado,
            rechazado,
        }
    }

    /// ¿Sigue en pie? Uno rechazado no cuenta: ni reserva monto del pago ni apaga una alerta. Lo usan el neto del cobro y el
    /// caso de uso de registrar otro reembolso.
    pub const fn vigente(&self) -> bool {
        self.rechazado.is_none()
    }

    /// Quién, cuándo y por qué lo rechazó, si se rechazó.
    pub const fn rechazado(&self) -> Option<&Rechazo> {
        self.rechazado.as_ref()
    }

    /// El pago que se devuelve.
    pub const fn pago(&self) -> Uuid {
        self.pago
    }

    /// Cuánto se devuelve.
    pub const fn monto(&self) -> Monto {
        self.monto
    }

    /// Por qué se devuelve.
    pub fn motivo(&self) -> &str {
        &self.motivo
    }

    /// Quién lo registró.
    pub const fn solicitado_por(&self) -> UsuarioId {
        self.solicitado_por
    }

    /// Quién y cuándo lo aprobó, si ya se aprobó.
    pub const fn aprobado(&self) -> Option<(UsuarioId, OffsetDateTime)> {
        self.aprobado
    }

    /// Lo aprueba una persona en `ahora`. Se aprueba una sola vez (la segunda falla y no cambia quién lo aprobó) y nunca la misma
    /// persona que lo registró, tampoco un Administrador.
    pub fn aprobar(&mut self, por: UsuarioId, ahora: OffsetDateTime) -> Result<(), ErrorVentas> {
        self.exigir_pendiente()?;
        if por == self.solicitado_por {
            return Err(ErrorVentas::AprobadorEsSolicitante);
        }
        self.aprobado = Some((por, ahora));
        Ok(())
    }

    /// Lo rechaza una persona en `ahora`, con su motivo (aclarado 24): solo si sigue pendiente (ni aprobado ni rechazado) y nunca
    /// la misma persona que lo registró. Su monto queda libre para otra devolución.
    pub fn rechazar(
        &mut self,
        por: UsuarioId,
        ahora: OffsetDateTime,
        motivo: &str,
    ) -> Result<(), ErrorVentas> {
        self.exigir_pendiente()?;
        if por == self.solicitado_por {
            return Err(ErrorVentas::AprobadorEsSolicitante);
        }
        self.rechazado = Some(Rechazo {
            por,
            en: ahora,
            motivo: motivo_valido("motivo", motivo)?,
        });
        Ok(())
    }

    /// Falla si ya se aprobó o ya se rechazó: un reembolso se resuelve una sola vez. La usan [`Self::aprobar`] y [`Self::rechazar`].
    const fn exigir_pendiente(&self) -> Result<(), ErrorVentas> {
        if self.aprobado.is_some() {
            return Err(ErrorVentas::ReembolsoYaAprobado);
        }
        if self.rechazado.is_some() {
            return Err(ErrorVentas::ReembolsoYaRechazado);
        }
        Ok(())
    }
}
