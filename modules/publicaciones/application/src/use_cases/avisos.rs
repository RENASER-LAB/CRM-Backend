//! Los avisos que el arnés deja con la publicación (spec 012 «Aclarado» 18): los del dominio (caption largo, promesa
//! prohibida, cita sin verificar…) con un código estable, y los de calidad (una lámina que no pasó el control tras el
//! reintento, o que `render` marcó incorrecta). No bloquean: la publicación se entrega por aprobar y Coordinación los ve.
//! Los arman `carrusel`, `post` y `flyer`; los guarda `entrega` con `GuardarPublicacion`.

use crate::ports::outbound::{AvisoDePublicacion, ResultadoRender};
use publicaciones_domain::Aviso;

/// Código de los avisos de calidad de una lámina.
pub(super) const CONTROL_DE_CALIDAD: &str = "control_de_calidad";
/// Lo más largo que puede ser el mensaje de un aviso, en caracteres: el mismo tope que la tabla `publicacion_avisos`
/// (`CHECK … BETWEEN 1 AND 1000`). Más largo, el guardado fallaría y se perdería la publicación entera.
const MAX_MENSAJE_AVISO: usize = 1000;
/// Cómo termina un mensaje que se cortó.
const CORTE: char = '…';

/// Acota un mensaje a [`MAX_MENSAJE_AVISO`] caracteres, con «…» al final si se cortó. Lo que viene de `render` o del juez
/// no tiene tope propio; todo aviso pasa por aquí (en [`juntar`], por donde salen todos hacia la publicación) antes de llegar al guardado.
fn acotar_mensaje(mensaje: String) -> String {
    if mensaje.chars().count() <= MAX_MENSAJE_AVISO {
        return mensaje;
    }
    let mut corto: String = mensaje.chars().take(MAX_MENSAJE_AVISO - 1).collect();
    corto.push(CORTE);
    corto
}

/// La lámina de un aviso a partir del número que dio otro servicio: solo si cabe en el orden de una lámina (desde 1); si
/// no, el aviso queda para toda la publicación. El guardado lo pasa a `smallint` (`i16`) y exige `>= 1`: por eso el
/// rango es 1..=32767 y no el de `u16` (hallazgo de la revisión: un 40000 cerraba el trabajo como fallido).
fn lamina_valida(numero: u32) -> Option<u16> {
    i16::try_from(numero)
        .ok()
        .filter(|n| *n >= 1)
        .and_then(|n| u16::try_from(n).ok())
}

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
        Aviso::SinFuenteDeBiblioteca => "sin_fuente_de_biblioteca",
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
        .map(|a| AvisoDePublicacion {
            mensaje: acotar_mensaje(a.mensaje),
            ..a
        })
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
        .map(|p| match lamina_valida(p.numero) {
            Some(lamina) => de_calidad(lamina, &p.motivos.join("; ")),
            None => AvisoDePublicacion {
                codigo: CONTROL_DE_CALIDAD.to_owned(),
                mensaje: format!(
                    "el servicio de plantillas marcó un problema: {}",
                    p.motivos.join("; ")
                ),
                lamina: None,
            },
        })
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

#[cfg(test)]
mod pruebas {
    use super::lamina_valida;

    #[test]
    fn la_lamina_del_aviso_cabe_en_smallint_o_va_a_toda_la_publicacion() {
        assert_eq!(lamina_valida(1), Some(1));
        assert_eq!(lamina_valida(32767), Some(32767));
        for fuera in [0, 32768, 40000, 70000] {
            assert_eq!(lamina_valida(fuera), None, "{fuera}");
        }
    }
}
