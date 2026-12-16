//! El carrusel (WF-07C, WF-06D y WF-06T de n8n, sin los caminos repetidos): investigar → redactar → hashtags y caption →
//! imágenes → juez → borrador. Si la marca tiene plantilla de `render`, lo hace `carrusel_plantillas` (sin IA de
//! imagen ni juez: el texto sale exacto); si no, cada lámina la pinta la IA y la juzga otro modelo, con un reintento. El
//! modelo propone texto; el código verifica la cita, normaliza hashtags con la regla de la red, arma el caption y decide si
//! la lámina pasa. Usa `investigacion`, `control` y `borrador`; lo llama `productor`.

use super::avisos::juntar;
use super::borrador::{Borrador, LaminaLista, TextoDelModelo, armar_texto};
use super::carrusel_plantillas::con_plantillas;
use super::control::{PedidoLamina, lamina_con_control};
use super::entrada::EntradaTrabajo;
use super::error::ErrorProducir;
use super::investigacion::{Investigacion, investigar};
use super::plantilla::rellenar;
use super::salidas::{PublicacionCarrusel, SalidaCarrusel};
use super::sesion::{ALTO_FEED, ANCHO, Sesion};
use crate::ports::outbound::{
    AvisoDePublicacion, BuscarFuentes, ClavePrompt, Modelos, Prompts, Reloj, Render,
};
use publicaciones_domain::{
    Aviso, Formato, ModoCantidad, Proporcion, ReglaLaminas, ReglaRed, avisos_de_cita, limpiar_texto_publico,
    normalizar_hashtags,
};
use serde_json::{Value, json};

/// Lo que el carrusel necesita además de la sesión: el pedido, la regla de la red y el rango de láminas.
pub(super) struct Pedido<'a> {
    pub entrada: &'a EntradaTrabajo,
    pub regla_red: &'a ReglaRed,
    pub regla_laminas: ReglaLaminas,
}

/// Una o varias láminas según el pedido.
pub(super) fn modo_de(entrada: &EntradaTrabajo) -> ModoCantidad {
    if entrada.laminas == Some(1) {
        ModoCantidad::Individual
    } else {
        ModoCantidad::Carrusel
    }
}

/// El encargo del redactor: la marca, el tema, el formato pedido, la investigación verificada (o la nota de que no hay
/// fuentes) y los topes de la red.
pub(super) fn encargo(
    s: &Sesion<'_, impl Modelos, impl Prompts, impl Reloj>,
    p: &Pedido<'_>,
    inv: &Investigacion,
    plantillas: bool,
) -> Value {
    let (min, max) = (p.regla_laminas.minimo(), p.regla_laminas.maximo());
    let formato = match (plantillas, min == max) {
        (true, true) if max == 1 => "plantilla Renaser: UNA lámina individual".to_owned(),
        (true, _) => format!("plantilla Renaser: entre {min} y {max} láminas"),
        (false, true) if max == 1 => "imagen individual (total = 1)".to_owned(),
        (false, _) => format!("carrusel de {min} a {max} láminas"),
    };
    json!({
        "cuenta": s.marca.nombre_corto,
        "nombre_cuenta": s.marca.nombre,
        "tema": p.entrada.tema,
        "brief": p.entrada.brief,
        "formato": formato,
        "total": if min == max { json!(max) } else { json!(format!("de {min} a {max}")) },
        "cantidad": 1,
        "red": p.entrada.plataforma,
        "hashtag_de_la_marca": s.marca.hashtag,
        "tope_de_hashtags": p.regla_red.max_hashtags(),
        "tope_de_caracteres_del_caption": p.regla_red.max_caracteres(),
        "fase_del_curso": inv.fase_del_curso,
        "investigacion": investigacion_del_encargo(inv),
    })
}

