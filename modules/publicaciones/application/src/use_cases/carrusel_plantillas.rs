//! El carrusel con plantillas de `render` (WF-06T de n8n): el modelo escribe láminas de plantilla (`carousel_template`), el
//! servicio las dibuja con el texto exacto y lo que no sale bien (texto que desborda, tipografía que no cargó) no se
//! entrega. No hay juez de imagen. Usa lo mismo que `carrusel` (investigación, caption y hashtags) y el puerto `Render`;
//! lo llama `carrusel::producir` cuando la marca tiene clave de plantilla.

use super::borrador::{Borrador, LaminaLista, TextoDelModelo, armar_texto};
use super::carrusel::{Pedido, avisos_de_la_cita, encargo, modo_de};
use super::error::ErrorProducir;
use super::investigacion::Investigacion;
use super::salidas::SalidaPlantillas;
use super::sesion::Sesion;
use crate::ports::outbound::{ClavePrompt, ErrorRender, Modelos, PedidoLaminas, Prompts, Reloj, Render};
use publicaciones_domain::{Aviso, Formato, Proporcion, normalizar_hashtags};
use serde_json::{Value, json};

/// Los campos que usa cada tipo de lámina de las plantillas de `render` (los demás se descartan, como en n8n).
const CAMPOS_DE_PLANTILLA: [(&str, &[&str]); 8] = [
    ("levels-cover", &["title", "subtitle"]),
    ("level", &["number", "text", "detail", "cta"]),
    ("contrast", &["title", "rows", "note"]),
    ("contrast-focus", &["kicker", "title", "row", "detail", "cta"]),
    ("blocks", &["steps", "note"]),
    (
        "block-focus",
        &["kicker", "title", "shape", "active", "detail", "cta"],
    ),
    (
        "loops",
        &[
            "negativeTitle",
            "negativeNodes",
            "positiveTitle",
            "positiveNodes",
            "cta",
        ],
    ),
    ("loop-focus", &["kicker", "title", "nodes", "active", "detail"]),
];

/// ¿Trae el valor algo que mostrar? Texto, lista u objeto no vacíos; número positivo (`active` admite 0).
fn tiene_valor(campo: &str, v: &Value) -> bool {
    match v {
        Value::String(t) => !t.trim().is_empty(),
        Value::Array(a) => !a.is_empty(),
        Value::Object(o) => !o.is_empty(),
        Value::Number(n) => campo == "active" || n.as_i64().is_some_and(|x| x > 0),
        _ => false,
    }
}

/// Deja de una lámina de plantilla solo los campos de su tipo y con valor (el filtro de n8n). `None` si no trae tipo
/// conocido.
fn lamina_de_plantilla(v: &Value) -> Option<Value> {
    let tipo = v.get("type")?.as_str()?;
    let (_, campos) = CAMPOS_DE_PLANTILLA.iter().find(|(t, _)| *t == tipo)?;
    let mut salida = serde_json::Map::new();
    salida.insert("type".into(), json!(tipo));
    for campo in *campos {
        if let Some(valor) = v.get(*campo).filter(|x| tiene_valor(campo, x)) {
            salida.insert((*campo).into(), valor.clone());
        }
    }
    if v.get("dark").and_then(Value::as_bool) == Some(true) {
        salida.insert("dark".into(), json!(true));
    }
    Some(Value::Object(salida))
}

