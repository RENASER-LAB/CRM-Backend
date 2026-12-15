//! El estado de atención de una oportunidad y el orden de la bandeja: lo que el frontend calcula en `estadoDe`, `aVista` y
//! `obtenerLeads`. Son funciones puras: la hora y la ventana de «hoy» entran como datos (ARCH-05). La bandeja de PostgreSQL
//! repite esta regla con un `CASE` para poder ordenar y contar en la base; una prueba de integración cruza las dos.

use crate::valores::{ErrorDato, Etapa};
use std::cmp::{Ordering, Reverse};
use time::OffsetDateTime;

/// Cuántos minutos puede esperar una persona nueva antes de la alerta (fuga 2 del frontend: «se contacta tarde»). Pasado este
/// plazo, un `sin-atender` está en alerta.
pub const PLAZO_PRIMER_CONTACTO_MIN: i64 = 15;

/// Cómo está una oportunidad frente al equipo.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EstadoAtencion {
    SinAtender,
    Vencida,
    Hoy,
    AlDia,
}

impl EstadoAtencion {
    /// El texto estable que viaja por la API (`sin-atender`, `vencida`, `hoy`, `al-dia`).
    pub const fn como_texto(self) -> &'static str {
        match self {
            Self::SinAtender => "sin-atender",
            Self::Vencida => "vencida",
            Self::Hoy => "hoy",
            Self::AlDia => "al-dia",
        }
    }

    /// Lee un estado por su texto exacto (el filtro `estado` de la bandeja); otra cosa es un dato inválido del campo `estado`.
    pub fn desde_texto(texto: &str) -> Result<Self, ErrorDato> {
        [Self::SinAtender, Self::Vencida, Self::Hoy, Self::AlDia]
            .into_iter()
            .find(|e| e.como_texto() == texto)
            .ok_or_else(|| ErrorDato {
                campo: "estado",
                motivo: "debe ser sin-atender, vencida, hoy o al-dia".into(),
            })
    }

    /// El lugar en la bandeja: lo más urgente primero.
    const fn rango(self) -> u8 {
        match self {
            Self::SinAtender => 0,
            Self::Vencida => 1,
            Self::Hoy => 2,
            Self::AlDia => 3,
        }
    }
}

/// El día de hoy como un intervalo `[desde, hasta)`. Lo calcula quien conoce la zona horaria (el adaptador de PostgreSQL).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VentanaDelDia {
    pub desde: OffsetDateTime,
    pub hasta: OffsetDateTime,
}

impl VentanaDelDia {
    /// ¿El instante cae dentro de hoy?
    pub fn contiene(&self, instante: OffsetDateTime) -> bool {
        self.desde <= instante && instante < self.hasta
    }
}

/// Lo que hace falta de una oportunidad para decir cómo está.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DatosDeAtencion {
    pub etapa: Etapa,
    pub ingreso: OffsetDateTime,
    pub atendido_en: Option<OffsetDateTime>,
    /// El vencimiento de su próxima tarea pendiente (la de menor `vence_en`), si tiene.
    pub proxima_tarea: Option<OffsetDateTime>,
}

/// El resultado: el estado, cuánto lleva esperando y si está en alerta.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Atencion {
    pub estado: EstadoAtencion,
    /// Minutos desde el ingreso si está sin atender; desde el vencimiento si está vencida; 0 en lo demás.
    pub minutos_espera: i64,
    /// `vencida`, o `sin-atender` con más de [`PLAZO_PRIMER_CONTACTO_MIN`] minutos.
    pub en_alerta: bool,
}

impl Atencion {
    /// Arma la atención a partir del estado y la espera, y decide la alerta: `vencida`, o `sin-atender` con más de
    /// [`PLAZO_PRIMER_CONTACTO_MIN`] minutos. La usan [`calcular_atencion`] y el adaptador de la bandeja, que trae el estado
    /// y la espera ya calculados por la base.
    pub const fn nueva(estado: EstadoAtencion, minutos_espera: i64) -> Self {
        Self {
            estado,
            minutos_espera,
            en_alerta: matches!(estado, EstadoAtencion::Vencida)
                || (matches!(estado, EstadoAtencion::SinAtender)
                    && minutos_espera > PLAZO_PRIMER_CONTACTO_MIN),
        }
    }
}