/// La investigación dentro del encargo. Sin fuentes en la biblioteca no hay nada que citar: va solo una nota que le dice
/// al redactor que escriba con el tema y el brief, sin inventar fuente ni cita (el prompt vigente no se toca).
fn investigacion_del_encargo(inv: &Investigacion) -> Value {
    if inv.sin_fuentes {
        return json!({
            "nota": "La biblioteca no tiene fuentes para este tema: redacta solo con el tema y el brief. No cites ni \
                     inventes fuentes, transcripciones ni fragmentos; en source deja source_id, title y fragment \
                     vacíos y use = adaptacion.",
        });
    }
    json!({
        "idea": inv.idea, "por_que": inv.por_que, "fragmento_literal": inv.fragmento,
        "fragmento_verificado": inv.verificada, "fragmentos_de_apoyo_verificados": inv.literales,
        "fuente": { "source_id": inv.fuente_id, "titulo": inv.titulo_fuente },
        "angulos": inv.angulos, "cobertura": inv.cobertura,
    })
}

/// Produce el carrusel completo como borrador. Con plantilla de `render` en la marca usa [`con_plantillas`]; si no,
/// [`con_ia`]. Falla antes de pintar si el texto no sirve. Sin fuentes en la biblioteca sigue con la investigación vacía.
pub(super) async fn producir<M, P, R, B, Rn>(
    s: &mut Sesion<'_, M, P, R>,
    p: &Pedido<'_>,
    fuentes: &B,
    render: &Rn,
) -> Result<Borrador, ErrorProducir>
where
    M: Modelos,
    P: Prompts,
    R: Reloj,
    B: BuscarFuentes,
    Rn: Render,
{
    let inv = investigar(s, fuentes, p.entrada).await?;
    match s.marca.plantilla_render.clone() {
        Some(clave) => con_plantillas(s, p, &inv, &clave, render).await,
        None => con_ia(s, p, &inv).await,
    }
}

/// Los avisos de la cita: la del redactor contra los pasajes literales, y la investigación sin verificar. Sin fuentes
/// no hay pasajes: si aun así el redactor dice citar literal, la cita es inventada y avisa que no coincide (hallazgo de
/// la revisión); si no, nada (el aviso de «sin fuente» lo pone [`Investigacion::aviso`]).
pub(super) fn avisos_de_la_cita(
    fuente: Option<&super::salidas::FuenteCitada>,
    inv: &Investigacion,
) -> Vec<Aviso> {
    if inv.sin_fuentes {
        return if fuente.is_some_and(|f| f.es_cita_literal()) {
            vec![Aviso::CitaLiteralNoCoincide]
        } else {
            Vec::new()
        };
    }
    let (literal, citado) = fuente.map_or((false, ""), |f| (f.es_cita_literal(), f.fragment.as_str()));
    avisos_de_cita(literal, citado, &inv.literales_ref(), inv.verificada)
}

/// Una lámina del modo IA: la pinta, la juzga y reintenta una vez. La primera va sola; las demás llevan la primera de
/// referencia para conservar personajes y escenario (como WF-06D «first» y «rest»).
async fn laminas_con_ia<M: Modelos, P: Prompts, R: Reloj>(
    s: &mut Sesion<'_, M, P, R>,
    pb: &PublicacionCarrusel,
    objetivo: usize,
) -> Result<(Vec<LaminaLista>, Vec<AvisoDePublicacion>), ErrorProducir> {
    let total = u16::try_from(objetivo).unwrap_or(u16::MAX);
    let plantilla = s.texto_de(ClavePrompt::LaminaVisual);
    let nombre = s.marca.nombre.clone();
    let paleta = format!(
        "color principal de la marca {} (fondos y apoyos que combinen)",
        s.marca.color
    );
    let mut listas: Vec<LaminaLista> = Vec::with_capacity(objetivo);
    let mut avisos: Vec<AvisoDePublicacion> = Vec::new();
    for (i, lam) in pb.slides.iter().take(objetivo).enumerate() {
        let numero = u16::try_from(i + 1).unwrap_or(u16::MAX);
        let titular = limpiar_texto_publico(&lam.headline);
        let apoyo = limpiar_texto_publico(&lam.support);
        let referencias: Vec<Vec<u8>> = listas.first().map(|l| vec![l.png.clone()]).unwrap_or_default();
        let persona = if lam.with_person {
            "Si aparece una persona, es un personaje ilustrado genérico, sin parecido con personas reales."
        } else {
            ""
        };
        let prompt_de = |correccion: Option<&str>| {
            rellenar(
                plantilla,
                &[
                    ("n", &numero.to_string()),
                    ("total", &total.to_string()),
                    ("brand_name", &nombre),
                    ("palette", &paleta),
                    ("visual", &lam.visual),
                    ("headline", &titular),
                    ("support", &apoyo),
                    ("person_block", persona),
                    ("fix_block", correccion.unwrap_or("")),
                ],
            )
        };
        let pedido = PedidoLamina {
            numero,
            total,
            titular: &titular,
            apoyo: &apoyo,
            ancho: ANCHO,
            alto: ALTO_FEED,
            sin_texto: false,
        };
        let hecha = lamina_con_control(s, &pedido, &paleta, &referencias, prompt_de).await?;
        avisos.extend(hecha.aviso);
        listas.push(LaminaLista {
            titulo: Some(titular).filter(|t| !t.is_empty()),
            png: hecha.png,
        });
    }
    Ok((listas, avisos))
}