/// Quita los marcadores `**` y `[[ ]]` y junta espacios (el `plain` de n8n).
fn sin_marcas(texto: &str) -> String {
    texto
        .replace("**", "")
        .replace("[[", "")
        .replace("]]", "")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// El título de una lámina de plantilla: su primer texto con valor (el `head` de n8n).
fn titulo_de_lamina(v: &Value) -> Option<String> {
    ["title", "text", "negativeTitle"]
        .iter()
        .find_map(|k| v.get(*k).and_then(Value::as_str))
        .map(sin_marcas)
        .filter(|t| !t.is_empty())
}

/// El carrusel con plantillas de `render`: el modelo escribe láminas de plantilla, el servicio las dibuja y lo que no sale
/// bien (texto que desborda, tipografía que no cargó) no se entrega. No hay juez de imagen: el texto sale exacto.
pub(super) async fn con_plantillas<M, P, R, Rn>(
    s: &mut Sesion<'_, M, P, R>,
    p: &Pedido<'_>,
    inv: &Investigacion,
    clave: &str,
    render: &Rn,
) -> Result<Borrador, ErrorProducir>
where
    M: Modelos,
    P: Prompts,
    R: Reloj,
    Rn: Render,
{
    let regla = p.regla_laminas;
    let modo = modo_de(p.entrada);
    let encargo = encargo(s, p, inv, true);
    let salida: SalidaPlantillas = s
        .redactar(
            ClavePrompt::CarruselPlantillas,
            "redactar_plantillas",
            "encargo",
            encargo,
            |o: &SalidaPlantillas| {
                let validas = o.slides.iter().filter_map(lamina_de_plantilla).count();
                if o.caption.trim().is_empty() {
                    Err("el caption viene vacío".into())
                } else if validas < regla.cantidad_objetivo(modo, validas) || validas == 0 {
                    Err(format!(
                        "trae {validas} láminas válidas y se piden al menos {}",
                        regla.minimo()
                    ))
                } else {
                    Ok(())
                }
            },
        )
        .await?;
    let validas: Vec<Value> = salida.slides.iter().filter_map(lamina_de_plantilla).collect();
    let objetivo = regla.cantidad_objetivo(modo, validas.len());
    let laminas_json: Vec<Value> = validas.into_iter().take(objetivo).collect();
    let titulos: Vec<Option<String>> = laminas_json.iter().map(titulo_de_lamina).collect();
    let resultado = render
        .laminas(&PedidoLaminas {
            id: format!("pub-{}", p.entrada.publicacion),
            marca: clave.to_owned(),
            familia: salida.family.clone(),
            titulo: sin_marcas(&salida.title),
            laminas: laminas_json.iter().map(Value::to_string).collect(),
            paleta: None,
        })
        .await?;
    if !resultado.correcto || resultado.laminas.len() != laminas_json.len() {
        return Err(match resultado.problemas.first() {
            Some(pr) if !resultado.correcto => ErrorProducir::ControlDeCalidad {
                lamina: u16::try_from(pr.numero).unwrap_or(0),
                motivo: pr.motivos.join("; "),
            },
            _ => ErrorProducir::Render(ErrorRender::RespuestaInvalida),
        });
    }
    let mut imagenes = resultado.laminas;
    imagenes.sort_by_key(|i| i.numero);
    let laminas: Vec<LaminaLista> = imagenes
        .into_iter()
        .zip(titulos)
        .map(|(i, titulo)| LaminaLista { titulo, png: i.png })
        .collect();
    let mut avisos: Vec<Aviso> = inv.aviso().into_iter().collect();
    avisos.extend(avisos_de_la_cita(salida.source.as_ref(), inv));
    let hashtags = normalizar_hashtags(s.marca.hashtag.as_deref(), &salida.hashtags, p.regla_red);
    let texto = armar_texto(
        &TextoDelModelo {
            caption: &salida.caption,
            gancho: &salida.hook,
            cta: &salida.cta,
        },
        &hashtags,
        p.regla_red,
        &mut avisos,
    );
    let titulo = [
        laminas.first().and_then(|l| l.titulo.clone()),
        Some(sin_marcas(&salida.title)),
    ]
    .into_iter()
    .flatten()
    .find(|t| !t.is_empty())
    .unwrap_or_else(|| p.entrada.tema.clone());
    Ok(Borrador {
        formato: Formato::Carrusel,
        proporcion: Proporcion::Retrato,
        titulo,
        texto: texto.como_texto().to_owned(),
        hashtags,
        laminas,
        regla_laminas: regla,
        avisos,
    })
}
