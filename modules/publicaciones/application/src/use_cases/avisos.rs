//! Los avisos que el arnés deja con la publicación (spec 012 «Aclarado» 18): los del dominio (caption largo, promesa
//! prohibida, cita sin verificar…) con un código estable, y los de calidad (una lámina que no pasó el control tras el
//! reintento, o que `render` marcó incorrecta). No bloquean: la publicación se entrega por aprobar y Coordinación los ve.
//! Los arman `carrusel`, `post` y `flyer`; los guarda `entrega` con `GuardarPublicacion`.

use crate::ports::outbound::{AvisoDePublicacion, ResultadoRender};
use publicaciones_domain::Aviso;

/// Código de los avisos de calidad de una lámina.
pub(super) const CONTROL_DE_CALIDAD: &str = "control_de_calidad";

/// El código estable de un aviso del dominio.
fn codigo_de(a: &Aviso) -> &'static str {
    match a {
        Aviso::CaptionSuperaLimite { .. } => "caption_supera_limite",
        Aviso::PromesaNoPermitida => "promesa_no_permitida",
        Aviso::FaltanDatosPorCompletar => "faltan_datos_por_completar",
        Aviso::HashtagsIncompletos { .. } => "hashtags_incompletos",
        Aviso::LaminasFueraDeRango { .. } => "laminas_fuera_de_rango",
        Aviso::LaminaUnicaEsperada { .. } => "lamina_unica_esperada",
        Aviso::CarruselCorto { .. } => "carrusel_corto",
        Aviso::CitaLiteralNoCoincide => "cita_literal_no_coincide",
        Aviso::FragmentoSinVerificar => "fragmento_sin_verificar",
        Aviso::DatoCriticoMuyLargo { .. } => "dato_critico_muy_largo",
        Aviso::CaptionSinDatosExactos { .. } => "caption_sin_datos_exactos",
        Aviso::TextosDelFlyerLargos => "textos_del_flyer_largos",
        Aviso::EnlaceOTelefonoEnTexto => "enlace_o_telefono_en_texto",
    }
}

/// Los avisos del dominio como se guardan, seguidos de los de calidad, en ese orden.
pub(super) fn juntar(dominio: &[Aviso], calidad: Vec<AvisoDePublicacion>) -> Vec<AvisoDePublicacion> {
    dominio
        .iter()
        .map(|a| AvisoDePublicacion {
            codigo: codigo_de(a).to_owned(),
            mensaje: a.mensaje(),
            lamina: None,
        })
        .chain(calidad)
        .collect()
}

/// El aviso de una lámina que no pasó el control de calidad ni con el reintento: dice cuál y por qué.
pub(super) fn de_calidad(lamina: u16, motivo: &str) -> AvisoDePublicacion {
    AvisoDePublicacion {
        codigo: CONTROL_DE_CALIDAD.to_owned(),
        mensaje: format!("la lámina {lamina} no pasó el control de calidad: {motivo}"),
        lamina: Some(lamina),
    }
}

/// Los avisos de lo que `render` marcó mal: uno por problema, con su lámina; si no dijo cuál, uno general.
pub(super) fn de_render(r: &ResultadoRender) -> Vec<AvisoDePublicacion> {
    let mut avisos: Vec<AvisoDePublicacion> = r
        .problemas
        .iter()
        .map(|p| de_calidad(u16::try_from(p.numero).unwrap_or(0), &p.motivos.join("; ")))
        .collect();
    if !r.correcto && avisos.is_empty() {
        avisos.push(AvisoDePublicacion {
            codigo: CONTROL_DE_CALIDAD.to_owned(),
            mensaje: "el servicio de plantillas marcó la publicación como incorrecta".to_owned(),
            lamina: None,
        });
    }
    avisos
}