/// Comprueba lo que el dominio exige de lo que escribió el modelo: una publicación con caption y láminas con titular, y al
/// menos las láminas que pide la regla. Devuelve el motivo si no sirve (el reintento lo lleva en el encargo).
fn validar_carrusel(o: &SalidaCarrusel, regla: ReglaLaminas, modo: ModoCantidad) -> Result<(), String> {
    let Some(pb) = o.publications.first() else {
        return Err("no trae ninguna publicación".into());
    };
    if pb.caption.trim().is_empty() {
        return Err("el caption viene vacío".into());
    }
    let llegaron = pb.slides.len();
    let objetivo = regla.cantidad_objetivo(modo, llegaron);
    if llegaron < objetivo {
        return Err(format!("trae {llegaron} láminas y se piden al menos {objetivo}"));
    }
    if pb
        .slides
        .iter()
        .take(objetivo)
        .any(|l| l.headline.trim().is_empty())
    {
        return Err("una lámina viene sin titular".into());
    }
    Ok(())
}

/// El carrusel con imágenes de IA: redacta (JSON validado, un reintento), normaliza hashtags con el de la marca primero,
/// arma el caption y deja las láminas pintadas y aprobadas por el juez.
async fn con_ia<M: Modelos, P: Prompts, R: Reloj>(
    s: &mut Sesion<'_, M, P, R>,
    p: &Pedido<'_>,
    inv: &Investigacion,
) -> Result<Borrador, ErrorProducir> {
    let modo = modo_de(p.entrada);
    let regla = p.regla_laminas;
    let encargo = encargo(s, p, inv, false);
    let salida: SalidaCarrusel = s
        .redactar(
            ClavePrompt::CarruselEditorial,
            "redactar",
            "encargo",
            encargo,
            |o: &SalidaCarrusel| validar_carrusel(o, regla, modo),
        )
        .await?;
    let pb = salida
        .publications
        .into_iter()
        .next()
        .ok_or_else(|| ErrorProducir::SalidaInvalida {
            paso: "redactar",
            motivo: "no trae publicaciones".into(),
        })?;
    let objetivo = regla.cantidad_objetivo(modo, pb.slides.len());
    let mut avisos: Vec<Aviso> = inv.aviso().into_iter().collect();
    avisos.extend(avisos_de_la_cita(pb.source.as_ref(), inv));
    let hashtags = normalizar_hashtags(s.marca.hashtag.as_deref(), &pb.hashtags, p.regla_red);
    let texto = armar_texto(
        &TextoDelModelo {
            caption: &pb.caption,
            gancho: &pb.hook,
            cta: &pb.cta,
        },
        &hashtags,
        p.regla_red,
        &mut avisos,
    );
    let (laminas, avisos_de_calidad) = laminas_con_ia(s, &pb, objetivo).await?;
    let titulo = laminas
        .first()
        .and_then(|l| l.titulo.clone())
        .unwrap_or_else(|| p.entrada.tema.clone());
    Ok(Borrador {
        formato: Formato::Carrusel,
        proporcion: Proporcion::Retrato,
        titulo,
        texto: texto.como_texto().to_owned(),
        hashtags,
        laminas,
        regla_laminas: regla,
        avisos: juntar(&avisos, avisos_de_calidad),
        fuente_usada: inv.usada.clone(),
    })
}
