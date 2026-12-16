//! Datos críticos del flyer (`build_workflows.py:6600-6634`, `:6830-6850`): título, fecha, hora, lugar, precio,
//! ponente e inscripción. Los pone el sistema desde el evento, nunca el modelo; el juez de imagen los lee del flyer
//! generado y el código los compara con lo esperado ignorando solo espacios y mayúsculas (constitución V de n8n: no
//! se confía en el veredicto del modelo). Los usan `qa_flyer` (veredicto) y los avisos del caption.

use crate::aviso::Aviso;
use crate::texto::{largo, sin_espacios};

/// Un dato que debe salir exacto en el flyer, con el máximo de caracteres que admite el diseño (`:6605-6607`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CampoCritico {
    Titulo,
    Fecha,
    Hora,
    Lugar,
    Precio,
    Ponente,
    Inscripcion,
}

impl CampoCritico {
    /// Los siete campos en el orden de n8n.
    pub const TODOS: [Self; 7] = [
        Self::Titulo,
        Self::Fecha,
        Self::Hora,
        Self::Lugar,
        Self::Precio,
        Self::Ponente,
        Self::Inscripcion,
    ];

    /// Nombre del campo tal como lo escribe n8n y como lo devuelve el juez (`field`).
    pub const fn etiqueta(self) -> &'static str {
        match self {
            Self::Titulo => "Título",
            Self::Fecha => "Fecha",
            Self::Hora => "Hora",
            Self::Lugar => "Lugar",
            Self::Precio => "Precio",
            Self::Ponente => "Ponente",
            Self::Inscripcion => "Inscripción",
        }
    }

    /// Máximo de caracteres que cabe en el diseño: título 70, fecha 40, hora 40, lugar 60, precio 30, ponente 50 e
    /// inscripción 60 (`:6605-6607`). Son límites del diseño del flyer, no de la red social.
    pub const fn maximo(self) -> usize {
        match self {
            Self::Titulo => 70,
            Self::Fecha | Self::Hora => 40,
            Self::Lugar | Self::Inscripcion => 60,
            Self::Precio => 30,
            Self::Ponente => 50,
        }
    }

    /// Los cuatro que el caption debe copiar exactos: fecha, hora, lugar y precio (`:6618`).
    pub const fn va_exacto_en_el_caption(self) -> bool {
        matches!(self, Self::Fecha | Self::Hora | Self::Lugar | Self::Precio)
    }
}

/// Lo que se sabe del evento al pedir el flyer. Un dato ausente o en blanco no entra en los datos críticos.
#[derive(Debug, Clone, Copy, Default)]
pub struct EventoFlyer<'a> {
    pub titulo: Option<&'a str>,
    pub fecha: Option<&'a str>,
    pub hora: Option<&'a str>,
    pub lugar: Option<&'a str>,
    pub precio: Option<&'a str>,
    pub ponente: Option<&'a str>,
    pub inscripcion: Option<&'a str>,
}

/// Un dato crítico con su valor esperado.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DatoCritico {
    pub campo: CampoCritico,
    pub valor: String,
}

/// Los datos críticos de un flyer, en el orden de n8n y sin los vacíos.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct DatosCriticos(pub(crate) Vec<DatoCritico>);

impl DatosCriticos {
    /// Arma los datos desde el evento (`:6605-6608`). La inscripción no entra si el flyer lleva un destino propio
    /// (el enlace lo pone el sistema según la cuenta). Los valores en blanco se descartan.
    pub fn del_evento(evento: &EventoFlyer<'_>, con_destino: bool) -> Self {
        let inscripcion = if con_destino { None } else { evento.inscripcion };
        let valores = [
            evento.titulo,
            evento.fecha,
            evento.hora,
            evento.lugar,
            evento.precio,
            evento.ponente,
            inscripcion,
        ];
        Self(
            CampoCritico::TODOS
                .into_iter()
                .zip(valores)
                .filter_map(|(campo, valor)| {
                    valor.filter(|v| !v.trim().is_empty()).map(|v| DatoCritico {
                        campo,
                        valor: v.to_owned(),
                    })
                })
                .collect(),
        )
    }

