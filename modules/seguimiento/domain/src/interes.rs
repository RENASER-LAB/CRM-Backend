//! Las reglas puras de los interesados (registro parcial de la landing, spec 027-R9): a quien dejó nombre y celular y no terminó de
//! registrarse se le escribe **un solo mensaje**, y estas reglas dicen a quién, cuándo y con qué texto. Vienen de `ReglasDeInteres`
//! y la spec 026 de renaser-crm. No leen la hora, ni la base, ni hablan con el bot (ARCH-05): reciben lo que se sabe de cada
//! interesado y devuelven la decisión; quien llama (todavía no existe: faltan sus tablas, ver la spec) lee y aplica.

use kernel::CanalId;
use std::collections::BTreeMap;
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

/// Hasta dónde llegó la persona. La más avanzada que alcanzó se guarda y nunca baja.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum EtapaInteres {
    /// Dejó nombre y celular y marcó la casilla, sin elegir día.
    Datos,
    /// Además eligió un día (y con él, el evento).
    Dia,
}

impl EtapaInteres {
    /// La etapa que queda al volver a llenar el formulario: la más avanzada de las dos, nunca una más baja (regla 1).
    pub fn alcanzar(self, nueva: Self) -> Self {
        self.max(nueva)
    }
}

/// En qué va un interesado.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EstadoInteresado {
    /// Espera a que termine de llenar; es el único que puede recibir un mensaje.
    Esperando,
    /// Ya se le ofreció el evento: no se le vuelve a ofrecer (regla 9).
    Ofrecido,
    /// Se registró: ya no hace falta escribirle.
    Inscrito,
    /// Contestó «ahora no».
    Descartado,
    /// Desmarcó la casilla.
    Retirado,
    /// Pidió la baja.
    Suprimido,
    /// El evento ya no está vigente o no tiene campaña.
    Vencido,
}

impl EstadoInteresado {
    /// El texto estable que se guardará y viajará por la API.
    pub const fn como_texto(self) -> &'static str {
        match self {
            Self::Esperando => "esperando",
            Self::Ofrecido => "ofrecido",
            Self::Inscrito => "inscrito",
            Self::Descartado => "descartado",
            Self::Retirado => "retirado",
            Self::Suprimido => "suprimido",
            Self::Vencido => "vencido",
        }
    }

    /// Solo quien espera puede recibir una oferta; un evento ya ofrecido, descartado o cerrado nunca vuelve a entrar.
    pub const fn puede_ofrecerse(self) -> bool {
        matches!(self, Self::Esperando)
    }
}

/// Lo que se sabe de un interesado que espera, para decidir.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HechosDeInteres {
    pub interesado: Uuid,
    pub evento_nombre: String,
    /// Ya hay un asistente de ese celular en el evento.
    pub inscrito: bool,
    /// Ese asistente pidió la baja.
    pub asistente_en_baja: bool,
    /// El evento está publicado y tiene algún día con el registro abierto.
    pub vigente: bool,
    /// La campaña por la que se ofrece; `None` si el evento no tiene una activa.
    pub codigo_campana: Option<String>,
    /// El número de WhatsApp que atiende el evento; `None` es el principal.
    pub canal: Option<CanalId>,
}

/// Un interesado que sale del camino sin mensaje, y por qué.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cierre {
    pub interesado: Uuid,
    pub estado: EstadoInteresado,
    pub motivo: &'static str,
}

/// Todos los eventos pendientes de un mismo número: van en un solo mensaje (regla 3).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Oferta {
    pub canal: Option<CanalId>,
    pub eventos: Vec<HechosDeInteres>,
}

/// Lo que se decide: a quién se cierra y qué mensajes salen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Decision {
    pub cierres: Vec<Cierre>,
    pub ofertas: Vec<Oferta>,
}

/// Regla 2: se espera al plazo desde la última actividad en cualquier landing. `true` si ya terminó de llenar.
pub fn termino_de_llenar(ultima_actividad: OffsetDateTime, ahora: OffsetDateTime, plazo: Duration) -> bool {
    ultima_actividad + plazo <= ahora
}

/// Cuánto dura el tope de un mensaje de interés por persona y por número (regla 8).
pub const TOPE_DE_MENSAJES: Duration = Duration::hours(24);

/// Regla 8: ¿ya se le escribió por este número en las últimas 24 horas? `ultimo_envio` es la hora del último mensaje de interés
/// por ese número, si hubo.
pub fn tope_alcanzado(ultimo_envio: Option<OffsetDateTime>, ahora: OffsetDateTime) -> bool {
    ultimo_envio.is_some_and(|u| u + TOPE_DE_MENSAJES > ahora)
}

/// Regla 5: por qué un interesado ya no hace falta. `None` si sigue pendiente.
fn cierre_de(h: &HechosDeInteres, suprimido: bool) -> Option<Cierre> {
    let (estado, motivo) = if suprimido || h.asistente_en_baja {
        (EstadoInteresado::Suprimido, "baja")
    } else if h.inscrito {
        (EstadoInteresado::Inscrito, "registrado")
    } else if !h.vigente {
        (EstadoInteresado::Vencido, "evento_no_vigente")
    } else if h.codigo_campana.is_none() {
        (EstadoInteresado::Vencido, "sin_campana")
    } else {
        return None;
    };
    Some(Cierre {
        interesado: h.interesado,
        estado,
        motivo,
    })
}

