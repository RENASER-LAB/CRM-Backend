//! El post de una sola imagen (WF-06 y WF-06B de n8n): redactar → hashtags y caption → imagen → juez → borrador. El
//! modelo escribe el texto y la escena; el código normaliza hashtags con la regla de la red, arma el caption y decide si la
//! imagen pasa, con un reintento. La imagen no lleva texto. Usa `control` y `borrador`; lo llama `productor`.

use super::avisos::juntar;
use super::borrador::{Borrador, LaminaLista, TextoDelModelo, armar_texto};
use super::control::{PedidoLamina, lamina_con_control};
use super::entrada::EntradaTrabajo;
use super::error::ErrorProducir;
use super::plantilla::rellenar;
use super::salidas::{OpcionPost, SalidaPost, VariantePost};
use super::sesion::{ALTO_FEED, ANCHO, Sesion};
use crate::ports::outbound::{ClavePrompt, Modelos, Prompts, Reloj};
use publicaciones_domain::{Formato, Proporcion, ReglaLaminas, ReglaRed, normalizar_hashtags};
use serde_json::json;

/// La variante de la red pedida dentro de la primera opción, si el modelo la dio.
fn variante<'a>(o: &'a SalidaPost, red: &str) -> Option<(&'a OpcionPost, &'a VariantePost)> {
    let opcion = o.options.first()?;
    let v = opcion.variants.iter().find(|v| v.platform == red)?;
    Some((opcion, v))
}

/// Produce el post como borrador. El estilo de la marca no existe como dato: el prompt recibe su nombre corto.
pub(super) async fn producir<M: Modelos, P: Prompts, R: Reloj>(
    s: &mut Sesion<'_, M, P, R>,
    entrada: &EntradaTrabajo,
    regla_red: &ReglaRed,
) -> Result<Borrador, ErrorProducir> {
    let encargo = json!({
        "content_type": "image",
        "brand_hint": s.marca.nombre_corto,
        "nombre_cuenta": s.marca.nombre,
        "tema": entrada.tema,
        "brief": entrada.brief,
        "platforms": [entrada.plataforma],
        "cantidad": 1,
        "hashtag_de_la_marca": s.marca.hashtag,
        "tope_de_hashtags": regla_red.max_hashtags(),
        "tope_de_caracteres_del_caption": regla_red.max_caracteres(),
    });
    let red = entrada.plataforma.clone();
    let salida: SalidaPost = s
        .redactar(
            ClavePrompt::PostCreativo,
            "redactar",
            "encargo",
            encargo,
            |o: &SalidaPost| match variante(o, &red) {
                None => Err(format!("no trae la variante de {red}")),
                Some((_, v)) if v.caption.trim().is_empty() => Err("el caption viene vacío".into()),
                Some(_) => Ok(()),
            },
        )
        .await?;
    let (opcion, v) = variante(&salida, &red).ok_or_else(|| ErrorProducir::SalidaInvalida {
        paso: "redactar",
        motivo: format!("no trae la variante de {red}"),
    })?;
    let mut avisos = Vec::new();
    let hashtags = normalizar_hashtags(s.marca.hashtag.as_deref(), &v.hashtags, regla_red);
    let texto = armar_texto(
        &TextoDelModelo {
            caption: &v.caption,
            gancho: &v.hook,
            cta: &v.cta,
        },
        &hashtags,
        regla_red,
        &mut avisos,
    );
    let escena = if opcion.visual_brief.trim().is_empty() {
        opcion.concept.as_str()
    } else {
        opcion.visual_brief.as_str()
    };
    let plantilla = s.texto_de(ClavePrompt::ImagenVisual);
    let nombre = s.marca.nombre.clone();
    let estilo = s.marca.nombre_corto.clone();
    let prompt_de = |correccion: Option<&str>| {
        let base = rellenar(
            plantilla,
            &[
                ("brand_name", &nombre),
                ("brand_style", &estilo),
                ("visual_brief", escena),
            ],
        );
        match correccion {
            Some(c) => format!("{base}\n{c}"),
            None => base,
        }
    };
    let pedido = PedidoLamina {
        numero: 1,
        total: 1,
        titular: "",
        apoyo: "",
        ancho: ANCHO,
        alto: ALTO_FEED,
        sin_texto: true,
    };
    let paleta = format!("color principal de la marca {}", s.marca.color);
    let hecha = lamina_con_control(s, &pedido, &paleta, &[], prompt_de).await?;
    let titulo = [opcion.concept.trim(), entrada.tema.as_str()]
        .into_iter()
        .find(|t| !t.is_empty())
        .unwrap_or("Publicación")
        .to_owned();
    Ok(Borrador {
        formato: Formato::Imagen,
        proporcion: Proporcion::Retrato,
        titulo,
        texto: texto.como_texto().to_owned(),
        hashtags,
        laminas: vec![LaminaLista {
            titulo: None,
            png: hecha.png,
        }],
        regla_laminas: ReglaLaminas::nueva(1, 1)?,
        avisos: juntar(&avisos, hecha.aviso.into_iter().collect()),
        fuente_usada: None,
    })
}
