//! Los seis pasos de una landing, en orden (R8, como `PasosDeLanding` de hoy): 1 Página, 2 Revisión, 3 Medición, 4 Dirección,
//! 5 Aprobar y 6 Comprobar. Se calculan siempre desde la situación (nada de esto se guarda como estado): un paso cuenta solo si
//! todos los anteriores cuentan, así que si una condición anterior deja de cumplirse los siguientes se vuelven a bloquear.

use crate::cuestionario::{Pregunta, Registro};
use crate::error::ErrorCampanas;
use sha2::{Digest, Sha256};

/// Los seis pasos.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Clave {
    Pagina,
    Revision,
    Medicion,
    Enlace,
    Aprobar,
    Comprobar,
}

/// Los pasos en su orden, con la clave que usa la base (`landing_pasos.paso`) y la API.
pub const PASOS: [(Clave, &str); 6] = [
    (Clave::Pagina, "pagina"),
    (Clave::Revision, "revision"),
    (Clave::Medicion, "medicion"),
    (Clave::Enlace, "enlace"),
    (Clave::Aprobar, "aprobar"),
    (Clave::Comprobar, "comprobar"),
];

impl Clave {
    pub fn como_texto(self) -> &'static str {
        PASOS.iter().find(|(c, _)| *c == self).map_or("", |(_, t)| t)
    }

    pub fn desde_texto(t: &str) -> Option<Self> {
        PASOS.iter().find(|(_, s)| *s == t).map(|(c, _)| *c)
    }

    /// El número del paso, de 1 a 6.
    pub fn numero(self) -> u8 {
        PASOS
            .iter()
            .position(|(c, _)| *c == self)
            .map_or(0, |i| i as u8 + 1)
    }
}

/// Las tres comprobaciones del paso 6 (R9), ya mirando que sean posteriores a la aprobación vigente.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Comprobaciones {
    pub abrio: bool,
    pub meta: bool,
    pub prueba: bool,
}

impl Comprobaciones {
    pub const fn todas(self) -> bool {
        self.abrio && self.meta && self.prueba
    }
}

/// Lo que se sabe de la landing para calcular sus pasos.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SituacionLanding {
    /// Tiene página vigente (`landings.archivo_id`).
    pub con_pagina: bool,
    /// La revisión es de la página vigente, con la huella de hoy y sin bloqueantes abiertos.
    pub revisada: bool,
    /// Tiene un Pixel (el suyo o el de su cuenta) y su prefijo de eventos.
    pub medicion: bool,
    /// La dirección está fijada y una persona completó el paso 4.
    pub enlace: bool,
    /// La página aprobada es la vigente y una persona completó el paso 5.
    pub aprobada: bool,
    pub comprobaciones: Comprobaciones,
}

/// Cómo está un paso.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EstadoPaso {
    Hecho,
    Actual,
    Bloqueado,
}

impl EstadoPaso {
    pub const fn como_texto(self) -> &'static str {
        match self {
            Self::Hecho => "hecho",
            Self::Actual => "actual",
            Self::Bloqueado => "bloqueado",
        }
    }
}

/// Los seis pasos calculados: el estado de cada uno y el primero sin terminar (`actual`, de 1 a 6; 7 = todos hechos).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Pasos {
    pub estados: [EstadoPaso; 6],
    pub actual: u8,
}

impl Pasos {
    /// Calcula los pasos: el `actual` es el primero cuya condición no se cumple; los anteriores están hechos y los siguientes,
    /// bloqueados, aunque su condición se cumpla.
    pub fn calcular(s: &SituacionLanding) -> Self {
        let condiciones = [
            s.con_pagina,
            s.revisada,
            s.medicion,
            s.enlace,
            s.aprobada,
            s.comprobaciones.todas(),
        ];
        let actual = condiciones.iter().position(|c| !c).map_or(7, |i| i as u8 + 1);
        let mut estados = [EstadoPaso::Bloqueado; 6];
        for (i, e) in estados.iter_mut().enumerate() {
            let n = i as u8 + 1;
            *e = if n < actual {
                EstadoPaso::Hecho
            } else if n == actual {
                EstadoPaso::Actual
            } else {
                EstadoPaso::Bloqueado
            };
        }
        Self { estados, actual }
    }

    /// ¿Todos hechos? Es cuando la landing queda Publicada.
    pub const fn completos(&self) -> bool {
        self.actual == 7
    }

    /// Una persona completa el paso 4 o el 5 solo cuando es el que toca (o ya está hecho y lo repite): si no, 409 con el paso
    /// que falta. Los pasos 1 a 3 y el 6 no se completan a mano.
    pub fn puede_completar(&self, paso: Clave) -> Result<(), ErrorCampanas> {
        let n = paso.numero();
        if !matches!(paso, Clave::Enlace | Clave::Aprobar) {
            return Err(ErrorCampanas::PasoFueraDeOrden(self.actual.min(6)));
        }
        if n <= self.actual {
            Ok(())
        } else {
            Err(ErrorCampanas::PasoFueraDeOrden(self.actual))
        }
    }