/// Reglas 3, 4, 5 y 8: cierra a quien ya no hace falta (la baja primero, luego inscrito, luego no vigente, luego sin campaña),
/// junta los eventos que atiende el mismo número en una sola oferta (números distintos, ofertas distintas) y no ofrece nada por un
/// número cuyo tope de 24 horas ya se alcanzó (`tope` recibe el número). El orden de eventos y de ofertas es el de entrada.
pub fn decidir(
    filas: Vec<HechosDeInteres>,
    suprimido: bool,
    tope: impl Fn(Option<CanalId>) -> bool,
) -> Decision {
    let mut cierres = Vec::new();
    let mut orden: Vec<Option<CanalId>> = Vec::new();
    let mut por_numero: BTreeMap<Option<Uuid>, Vec<HechosDeInteres>> = BTreeMap::new();
    for h in filas {
        if let Some(c) = cierre_de(&h, suprimido) {
            cierres.push(c);
            continue;
        }
        let clave = h.canal.map(CanalId::valor);
        if !por_numero.contains_key(&clave) {
            orden.push(h.canal);
        }
        por_numero.entry(clave).or_default().push(h);
    }
    let ofertas = orden
        .into_iter()
        .filter(|canal| !tope(*canal))
        .filter_map(|canal| {
            por_numero
                .remove(&canal.map(CanalId::valor))
                .map(|eventos| Oferta { canal, eventos })
        })
        .collect();
    Decision { cierres, ofertas }
}

/// Regla 3: cómo se nombran los eventos en el mensaje. Uno: «A»; dos: «A o B»; tres: «A, B o C»; más de tres: «A, B o N eventos
/// más» (nombra los dos primeros).
pub fn nombrar_eventos(nombres: &[&str]) -> String {
    match nombres {
        [] => String::new(),
        [a] => (*a).to_owned(),
        [a, b] => format!("{a} o {b}"),
        [a, b, c] => format!("{a}, {b} o {c}"),
        [a, b, resto @ ..] => format!("{a}, {b} o {} eventos más", resto.len()),
    }
}