    pub fn iter(&self) -> std::slice::Iter<'_, DatoCritico> {
        self.0.iter()
    }
    pub fn len(&self) -> usize {
        self.0.len()
    }
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Un aviso por cada dato más largo de lo que cabe en el diseño (`:6611`).
    pub fn avisos_de_largo(&self) -> Vec<Aviso> {
        self.0
            .iter()
            .filter(|d| largo(&d.valor) > d.campo.maximo())
            .map(|d| Aviso::DatoCriticoMuyLargo {
                campo: d.campo,
                largo: largo(&d.valor),
            })
            .collect()
    }

    /// Aviso si el caption no copia exactos fecha, hora, lugar y precio (`:6618-6619`); compara sin espacios ni
    /// mayúsculas. Un evento sin alguno de esos datos no lo exige.
    pub fn aviso_de_caption(&self, caption: &str) -> Option<Aviso> {
        let caption = sin_espacios(caption);
        let faltan: Vec<CampoCritico> = self
            .0
            .iter()
            .filter(|d| d.campo.va_exacto_en_el_caption() && !caption.contains(&sin_espacios(&d.valor)))
            .map(|d| d.campo)
            .collect();
        (!faltan.is_empty()).then_some(Aviso::CaptionSinDatosExactos { campos: faltan })
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    fn evento() -> EventoFlyer<'static> {
        EventoFlyer {
            titulo: Some("Taller de costos para pymes"),
            fecha: Some("Sábado 17 de enero"),
            hora: Some("7:00 p. m."),
            lugar: Some("Auditorio Renaser, Miraflores"),
            precio: Some("S/ 150"),
            ponente: Some("Kelin Merma"),
            inscripcion: Some("renaser.pe/taller"),
        }
    }

    fn campos(d: &DatosCriticos) -> Vec<CampoCritico> {
        d.iter().map(|x| x.campo).collect()
    }

    #[test]
    fn los_maximos_son_los_del_diseno_de_n8n() {
        let maximos: Vec<usize> = CampoCritico::TODOS.iter().map(|c| c.maximo()).collect();
        assert_eq!(maximos, vec![70, 40, 40, 60, 30, 50, 60]);
    }

    #[test]
    fn arma_los_siete_datos_en_orden_con_inscripcion() {
        let d = DatosCriticos::del_evento(&evento(), false);
        assert_eq!(campos(&d), CampoCritico::TODOS.to_vec());
    }

    #[test]
    fn con_destino_propio_no_entra_la_inscripcion() {
        let d = DatosCriticos::del_evento(&evento(), true);
        assert_eq!(d.len(), 6);
        assert!(!campos(&d).contains(&CampoCritico::Inscripcion));
    }

    #[test]
    fn los_datos_ausentes_o_en_blanco_no_entran() {
        let e = EventoFlyer {
            titulo: Some("Taller"),
            fecha: Some("   "),
            hora: None,
            ..Default::default()
        };
        assert_eq!(
            campos(&DatosCriticos::del_evento(&e, false)),
            vec![CampoCritico::Titulo]
        );
    }

    #[test]
    fn avisa_del_dato_que_pasa_su_maximo_y_no_del_que_justo_cabe() {
        let largo_70 = "a".repeat(70);
        let largo_71 = "a".repeat(71);
        let justo = EventoFlyer {
            titulo: Some(&largo_70),
            ..Default::default()
        };
        let pasado = EventoFlyer {
            titulo: Some(&largo_71),
            ..Default::default()
        };
        assert!(
            DatosCriticos::del_evento(&justo, false)
                .avisos_de_largo()
                .is_empty()
        );
        assert_eq!(
            DatosCriticos::del_evento(&pasado, false).avisos_de_largo(),
            vec![Aviso::DatoCriticoMuyLargo {
                campo: CampoCritico::Titulo,
                largo: 71
            }]
        );
    }

    #[test]
    fn el_caption_que_copia_los_datos_no_avisa_aunque_cambien_espacios_y_mayusculas() {
        let d = DatosCriticos::del_evento(&evento(), false);
        let caption =
            "Este SÁBADO 17 DE ENERO a las 7:00 p.m.\nAuditorio Renaser, Miraflores\nInversión: S/150";
        assert_eq!(d.aviso_de_caption(caption), None);
    }

    #[test]
    fn el_caption_que_cambia_la_hora_o_el_precio_avisa_cuales() {
        let d = DatosCriticos::del_evento(&evento(), false);
        let caption = "Sábado 17 de enero a las 8 pm en Auditorio Renaser, Miraflores. Inversión: S/ 180";
        let aviso = d.aviso_de_caption(caption).unwrap();
        assert_eq!(
            aviso,
            Aviso::CaptionSinDatosExactos {
                campos: vec![CampoCritico::Hora, CampoCritico::Precio]
            }
        );
        assert_eq!(
            aviso.mensaje(),
            "el texto de publicación no copia exactos: hora, precio"
        );
    }

    #[test]
    fn el_titulo_y_el_ponente_no_se_exigen_en_el_caption() {
        let d = DatosCriticos::del_evento(&evento(), false);
        let caption = "Sábado 17 de enero, 7:00 p. m., Auditorio Renaser, Miraflores, S/ 150";
        assert_eq!(d.aviso_de_caption(caption), None);
    }
}
