//! Cómo se calculan los seis pasos de una landing desde lo leído (los usan comandos, consultas y lo público): la revisión vale si
//! es de la página vigente, con la huella de hoy y sin bloqueantes; la medición, si hay Pixel (el de la landing o el de la cuenta)
//! y prefijo; las comprobaciones, si son posteriores a la aprobación vigente.

use crate::ports::{VistaCampana, VistaLanding};
use campanas_domain::{Comprobaciones, Pasos, SituacionLanding, huella_de};

/// Los pasos calculados y lo que el frontend pinta con ellos.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PasosVistos {
    pub pasos: Pasos,
    pub comprobaciones: Comprobaciones,
    /// La huella de hoy del evento y el cuestionario.
    pub huella: String,
}

/// La huella de hoy de la campaña y su landing.
pub(crate) fn huella_actual(c: &VistaCampana, l: &VistaLanding) -> String {
    let mut evento = format!("{}|{:?}", c.producto, c.fecha_evento);
    if l.origen.as_deref() == Some("subida") {
        let agenda = l
            .agenda
            .iter()
            .map(|(id, t)| (*id, t.unix_timestamp_nanos().to_string()))
            .collect::<Vec<_>>();
        let casilla = l.datos.consentimiento.as_ref().map(|k| (k.texto(), k.version()));
        evento.push_str(&serde_json::json!([agenda, casilla]).to_string());
    }
    huella_de(
        &evento,
        l.datos.registro,
        l.datos.filtro,
        l.datos.puntaje_minimo.map(i32::from),
        &l.preguntas,
    )
}

/// Los pasos y el guardado del diseño exigen la misma revisión vigente y sin bloqueos.
pub(super) fn revision_vigente(c: &VistaCampana, l: &VistaLanding, huella: &str) -> bool {
    l.archivo.is_some()
        && matches!(
            l.revision_estado.as_deref(),
            Some("sin_hallazgos" | "con_hallazgos")
        )
        && l.revision_huella.as_deref() == Some(huella)
        && l.huella_guardada
            .as_ref()
            .is_none_or(|h| h == &super::comandos::disenos::compatibilidad(c, l))
        && !l.bloqueantes_abiertos
}

impl VistaLanding {
    /// La ficha y los pasos exigen una aprobación de esta ronda aunque se recupere el mismo archivo.
    pub fn pagina_aprobada(&self) -> bool {
        self.archivo.is_some() && self.archivo_aprobado == self.archivo && self.aprobada_en.is_some()
    }

    /// ¿Se abrió la página vigente después de aprobarla? Lo usan [`pasos_de`], la portada pública (que solo anota la primera
    /// visita) y el comando «Se abrió».
    pub fn abierta_tras_aprobar(&self) -> bool {
        matches!((self.abrio_en, self.aprobada_en), (Some(t), Some(a)) if self.pagina_aprobada() && t >= a)
    }
}

/// Calcula los pasos; `pixel_de_cuenta` es el Pixel por defecto de la cuenta que anuncia.
pub fn pasos_de(c: &VistaCampana, l: &VistaLanding, pixel_de_cuenta: bool) -> PasosVistos {
    let huella = huella_actual(c, l);
    let revisada = revision_vigente(c, l, &huella);
    let medicion = (l.datos.pixel.is_some() || pixel_de_cuenta) && l.datos.prefijo_eventos.is_some();
    let aprobada = l.pagina_aprobada();
    let despues = |t: Option<time::OffsetDateTime>| matches!((t, l.aprobada_en), (Some(t), Some(a)) if aprobada && t >= a);
    let comprobaciones = Comprobaciones {
        abrio: l.abierta_tras_aprobar(),
        meta: despues(l.meta_visto_en),
        prueba: despues(l.prueba_en),
    };
    let situacion = SituacionLanding {
        con_pagina: l.archivo.is_some(),
        revisada,
        medicion,
        enlace: l.enlace_en.is_some(),
        aprobada,
        comprobaciones,
    };
    PasosVistos {
        pasos: Pasos::calcular(&situacion),
        comprobaciones,
        huella,
    }
}
