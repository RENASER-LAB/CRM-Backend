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

#[cfg(test)]
mod pruebas {
    use super::*;
    use crate::hora_de_prueba::lima;

    #[test]
    fn un_evento_nuevo_nace_con_tres_recordatorios_segun_su_fecha() {
        // Aceptación: 020-E6
        // Frontend (`armarEvento`): confirmación, «24 h antes, con el QR» y «2 h antes», todos «programado».
        let inicio = lima(2026, 12, 7, 18, 0);
        let ahora = lima(2026, 11, 23, 10, 0);
        let r = recordatorios_iniciales(inicio, ahora).unwrap();
        let momentos: Vec<_> = r.iter().map(Recordatorio::momento).collect();
        assert_eq!(momentos, MomentoRecordatorio::INICIALES);
        assert_eq!(r[0].programado_para(), ahora);
        assert_eq!(r[1].programado_para(), lima(2026, 12, 6, 18, 0));
        assert_eq!(r[2].programado_para(), lima(2026, 12, 7, 16, 0));
        assert!(r.iter().all(|x| x.estado() == EstadoRecordatorio::Programado));
    }

    #[test]
    fn las_etiquetas_son_las_del_frontend() {
        // Aceptación: 020-E6
        assert_eq!(
            MomentoRecordatorio::Confirmacion.etiqueta(true),
            "Confirmación de pago"
        );
        assert_eq!(
            MomentoRecordatorio::Confirmacion.etiqueta(false),
            "Confirmación al registrarse"
        );
        assert_eq!(
            MomentoRecordatorio::ConQr24Horas.etiqueta(true),
            "24 h antes, con el QR"
        );
        assert_eq!(MomentoRecordatorio::Antes2Horas.etiqueta(false), "2 h antes");
        for m in MomentoRecordatorio::INICIALES {
            assert_eq!(MomentoRecordatorio::desde_texto(m.como_texto()), Ok(m));
        }
        assert!(MomentoRecordatorio::desde_texto("despues").is_err());
    }

    #[test]
    fn un_recordatorio_con_la_hora_ya_pasada_se_manda_de_inmediato_decision_del_dueno() {
        // Aceptación: 020-E6
        // Aclarado 13 del dueño (2026-12-16): un recordatorio con la hora ya pasada se manda de inmediato, no se salta.
        // Evento en 10 h: el de 24 h cae en el pasado y el de 2 h aún no.
        let ahora = lima(2026, 12, 7, 8, 0);
        let r = recordatorios_iniciales(lima(2026, 12, 7, 18, 0), ahora).unwrap();
        assert_eq!(r.len(), 3);
        assert!(r[1].programado_para() < ahora);
        assert!(
            r[1].toca_enviar(ahora),
            "el atrasado sale en cuanto corre el trabajo"
        );
        assert!(!r[2].toca_enviar(ahora));
    }

    #[test]
    fn un_recordatorio_toca_enviar_justo_a_su_hora_y_solo_si_esta_programado() {
        // Aceptación: 020-E6
        let hora = lima(2026, 12, 6, 18, 0);
        let mut r = Recordatorio::restaurar(
            MomentoRecordatorio::ConQr24Horas,
            hora,
            EstadoRecordatorio::Programado,
        );
        assert!(!r.toca_enviar(lima(2026, 12, 6, 17, 59)));
        assert!(r.toca_enviar(hora));
        r.marcar_enviado().unwrap();
        assert!(
            !r.toca_enviar(lima(2026, 12, 7, 0, 0)),
            "uno enviado no se vuelve a enviar"
        );
    }

    #[test]
    fn un_recordatorio_solo_sale_de_programado() {
        // Aceptación: 020-E6
        let hora = lima(2026, 12, 6, 18, 0);
        let nuevo = || {
            Recordatorio::restaurar(
                MomentoRecordatorio::Antes2Horas,
                hora,
                EstadoRecordatorio::Programado,
            )
        };
        let mut enviado = nuevo();
        enviado.marcar_enviado().unwrap();
        assert_eq!(
            enviado.cancelar(),
            Err(ErrorEventos::Transicion {
                desde: "enviado",
                a: "cancelado"
            })
        );
        assert_eq!(
            enviado.marcar_enviado(),
            Err(ErrorEventos::Transicion {
                desde: "enviado",
                a: "enviado"
            })
        );
        let mut cancelado = nuevo();
        cancelado.cancelar().unwrap();
        assert_eq!(
            cancelado.marcar_enviado(),
            Err(ErrorEventos::Transicion {
                desde: "cancelado",
                a: "enviado"
            })
        );
        assert!(!cancelado.toca_enviar(lima(2026, 12, 9, 0, 0)));
        for e in [
            EstadoRecordatorio::Programado,
            EstadoRecordatorio::Enviado,
            EstadoRecordatorio::Cancelado,
        ] {
            assert_eq!(EstadoRecordatorio::desde_texto(e.como_texto()), Ok(e));
        }
        assert!(EstadoRecordatorio::desde_texto("pendiente").is_err());
    }

    #[test]
    fn una_fecha_en_el_limite_del_tiempo_no_desborda_en_silencio() {
        // Aceptación: 020-E6
        let minima = time::OffsetDateTime::new_utc(time::Date::MIN, time::Time::MIDNIGHT);
        assert_eq!(
            recordatorios_iniciales(minima, lima(2026, 11, 23, 10, 0)),
            Err(ErrorEventos::Desborde)
        );
    }
}
