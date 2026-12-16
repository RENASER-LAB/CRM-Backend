//! La cadencia de seguimiento, fija en código (decisión del dueño, 018-R4): qué se hace y por dónde en cada día contado desde
//! el ingreso. Con la oportunidad se crean sus cuatro tareas ([`cadencia_de`]) y la ficha dice cómo va cada paso
//! ([`estado_de_paso`]). Los textos son los de `CADENCIA` en `datos.ts` del frontend.

use crate::valores::CanalTarea;
use time::{Duration, OffsetDateTime};

/// Un paso de la cadencia: a cuántos días del ingreso toca, por qué canal y qué se dice.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PasoCadencia {
    pub dia: u8,
    pub canal: CanalTarea,
    pub texto: &'static str,
}

/// Los cuatro pasos: día 0 WhatsApp de bienvenida, día 1 llamada, día 3 WhatsApp con testimonio y día 7 WhatsApp de último
/// intento. Una restricción de la base solo admite estos días (`paso_cadencia`).
pub const PASOS_DE_CADENCIA: [PasoCadencia; 4] = [
    PasoCadencia {
        dia: 0,
        canal: CanalTarea::Whatsapp,
        texto: "Bienvenida y confirmación de datos",
    },
    PasoCadencia {
        dia: 1,
        canal: CanalTarea::Llamada,
        texto: "Llamada para resolver dudas",
    },
    PasoCadencia {
        dia: 3,
        canal: CanalTarea::Whatsapp,
        texto: "Testimonio o video del evento anterior",
    },
    PasoCadencia {
        dia: 7,
        canal: CanalTarea::Whatsapp,
        texto: "Último intento con una razón para decidir",
    },
];

/// Una tarea de la cadencia por crear: su paso, su canal, su texto y cuándo vence.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TareaNueva {
    pub paso: PasoCadencia,
    pub vence_en: OffsetDateTime,
}

/// Las cuatro tareas de una oportunidad que ingresó en `ingreso`: cada una vence a su día contado en días de 24 horas desde el
/// ingreso (el mismo instante, N días después). La hora entra como dato (ARCH-05). La usa [`crate::NuevaOportunidad::nueva`].
pub fn cadencia_de(ingreso: OffsetDateTime) -> Vec<TareaNueva> {
    PASOS_DE_CADENCIA
        .into_iter()
        .map(|paso| TareaNueva {
            paso,
            vence_en: ingreso + Duration::days(i64::from(paso.dia)),
        })
        .collect()
}

/// Cómo va un paso de la cadencia en la ficha.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EstadoPaso {
    Hecho,
    Vencido,
    Pendiente,
    /// Su oportunidad se cerró antes de hacerlo (decisión del dueño, 2026-12-16): ya no hay que hacerlo.
    Cancelado,
}

impl EstadoPaso {
    /// El texto estable que viaja por la API.
    pub const fn como_texto(self) -> &'static str {
        match self {
            Self::Hecho => "hecho",
            Self::Vencido => "vencido",
            Self::Pendiente => "pendiente",
            Self::Cancelado => "cancelado",
        }
    }
}

/// El estado de un paso: `Hecho` si su tarea ya se hizo; `Cancelado` si no, y se canceló al cerrar la oportunidad; `Vencido` si
/// tampoco, pasó su fecha y la oportunidad sigue abierta; y `Pendiente` en lo demás. Como `obtenerCadencia` del frontend, más lo
/// cancelado.
pub fn estado_de_paso(
    hecha: bool,
    cancelada: bool,
    vence_en: OffsetDateTime,
    ahora: OffsetDateTime,
    cerrada: bool,
) -> EstadoPaso {
    if hecha {
        EstadoPaso::Hecho
    } else if cancelada {
        EstadoPaso::Cancelado
    } else if vence_en < ahora && !cerrada {
        EstadoPaso::Vencido
    } else {
        EstadoPaso::Pendiente
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use crate::hora_de_prueba::lima;

    #[test]
    fn la_cadencia_son_cuatro_pasos_en_los_dias_0_1_3_y_7_por_whatsapp_llamada_whatsapp_y_whatsapp() {
        let dias: Vec<u8> = PASOS_DE_CADENCIA.iter().map(|p| p.dia).collect();
        assert_eq!(dias, vec![0, 1, 3, 7]);
        let canales: Vec<_> = PASOS_DE_CADENCIA.iter().map(|p| p.canal).collect();
        assert_eq!(
            canales,
            vec![
                CanalTarea::Whatsapp,
                CanalTarea::Llamada,
                CanalTarea::Whatsapp,
                CanalTarea::Whatsapp
            ]
        );
        assert!(PASOS_DE_CADENCIA.iter().all(|p| !p.texto.is_empty()));
    }

    #[test]
    fn cada_tarea_vence_el_ingreso_mas_sus_dias() {
        // Aceptación: 018-A2
        let ingreso = lima(2026, 11, 23, 10, 0);
        let tareas = cadencia_de(ingreso);
        let fechas: Vec<_> = tareas.iter().map(|t| t.vence_en).collect();
        assert_eq!(
            fechas,
            vec![
                lima(2026, 11, 23, 10, 0),
                lima(2026, 11, 24, 10, 0),
                lima(2026, 11, 26, 10, 0),
                lima(2026, 11, 30, 10, 0),
            ]
        );
    }

    #[test]
    fn un_paso_hecho_vencido_o_pendiente() {
        let vence = lima(2026, 11, 23, 10, 0);
        let antes = lima(2026, 11, 23, 9, 0);
        let despues = lima(2026, 11, 23, 11, 0);
        assert_eq!(
            estado_de_paso(true, false, vence, despues, false),
            EstadoPaso::Hecho
        );
        assert_eq!(
            estado_de_paso(true, false, vence, antes, false),
            EstadoPaso::Hecho
        );
        assert_eq!(
            estado_de_paso(false, false, vence, despues, false),
            EstadoPaso::Vencido
        );
        assert_eq!(
            estado_de_paso(false, false, vence, antes, false),
            EstadoPaso::Pendiente
        );
        // Justo a la hora todavía no venció.
        assert_eq!(
            estado_de_paso(false, false, vence, vence, false),
            EstadoPaso::Pendiente
        );
    }

    #[test]
    fn en_una_oportunidad_cerrada_ningun_paso_se_vence() {
        let vence = lima(2026, 11, 23, 10, 0);
        let despues = lima(2026, 12, 23, 10, 0);
        assert_eq!(
            estado_de_paso(false, false, vence, despues, true),
            EstadoPaso::Pendiente
        );
        assert_eq!(
            estado_de_paso(true, false, vence, despues, true),
            EstadoPaso::Hecho
        );
        assert_eq!(EstadoPaso::Vencido.como_texto(), "vencido");
    }

    #[test]
    fn un_paso_cancelado_no_se_vence_ni_cuenta_como_hecho() {
        // Aceptación: 018-A27
        let vence = lima(2026, 11, 23, 10, 0);
        let despues = lima(2026, 12, 23, 10, 0);
        assert_eq!(
            estado_de_paso(false, true, vence, despues, true),
            EstadoPaso::Cancelado
        );
        assert_eq!(
            estado_de_paso(false, true, vence, despues, false),
            EstadoPaso::Cancelado
        );
        assert_eq!(
            estado_de_paso(true, true, vence, despues, true),
            EstadoPaso::Hecho,
            "lo hecho se queda hecho"
        );
        assert_eq!(EstadoPaso::Cancelado.como_texto(), "cancelado");
    }
}