    /// La etiqueta de las listas: «Paso N de 6», «Aprobada · falta comprobar» o «Publicada».
    pub fn etiqueta(&self) -> String {
        match self.actual {
            7 => "Publicada".to_owned(),
            6 => "Aprobada · falta comprobar".to_owned(),
            n => format!("Paso {n} de 6"),
        }
    }
}

/// La huella de lo que la revisión miró: el evento de la campaña (producto y fecha), el modo de registro, el filtro y el
/// cuestionario activo. Si cambia, la revisión quedó vieja (A50). Es SHA-256 en hexadecimal.
pub fn huella_de(
    evento: &str,
    registro: Registro,
    filtro: bool,
    minimo: Option<i32>,
    preguntas: &[Pregunta],
) -> String {
    let mut h = Sha256::new();
    h.update(evento.as_bytes());
    h.update(format!("|{}|{filtro}|{minimo:?}", registro.como_texto()).as_bytes());
    for q in preguntas.iter().filter(|q| !q.retirada) {
        h.update(
            format!(
                "|{:?}|{}|{}|{:?}|{}|{:?}|{:?}",
                q.id, q.paso, q.orden, q.tipo, q.obligatoria, q.palabra, q.opciones
            )
            .as_bytes(),
        );
        h.update(q.etiqueta.as_bytes());
    }
    hex::encode(h.finalize())
}

#[cfg(test)]
mod pruebas {
    use super::*;

    fn todo() -> SituacionLanding {
        SituacionLanding {
            con_pagina: true,
            revisada: true,
            medicion: true,
            enlace: true,
            aprobada: true,
            comprobaciones: Comprobaciones {
                abrio: true,
                meta: true,
                prueba: true,
            },
        }
    }

    #[test]
    fn con_todo_queda_publicada_y_con_dos_comprobaciones_falta_comprobar() {
        // Aceptación: 024-A5
        let p = Pasos::calcular(&todo());
        assert!(p.completos());
        assert_eq!(p.etiqueta(), "Publicada");
        let mut dos = todo();
        dos.comprobaciones.prueba = false;
        let p = Pasos::calcular(&dos);
        assert_eq!(
            (p.actual, p.etiqueta().as_str()),
            (6, "Aprobada · falta comprobar")
        );
    }

    #[test]
    fn otra_pagina_sin_revisar_vuelve_a_bloquear_los_siguientes() {
        // Aceptación: 024-A4
        // Aceptación: 024-A50
        let mut s = todo();
        s.revisada = false;
        let p = Pasos::calcular(&s);
        assert_eq!(p.actual, 2);
        assert_eq!(p.estados[0], EstadoPaso::Hecho);
        assert_eq!(p.estados[1], EstadoPaso::Actual);
        assert!(p.estados[2..].iter().all(|e| *e == EstadoPaso::Bloqueado));
        assert_eq!(p.etiqueta(), "Paso 2 de 6");
    }

    #[test]
    fn el_paso_5_antes_del_4_es_fuera_de_orden() {
        // Aceptación: 024-A4
        let s = SituacionLanding {
            con_pagina: true,
            revisada: true,
            medicion: true,
            ..Default::default()
        };
        let p = Pasos::calcular(&s);
        assert_eq!(p.actual, 4);
        assert_eq!(
            p.puede_completar(Clave::Aprobar),
            Err(ErrorCampanas::PasoFueraDeOrden(4))
        );
        assert!(p.puede_completar(Clave::Enlace).is_ok());
        assert!(
            p.puede_completar(Clave::Pagina).is_err(),
            "el paso 1 no se completa a mano"
        );
    }

    #[test]
    fn la_huella_cambia_con_el_cuestionario() {
        use crate::cuestionario::TipoPregunta;
        use kernel::PreguntaId;
        let q = Pregunta {
            id: PreguntaId::desde(uuid::Uuid::now_v7()),
            paso: 1,
            orden: 1,
            etiqueta: "Nombre".into(),
            tipo: TipoPregunta::Nombre,
            obligatoria: true,
            ayuda: None,
            palabra: None,
            opciones: vec![],
            retirada: false,
        };
        let a = huella_de(
            "p|f",
            Registro::Cuestionario,
            true,
            None,
            std::slice::from_ref(&q),
        );
        assert_eq!(a.len(), 64);
        let mut otra = q.clone();
        otra.etiqueta = "Tu nombre".into();
        assert_ne!(a, huella_de("p|f", Registro::Cuestionario, true, None, &[otra]));
        let mut retirada = q;
        retirada.retirada = true;
        assert_ne!(
            a,
            huella_de("p|f", Registro::Cuestionario, true, None, &[retirada])
        );
    }
}
