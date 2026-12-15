//! El control de calidad de una imagen con el juez: pintar, juzgar y decidir con el código (no con el modelo) si pasa,
//! con un solo reintento con las correcciones del juez. Es lo que comparten las láminas del carrusel y el post; el flyer
//! tiene su variante en `flyer`. Usa [`Sesion`] y las reglas `juzgar_lamina` y `debe_reintentar` del dominio.

use super::avisos::de_calidad;
use super::error::ErrorProducir;
use super::salidas::SalidaQaLamina;
use super::sesion::Sesion;
use crate::ports::outbound::{AvisoDePublicacion, ClavePrompt, Modelos, Prompts, Reloj};
use publicaciones_domain::{
    InformeQa, debe_reintentar, instruccion_de_reintento, juzgar_lamina, limpiar_instruccion_del_juez,
};
use serde_json::{Value, json};

/// Cuántos caracteres de las correcciones del juez pasan al motivo del fallo.
const MAX_MOTIVO: usize = 200;

/// Una lámina lista: su PNG y, si el juez la rechazó también en el reintento, el aviso para quien aprueba.
pub(super) struct LaminaJuzgada {
    pub png: Vec<u8>,
    pub aviso: Option<AvisoDePublicacion>,
}

/// Lo que se pide de una lámina: su numeración, su texto esperado y su medida.
pub(super) struct PedidoLamina<'a> {
    pub numero: u16,
    pub total: u16,
    pub titular: &'a str,
    pub apoyo: &'a str,
    pub ancho: u32,
    pub alto: u32,
    /// La imagen no lleva texto (el post): el juez no debe exigir titular ni numeración.
    pub sin_texto: bool,
}

/// Convierte el informe leído del juez en el del dominio.
fn informe_del_dominio(s: SalidaQaLamina) -> InformeQa {
    InformeQa {
        pasa_segun_el_modelo: s.verdict == "pass",
        errores_de_ortografia: s.spelling_errors,
        // Lo que pide el juez entra al prompt del reintento: una línea, sin comillas y con tope.
        instrucciones_de_correccion: limpiar_instruccion_del_juez(&s.fix_instructions),
        paleta_ok: s.palette_ok,
        numeracion_ok: s.numbering_ok,
        elementos_no_deseados: s.unwanted_elements,
        texto_sobre_rostro: s.text_over_face,
        identidad: s.identity_match,
        diseno: s.design_match,
        personajes_protegidos: s.protected_characters,
        letras_deformes: s
            .malformed_letters
            .iter()
            .map(|l| limpiar_instruccion_del_juez(l))
            .collect(),
    }
}

/// Lo que el juez debe comparar (`<esperado>` de `slide_qa`). Sin texto, avisa que no hay titular ni numeración.
fn esperado(pedido: &PedidoLamina<'_>, paleta: &str) -> Value {
    let mut v = json!({
        "lamina": format!("{}/{}", pedido.numero, pedido.total),
        "titular": pedido.titular,
        "apoyo": pedido.apoyo,
        "paleta": paleta,
        "persona_esperada": false,
        "referencia_de_diseno": false,
    });
    if pedido.sin_texto
        && let Some(o) = v.as_object_mut()
    {
        o.insert(
            "nota".into(),
            json!("Imagen sin texto: no hay titular, apoyo ni numeración. Marca text_matches y numbering_ok en true y spelling_errors vacío; juzga solo la imagen, la paleta y los elementos no deseados."),
        );
    }
    v
}

/// Corta el texto a `MAX_MOTIVO` caracteres para el motivo del fallo.
fn acotar(texto: &str) -> String {
    texto.chars().take(MAX_MOTIVO).collect()
}

/// Pinta la lámina, la juzga y decide con el código: pasa, o se rehace una vez con las correcciones del juez; si tampoco
/// pasa, se queda con la última imagen y deja un aviso de calidad (se entrega por aprobar CON AVISO, no se descarta).
/// `prompt_de` arma el prompt, con las correcciones si es el reintento; `referencias` van con cada pedido de imagen (la
/// primera lámina del carrusel, para mantener personajes y escenario).
pub(super) async fn lamina_con_control<M: Modelos, P: Prompts, R: Reloj>(
    s: &mut Sesion<'_, M, P, R>,
    pedido: &PedidoLamina<'_>,
    paleta: &str,
    referencias: &[Vec<u8>],
    prompt_de: impl Fn(Option<&str>) -> String,
) -> Result<LaminaJuzgada, ErrorProducir> {
    let mut correccion: Option<String> = None;
    let mut intento: u8 = 1;
    loop {
        let png = s
            .pintar(
                prompt_de(correccion.as_deref()),
                referencias.to_vec(),
                pedido.ancho,
                pedido.alto,
            )
            .await?;
        let informe = s
            .juzgar::<SalidaQaLamina>(
                ClavePrompt::LaminaQa,
                "esperado",
                &esperado(pedido, paleta),
                vec![png.clone()],
            )
            .await?
            .map_or_else(InformeQa::fallo_del_juez, informe_del_dominio);
        let resultado = juzgar_lamina(&informe, &[]);
        if resultado.pasa {
            return Ok(LaminaJuzgada { png, aviso: None });
        }
        if !debe_reintentar(false, intento, &[]) {
            let motivo = if resultado.instrucciones_de_correccion.is_empty() {
                "el juez la rechazó".to_owned()
            } else {
                acotar(&resultado.instrucciones_de_correccion)
            };
            return Ok(LaminaJuzgada {
                png,
                aviso: Some(de_calidad(pedido.numero, &motivo)),
            });
        }
        correccion = instruccion_de_reintento(&resultado.instrucciones_de_correccion);
        intento += 1;
    }
}