/// Calcula la atención, igual que `estadoDe` y `aVista` del frontend: etapa cerrada → `al-dia`; sin `atendido_en` →
/// `sin-atender`; con su próxima tarea ya vencida → `vencida`; con esa tarea dentro de hoy → `hoy`; si no, `al-dia`. La usa la
/// ficha y es el modelo del `CASE` de la bandeja.
pub fn calcular_atencion(d: &DatosDeAtencion, ahora: OffsetDateTime, hoy: VentanaDelDia) -> Atencion {
    let estado = if d.etapa.esta_cerrada() {
        EstadoAtencion::AlDia
    } else if d.atendido_en.is_none() {
        EstadoAtencion::SinAtender
    } else {
        match d.proxima_tarea {
            Some(vence) if vence < ahora => EstadoAtencion::Vencida,
            Some(vence) if hoy.contiene(vence) => EstadoAtencion::Hoy,
            _ => EstadoAtencion::AlDia,
        }
    };
    let minutos_espera = match (estado, d.proxima_tarea) {
        (EstadoAtencion::SinAtender, _) => (ahora - d.ingreso).whole_minutes(),
        (EstadoAtencion::Vencida, Some(vence)) => (ahora - vence).whole_minutes(),
        _ => 0,
    };
    Atencion::nueva(estado, minutos_espera)
}