/// La plantilla de marketing y sus variables. Con un único evento pendiente en etapa `Dia` se usa `interes_evento_dia` (nombre,
/// evento y día); en cualquier otro caso, `interes_evento` (nombre y eventos nombrados).
pub fn plantilla_de_interes(
    nombre: &str,
    eventos: &[&str],
    etapa: EtapaInteres,
    dia: Option<&str>,
) -> (&'static str, Vec<String>) {
    match (eventos, etapa, dia) {
        ([evento], EtapaInteres::Dia, Some(dia)) => (
            "interes_evento_dia",
            vec![nombre.to_owned(), (*evento).to_owned(), dia.to_owned()],
        ),
        _ => (
            "interes_evento",
            vec![nombre.to_owned(), nombrar_eventos(eventos)],
        ),
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use crate::hora_de_prueba::lima;

    fn canal(n: u128) -> Option<CanalId> {
        Some(CanalId::desde(Uuid::from_u128(n)))
    }

    fn pendiente(n: u128, canal: Option<CanalId>) -> HechosDeInteres {
        HechosDeInteres {
            interesado: Uuid::from_u128(n),
            evento_nombre: format!("Evento {n}"),
            inscrito: false,
            asistente_en_baja: false,
            vigente: true,
            codigo_campana: Some("abc12345".into()),
            canal,
        }
    }

    fn sin_tope(_: Option<CanalId>) -> bool {
        false
    }

    #[test]
    fn quien_ya_no_hace_falta_sale_con_su_motivo_y_en_este_orden() {
        // Aceptación: 027-A11
        let baja = HechosDeInteres {
            asistente_en_baja: true,
            inscrito: true,
            ..pendiente(1, None)
        };
        let inscrito = HechosDeInteres {
            inscrito: true,
            vigente: false,
            ..pendiente(2, None)
        };
        let vencido = HechosDeInteres {
            vigente: false,
            codigo_campana: None,
            ..pendiente(3, None)
        };
        let sin_campana = HechosDeInteres {
            codigo_campana: None,
            ..pendiente(4, None)
        };
        let d = decidir(
            vec![baja, inscrito, vencido, sin_campana, pendiente(5, None)],
            false,
            sin_tope,
        );
        let cierres: Vec<_> = d
            .cierres
            .iter()
            .map(|c| (c.interesado.as_u128(), c.estado, c.motivo))
            .collect();
        assert_eq!(
            cierres,
            vec![
                (1, EstadoInteresado::Suprimido, "baja"),
                (2, EstadoInteresado::Inscrito, "registrado"),
                (3, EstadoInteresado::Vencido, "evento_no_vigente"),
                (4, EstadoInteresado::Vencido, "sin_campana"),
            ]
        );
        assert_eq!(d.ofertas.len(), 1);
        assert_eq!(d.ofertas[0].eventos.len(), 1);
    }

    #[test]
    fn la_baja_de_la_persona_cierra_todo_sin_mensaje() {
        // Aceptación: 027-A11
        // Seguridad: con BAJA no sale ningún mensaje, por ningún número.
        let d = decidir(vec![pendiente(1, None), pendiente(2, canal(9))], true, sin_tope);
        assert!(d.ofertas.is_empty());
        assert!(
            d.cierres
                .iter()
                .all(|c| c.estado == EstadoInteresado::Suprimido && c.motivo == "baja")
        );
        assert_eq!(d.cierres.len(), 2);
    }

    #[test]
    fn los_eventos_de_un_mismo_numero_van_juntos_y_los_numeros_distintos_van_aparte() {
        // Aceptación: 027-A11
        let d = decidir(
            vec![
                pendiente(1, None),
                pendiente(2, canal(9)),
                pendiente(3, None),
                pendiente(4, canal(9)),
            ],
            false,
            sin_tope,
        );
        let ofertas: Vec<_> = d
            .ofertas
            .iter()
            .map(|o| {
                (
                    o.canal,
                    o.eventos
                        .iter()
                        .map(|e| e.interesado.as_u128())
                        .collect::<Vec<_>>(),
                )
            })
            .collect();
        assert_eq!(ofertas, vec![(None, vec![1, 3]), (canal(9), vec![2, 4])]);
    }

    #[test]
    fn un_numero_con_el_tope_alcanzado_no_recibe_otro_mensaje_pero_el_otro_si() {
        // Aceptación: 027-A11
        // Seguridad: nunca más de un mensaje de interés por número cada 24 horas.
        let d = decidir(vec![pendiente(1, None), pendiente(2, canal(9))], false, |c| {
            c.is_none()
        });
        assert_eq!(d.ofertas.len(), 1);
        assert_eq!(d.ofertas[0].canal, canal(9));
        assert!(
            d.cierres.is_empty(),
            "lo que no sale hoy sigue esperando, no se cierra"
        );
        let ahora = lima(2026, 12, 16, 10, 0);
        assert!(tope_alcanzado(Some(ahora - Duration::hours(23)), ahora));
        assert!(!tope_alcanzado(Some(ahora - Duration::hours(24)), ahora));
        assert!(!tope_alcanzado(None, ahora));
    }

    #[test]
    fn el_plazo_cuenta_desde_la_ultima_actividad() {
        // Aceptación: 027-A11
        let ultima = lima(2026, 12, 16, 10, 0);
        let plazo = Duration::minutes(30);
        assert!(!termino_de_llenar(ultima, ultima + Duration::minutes(29), plazo));
        assert!(termino_de_llenar(ultima, ultima + Duration::minutes(30), plazo));
        // Si siguió llenando, la actividad nueva reinicia el plazo.
        let otra = ultima + Duration::minutes(25);
        assert!(!termino_de_llenar(otra, ultima + Duration::minutes(30), plazo));
    }

    #[test]
    fn la_etapa_nunca_baja_y_solo_quien_espera_se_ofrece() {
        // Aceptación: 027-A12
        assert_eq!(EtapaInteres::Dia.alcanzar(EtapaInteres::Datos), EtapaInteres::Dia);
        assert_eq!(EtapaInteres::Datos.alcanzar(EtapaInteres::Dia), EtapaInteres::Dia);
        for e in [
            EstadoInteresado::Ofrecido,
            EstadoInteresado::Inscrito,
            EstadoInteresado::Descartado,
            EstadoInteresado::Retirado,
            EstadoInteresado::Suprimido,
            EstadoInteresado::Vencido,
        ] {
            assert!(!e.puede_ofrecerse(), "{e:?}");
        }
        assert!(EstadoInteresado::Esperando.puede_ofrecerse());
    }

    #[test]
    fn los_eventos_se_nombran_y_la_plantilla_depende_de_la_etapa() {
        // Aceptación: 027-A11
        assert_eq!(nombrar_eventos(&["A"]), "A");
        assert_eq!(nombrar_eventos(&["A", "B"]), "A o B");
        assert_eq!(nombrar_eventos(&["A", "B", "C"]), "A, B o C");
        assert_eq!(nombrar_eventos(&["A", "B", "C", "D"]), "A, B o 2 eventos más");
        assert_eq!(
            nombrar_eventos(&["A", "B", "C", "D", "E"]),
            "A, B o 3 eventos más"
        );
        let (p, v) = plantilla_de_interes("Ana", &["Taller"], EtapaInteres::Dia, Some("sábado 20"));
        assert_eq!(
            (p, v),
            (
                "interes_evento_dia",
                vec!["Ana".into(), "Taller".into(), "sábado 20".into()]
            )
        );
        let (p, v) = plantilla_de_interes("Ana", &["Taller"], EtapaInteres::Datos, None);
        assert_eq!((p, v), ("interes_evento", vec!["Ana".into(), "Taller".into()]));
        let (p, _) = plantilla_de_interes("Ana", &["A", "B"], EtapaInteres::Dia, Some("sábado"));
        assert_eq!(p, "interes_evento", "con varios eventos no se usa la del día");
    }
}
