//! Los recordatorios de una fecha: un evento nuevo nace con 3 (confirmación, 24 h antes con el QR y 2 h antes), como
//! `armarEvento` del frontend (`eventos/armar-evento.ts`), pero con hora de envío calculada desde el inicio de la fecha. Aquí
//! solo se programan y se marcan; el envío real es del módulo de chats (spec 020, decisión 3). La hora entra como dato.

use crate::error::ErrorEventos;
use time::{Duration, OffsetDateTime};

/// Cuántas horas antes del inicio sale el recordatorio con el QR.
pub const HORAS_ANTES_CON_QR: i64 = 24;
/// Cuántas horas antes del inicio sale el último recordatorio.
pub const HORAS_ANTES_RECORDATORIO: i64 = 2;

/// Para qué momento es el aviso.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MomentoRecordatorio {
    Confirmacion,
    ConQr24Horas,
    Antes2Horas,
}

impl MomentoRecordatorio {
    /// Los 3 momentos con que nace una fecha, en orden.
    pub const INICIALES: [Self; 3] = [Self::Confirmacion, Self::ConQr24Horas, Self::Antes2Horas];

    /// El texto estable que se guarda en la columna `momento`.
    pub const fn como_texto(self) -> &'static str {
        match self {
            Self::Confirmacion => "confirmacion",
            Self::ConQr24Horas => "24h-antes-con-qr",
            Self::Antes2Horas => "2h-antes",
        }
    }

    /// Lee un momento por su texto exacto; otra cosa es un dato inválido del campo `momento`.
    pub fn desde_texto(texto: &str) -> Result<Self, ErrorEventos> {
        Self::INICIALES
            .into_iter()
            .find(|m| m.como_texto() == texto)
            .ok_or_else(|| {
                ErrorEventos::dato("momento", "debe ser confirmacion, 24h-antes-con-qr o 2h-antes")
            })
    }

    /// El nombre que ve el equipo, igual al del frontend; la confirmación cambia si el evento se paga.
    pub const fn etiqueta(self, con_pago: bool) -> &'static str {
        match self {
            Self::Confirmacion if con_pago => "Confirmación de pago",
            Self::Confirmacion => "Confirmación al registrarse",
            Self::ConQr24Horas => "24 h antes, con el QR",
            Self::Antes2Horas => "2 h antes",
        }
    }
}

/// En qué va un recordatorio. Solo sale de «programado».
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EstadoRecordatorio {
    Programado,
    Enviado,
    Cancelado,
}

impl EstadoRecordatorio {
    /// El texto estable que se guarda en la base.
    pub const fn como_texto(self) -> &'static str {
        match self {
            Self::Programado => "programado",
            Self::Enviado => "enviado",
            Self::Cancelado => "cancelado",
        }
    }

    /// Lee un estado por su texto exacto; otra cosa es un dato inválido del campo `estado`.
    pub fn desde_texto(texto: &str) -> Result<Self, ErrorEventos> {
        [Self::Programado, Self::Enviado, Self::Cancelado]
            .into_iter()
            .find(|e| e.como_texto() == texto)
            .ok_or_else(|| ErrorEventos::dato("estado", "debe ser programado, enviado o cancelado"))
    }
}

/// Un aviso programado de una fecha. Campos privados: el estado cambia solo por [`Recordatorio::marcar_enviado`] y
/// [`Recordatorio::cancelar`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Recordatorio {
    momento: MomentoRecordatorio,
    programado_para: OffsetDateTime,
    estado: EstadoRecordatorio,
}

impl Recordatorio {
    /// Vuelve a armar uno guardado.
    pub const fn restaurar(
        momento: MomentoRecordatorio,
        programado_para: OffsetDateTime,
        estado: EstadoRecordatorio,
    ) -> Self {
        Self {
            momento,
            programado_para,
            estado,
        }
    }

    /// ¿Ya toca enviarlo? Sí si sigue programado y su hora ya llegó (justo a la hora, también).
    pub fn toca_enviar(&self, ahora: OffsetDateTime) -> bool {
        self.estado == EstadoRecordatorio::Programado && self.programado_para <= ahora
    }

    /// Lo da por enviado: solo desde «programado».
    pub fn marcar_enviado(&mut self) -> Result<(), ErrorEventos> {
        self.pasar_a(EstadoRecordatorio::Enviado)
    }

    /// Reprograma un recordatorio aún no enviado según el nuevo inicio de la fecha (aclarado 20 de la spec 020): el de 24 h y el de
    /// 2 h se mueven a su hora nueva (si ya pasó, sale de inmediato); la confirmación no se mueve. Uno enviado o cancelado no
    /// cambia. Devuelve si cambió algo.
    pub fn reprogramar(&mut self, inicia_en: OffsetDateTime) -> Result<bool, ErrorEventos> {
        let horas = match self.momento {
            MomentoRecordatorio::Confirmacion => return Ok(false),
            MomentoRecordatorio::ConQr24Horas => HORAS_ANTES_CON_QR,
            MomentoRecordatorio::Antes2Horas => HORAS_ANTES_RECORDATORIO,
        };
        if self.estado != EstadoRecordatorio::Programado {
            return Ok(false);
        }
        let nueva = inicia_en
            .checked_sub(Duration::hours(horas))
            .ok_or(ErrorEventos::Desborde)?;
        let cambia = nueva != self.programado_para;
        self.programado_para = nueva;
        Ok(cambia)
    }

    /// Lo cancela (por ejemplo, si se anula la fecha): solo desde «programado».
    pub fn cancelar(&mut self) -> Result<(), ErrorEventos> {
        self.pasar_a(EstadoRecordatorio::Cancelado)
    }

    /// Cambia de estado si sigue «programado»; si no, falla y no cambia nada.
    fn pasar_a(&mut self, a: EstadoRecordatorio) -> Result<(), ErrorEventos> {
        if self.estado != EstadoRecordatorio::Programado {
            return Err(ErrorEventos::Transicion {
                desde: self.estado.como_texto(),
                a: a.como_texto(),
            });
        }
        self.estado = a;
        Ok(())
    }

    /// Para qué momento es.
    pub const fn momento(&self) -> MomentoRecordatorio {
        self.momento
    }
    /// Cuándo debe salir.
    pub const fn programado_para(&self) -> OffsetDateTime {
        self.programado_para
    }
    /// En qué va.
    pub const fn estado(&self) -> EstadoRecordatorio {
        self.estado
    }
}

/// Los 3 recordatorios con que nace una fecha que empieza en `inicia_en`: la confirmación sale al crearse (`ahora`), el del
/// QR 24 h antes y el último 2 h antes. Siempre son 3: si la fecha se crea tarde, el de 24 h queda con hora pasada (no se
/// descarta ni se mueve) y `toca_enviar` lo da como pendiente de inmediato: se manda ya (aclarado 13 de la spec 020).
pub fn recordatorios_iniciales(
    inicia_en: OffsetDateTime,
    ahora: OffsetDateTime,
) -> Result<[Recordatorio; 3], ErrorEventos> {
    let antes = |horas: i64| {
        inicia_en
            .checked_sub(Duration::hours(horas))
            .ok_or(ErrorEventos::Desborde)
    };
    let programar =
        |momento, cuando| Recordatorio::restaurar(momento, cuando, EstadoRecordatorio::Programado);
    Ok([
        programar(MomentoRecordatorio::Confirmacion, ahora),
        programar(MomentoRecordatorio::ConQr24Horas, antes(HORAS_ANTES_CON_QR)?),
        programar(MomentoRecordatorio::Antes2Horas, antes(HORAS_ANTES_RECORDATORIO)?),
    ])
}
