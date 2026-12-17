//! El cobro de un pedido, calculado y nunca guardado: pagado, saldo, estado (pendiente, parcial, vencido, pagado), etapa de
//! cobranza y excepción. Porta las reglas de `src/modulos/pagos/reglas.ts` del frontend, con la separación del evento en vez
//! del 50 % fijo.

use crate::error::ErrorVentas;
use crate::excepciones::{Excepcion, detectar};
use crate::monto::Monto;
use crate::neto::neto;
use crate::pago::Pago;
use crate::reembolso::Reembolso;
use time::OffsetDateTime;

/// El porcentaje del total que hay que pagar para separar el cupo (`eventos.porcentaje_separacion`, de 0 a 100).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Separacion(u8);

impl Separacion {
    /// Valida el porcentaje: más de 100 no se puede construir (CHECK `BETWEEN 0 AND 100`, plan §2).
    pub fn nueva(porcentaje: u8) -> Result<Self, ErrorVentas> {
        if porcentaje > 100 {
            return Err(ErrorVentas::dato(
                "porcentaje_separacion",
                "debe estar entre 0 y 100",
            ));
        }
        Ok(Self(porcentaje))
    }

    /// El porcentaje, de 0 a 100.
    pub const fn porcentaje(self) -> u8 {
        self.0
    }
}

/// Cómo va el cobro de un pedido. Es una lectura del momento: cambia con los pagos y con la hora, por eso no se guarda.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EstadoCobro {
    Pendiente,
    Parcial,
    Vencido,
    Pagado,
}

/// En qué punto de la cobranza está: lo que ve Atención al cliente en la pestaña Cobranza.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EtapaCobranza {
    PorEnviar,
    EnlaceEnviado,
    Parcial,
    Vencido,
    Cobrado,
}

/// El cobro de un pedido en un momento: total, pagado, saldo y lo que de ahí se deriva.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cobro {
    total: Monto,
    pagado: Monto,
    saldo: Monto,
    separacion_minima: Monto,
    limite_pago: Option<OffsetDateTime>,
    excepcion: Option<Excepcion>,
}

impl Cobro {
    /// Calcula el cobro. `pagado` = Σ pagos aprobados − Σ reembolsos aprobados (020-V2) y `saldo = máx(0, total − pagado)`.
    /// Todos los pagos y reembolsos deben estar en la moneda del total, y cada reembolso ser de un pago aprobado de la lista.
    /// La excepción mira lo pagado menos lo devuelto o por devolver: registrar un reembolso apaga la alerta del pago repetido.
    /// `limite_pago` viene de la inscripción (puede faltar: entonces nunca vence). El orden de `pagos` es el de llegada. La usan
    /// los casos de uso de cobranza y de check-in.
    pub fn calcular(
        total: Monto,
        pagos: &[Pago],
        reembolsos: &[Reembolso],
        separacion: Separacion,
        limite_pago: Option<OffsetDateTime>,
    ) -> Result<Self, ErrorVentas> {
        for pago in pagos {
            total.misma_moneda(pago.monto())?;
        }
        let neto = neto(total.moneda(), pagos, reembolsos)?;
        let separacion_minima = total.porcentaje_hacia_arriba(separacion.porcentaje())?;
        let excepcion = detectar(total, neto.proyectado, separacion_minima, &neto.efectivos);
        Ok(Self {
            total,
            pagado: neto.pagado,
            saldo: total.restar_hasta_cero(neto.pagado)?,
            separacion_minima,
            limite_pago,
            excepcion,
        })
    }

    /// El cobro armado con cifras ya sumadas por la base (total y pagado neto de devoluciones aprobadas), para las listas que no
    /// cargan cada pago. No detecta excepciones: eso lo hace [`Cobro::calcular`]. Lo usan las consultas de cobro.
    pub fn de_cifras(
        total: Monto,
        pagado: Monto,
        separacion: Separacion,
        limite_pago: Option<OffsetDateTime>,
    ) -> Result<Self, ErrorVentas> {
        total.misma_moneda(pagado)?;
        Ok(Self {
            total,
            pagado,
            saldo: total.restar_hasta_cero(pagado)?,
            separacion_minima: total.porcentaje_hacia_arriba(separacion.porcentaje())?,
            limite_pago,
            excepcion: None,
        })
    }

    /// Lo que se debe cobrar: el total del pedido.
    pub const fn total(&self) -> Monto {
        self.total
    }

    /// Σ de los pagos aprobados.
    pub const fn pagado(&self) -> Monto {
        self.pagado
    }

    /// Lo que falta pagar; nunca negativo.
    pub const fn saldo(&self) -> Monto {
        self.saldo
    }

    /// Lo mínimo que hay que pagar para separar: el porcentaje del total, redondeado hacia arriba al céntimo.
    pub const fn separacion_minima(&self) -> Monto {
        self.separacion_minima
    }

    /// ¿Ya pagó lo suficiente para separar? Pide haber pagado algo: con 0 % de separación, no pagar nada no separa.
    pub const fn alcanza_separacion(&self) -> bool {
        self.pagado.centimos() > 0 && self.pagado.centimos() >= self.separacion_minima.centimos()
    }

    /// Lo que el asesor debe atender (duplicado o monto distinto), o nada si el cobro es normal.
    pub const fn excepcion(&self) -> Option<Excepcion> {
        self.excepcion
    }

    /// El estado del cobro en `ahora`: pagado si pagó todo; parcial si llegó a la separación (y entonces no vence, aunque pase
    /// el límite); vencido si pasó el límite sin separar; pendiente en otro caso. Justo en el límite aún no vence.
    pub fn estado(&self, ahora: OffsetDateTime) -> EstadoCobro {
        if self.pagado.centimos() >= self.total.centimos() {
            EstadoCobro::Pagado
        } else if self.alcanza_separacion() {
            EstadoCobro::Parcial
        } else if self.limite_pago.is_some_and(|limite| ahora > limite) {
            EstadoCobro::Vencido
        } else {
            EstadoCobro::Pendiente
        }
    }

    /// La etapa de cobranza en `ahora`: cobrado, vencido y parcial siguen al estado; si no, depende de si ya se envió el
    /// enlace de pago (`enlaces_pago.enviado_en`).
    pub fn etapa(&self, ahora: OffsetDateTime, enlace_enviado: bool) -> EtapaCobranza {
        match self.estado(ahora) {
            EstadoCobro::Pagado => EtapaCobranza::Cobrado,
            EstadoCobro::Vencido => EtapaCobranza::Vencido,
            EstadoCobro::Parcial => EtapaCobranza::Parcial,
            EstadoCobro::Pendiente if enlace_enviado => EtapaCobranza::EnlaceEnviado,
            EstadoCobro::Pendiente => EtapaCobranza::PorEnviar,
        }
    }
}