/// Compara dos oportunidades por urgencia, para la bandeja: primero el estado (`sin-atender`, `vencida`, `hoy`, `al-dia`),
/// luego la mayor espera, luego el vencimiento más cercano (sin tarea, al final). Es el orden de `obtenerLeads`, con las
/// oportunidades sin tarea al final. Cada lado trae su [`Atencion`] y el vencimiento de su próxima tarea.
pub fn ordenar_por_urgencia(
    a: (&Atencion, Option<OffsetDateTime>),
    b: (&Atencion, Option<OffsetDateTime>),
) -> Ordering {
    let clave = |(atencion, vence): (&Atencion, Option<OffsetDateTime>)| {
        (
            atencion.estado.rango(),
            Reverse(atencion.minutos_espera),
            vence.is_none(),
            vence,
        )
    };
    clave(a).cmp(&clave(b))
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use crate::hora_de_prueba::lima;

    /// El lunes 23/11/2026 a las 10:00, la hora de referencia de la demo del frontend.
    fn ahora() -> OffsetDateTime {
        lima(2026, 11, 23, 10, 0)
    }

    /// Ese mismo día, de las 00:00 a las 00:00 del siguiente.
    fn hoy() -> VentanaDelDia {
        VentanaDelDia {
            desde: lima(2026, 11, 23, 0, 0),
            hasta: lima(2026, 11, 24, 0, 0),
        }
    }

    fn datos(etapa: Etapa, atendido: bool, tarea: Option<OffsetDateTime>) -> DatosDeAtencion {
        DatosDeAtencion {
            etapa,
            ingreso: lima(2026, 11, 23, 9, 40),
            atendido_en: atendido.then_some(lima(2026, 11, 23, 9, 45)),
            proxima_tarea: tarea,
        }
    }

    #[test]
    fn sin_atender_pasa_a_alerta_solo_despues_de_15_minutos() {
        // Aceptación: 018-A4
        let mut d = datos(Etapa::Nuevo, false, None);
        d.ingreso = ahora() - time::Duration::minutes(5);
        let a = calcular_atencion(&d, ahora(), hoy());
        assert_eq!(
            (a.estado, a.minutos_espera, a.en_alerta),
            (EstadoAtencion::SinAtender, 5, false)
        );
        d.ingreso = ahora() - time::Duration::minutes(15);
        assert!(
            !calcular_atencion(&d, ahora(), hoy()).en_alerta,
            "15 justos todavía no es alerta"
        );
        d.ingreso = ahora() - time::Duration::minutes(16);
        let a = calcular_atencion(&d, ahora(), hoy());
        assert_eq!((a.minutos_espera, a.en_alerta), (16, true));
        d.ingreso = ahora() - time::Duration::minutes(20);
        assert!(calcular_atencion(&d, ahora(), hoy()).en_alerta);
    }

    #[test]
    fn atendida_con_su_tarea_vencida_esta_vencida_y_en_alerta() {
        // Aceptación: 018-A4
        let d = datos(
            Etapa::Contactado,
            true,
            Some(ahora() - time::Duration::minutes(90)),
        );
        let a = calcular_atencion(&d, ahora(), hoy());
        assert_eq!(
            (a.estado, a.minutos_espera, a.en_alerta),
            (EstadoAtencion::Vencida, 90, true)
        );
    }

    #[test]
    fn atendida_con_su_tarea_mas_tarde_hoy_esta_en_hoy_y_sin_espera() {
        // Aceptación: 018-A4
        let d = datos(Etapa::Contactado, true, Some(ahora() + time::Duration::hours(2)));
        let a = calcular_atencion(&d, ahora(), hoy());
        assert_eq!(
            (a.estado, a.minutos_espera, a.en_alerta),
            (EstadoAtencion::Hoy, 0, false)
        );
        // Mañana a las 00:00 ya no es hoy.
        let d = datos(Etapa::Contactado, true, Some(hoy().hasta));
        assert_eq!(
            calcular_atencion(&d, ahora(), hoy()).estado,
            EstadoAtencion::AlDia
        );
        // Hoy a las 00:00 sí, pero ya venció.
        let d = datos(Etapa::Contactado, true, Some(hoy().desde));
        assert_eq!(
            calcular_atencion(&d, ahora(), hoy()).estado,
            EstadoAtencion::Vencida
        );
    }

    #[test]
    fn atendida_sin_tarea_o_con_tarea_de_otro_dia_esta_al_dia() {
        let sin_tarea = datos(Etapa::Contactado, true, None);
        assert_eq!(
            calcular_atencion(&sin_tarea, ahora(), hoy()).estado,
            EstadoAtencion::AlDia
        );
        let en_tres_dias = datos(Etapa::Contactado, true, Some(ahora() + time::Duration::days(3)));
        assert_eq!(
            calcular_atencion(&en_tres_dias, ahora(), hoy()).estado,
            EstadoAtencion::AlDia
        );
    }

    #[test]
    fn una_oportunidad_cerrada_siempre_esta_al_dia() {
        // Aceptación: 018-A4
        for etapa in [Etapa::Cliente, Etapa::Perdido] {
            for atendido in [false, true] {
                let d = datos(etapa, atendido, Some(ahora() - time::Duration::days(2)));
                let a = calcular_atencion(&d, ahora(), hoy());
                assert_eq!(
                    (a.estado, a.minutos_espera, a.en_alerta),
                    (EstadoAtencion::AlDia, 0, false)
                );
            }
        }
    }

    #[test]
    fn un_estado_se_lee_por_su_texto_exacto() {
        for e in [
            EstadoAtencion::SinAtender,
            EstadoAtencion::Vencida,
            EstadoAtencion::Hoy,
            EstadoAtencion::AlDia,
        ] {
            assert_eq!(EstadoAtencion::desde_texto(e.como_texto()), Ok(e));
        }
        for malo in ["", "todos", "Hoy", "al_dia"] {
            assert_eq!(
                EstadoAtencion::desde_texto(malo).unwrap_err().campo,
                "estado",
                "{malo:?}"
            );
        }
    }

    #[test]
    fn el_texto_de_cada_estado_es_el_del_frontend() {
        let textos: Vec<_> = [
            EstadoAtencion::SinAtender,
            EstadoAtencion::Vencida,
            EstadoAtencion::Hoy,
            EstadoAtencion::AlDia,
        ]
        .map(EstadoAtencion::como_texto)
        .into();
        assert_eq!(textos, vec!["sin-atender", "vencida", "hoy", "al-dia"]);
    }

    #[test]
    fn la_bandeja_ordena_por_estado_luego_espera_y_luego_vencimiento() {
        // Aceptación: 018-A5
        let a = |estado, minutos_espera| Atencion {
            estado,
            minutos_espera,
            en_alerta: false,
        };
        let v = |h: i64| Some(ahora() + time::Duration::hours(h));
        let mut filas = [
            ("al-dia sin tarea", a(EstadoAtencion::AlDia, 0), None),
            ("hoy tarde", a(EstadoAtencion::Hoy, 0), v(5)),
            ("vencida poco", a(EstadoAtencion::Vencida, 10), v(-1)),
            ("sin atender poco", a(EstadoAtencion::SinAtender, 2), None),
            ("vencida mucho", a(EstadoAtencion::Vencida, 600), v(-10)),
            ("hoy temprano", a(EstadoAtencion::Hoy, 0), v(1)),
            ("sin atender mucho", a(EstadoAtencion::SinAtender, 120), None),
            ("al-dia con tarea", a(EstadoAtencion::AlDia, 0), v(72)),
        ];
        filas.sort_by(|x, y| ordenar_por_urgencia((&x.1, x.2), (&y.1, y.2)));
        let nombres: Vec<_> = filas.iter().map(|f| f.0).collect();
        assert_eq!(
            nombres,
            vec![
                "sin atender mucho",
                "sin atender poco",
                "vencida mucho",
                "vencida poco",
                "hoy temprano",
                "hoy tarde",
                "al-dia con tarea",
                "al-dia sin tarea",
            ]
        );
    }
}
