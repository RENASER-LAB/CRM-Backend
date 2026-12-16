//! Arma el cuerpo JSON de `POST /render` y de `POST /cards` a partir de los pedidos del puerto. Solo construye datos: no
//! habla con la red. Lo usa [`super::RenderHttp`]. Lo que el servicio también valida (campos de cada plantilla, colores)
//! lo sigue validando él; aquí se comprueba solo lo que impediría armar el cuerpo.

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use publicaciones_application::ports::outbound::{
    AspectoFlyer, ErrorRender, LaminaFlyer, Paleta, PedidoFlyer, PedidoLaminas,
};
use serde_json::{Map, Value, json};

/// Tipos de imagen que acepta el servicio para la foto de una persona.
const TIPOS_DE_FOTO: [&str; 3] = ["image/png", "image/jpeg", "image/webp"];

/// La paleta como la espera el servicio (`surface`, `dark`, `ink`, `accent`); `None` si no trae ningún color.
fn paleta_json(paleta: &Option<Paleta>) -> Option<Value> {
    let p = paleta.as_ref()?;
    let mut colores = Map::new();
    for (clave, valor) in [
        ("surface", &p.superficie),
        ("dark", &p.oscuro),
        ("ink", &p.tinta),
        ("accent", &p.acento),
    ] {
        if let Some(v) = valor {
            colores.insert(clave.into(), json!(v));
        }
    }
    (!colores.is_empty()).then_some(Value::Object(colores))
}

/// El cuerpo de `POST /render`: `{"campaign": {id, brand, family, title, slides}, "palette"?}`. Cada lámina del pedido es
/// una cadena JSON que debe ser un objeto; si alguna no lo es, se rechaza sin llamar al servicio.
pub(crate) fn cuerpo_laminas(pedido: &PedidoLaminas) -> Result<Value, ErrorRender> {
    let mut laminas = Vec::with_capacity(pedido.laminas.len());
    for (i, texto) in pedido.laminas.iter().enumerate() {
        match serde_json::from_str::<Value>(texto) {
            Ok(v @ Value::Object(_)) => laminas.push(v),
            _ => {
                return Err(ErrorRender::Invalido(vec![format!(
                    "Lámina {}: no es un objeto JSON.",
                    i + 1
                )]));
            }
        }
    }
    let mut cuerpo = json!({
        "campaign": {
            "id": pedido.id,
            "brand": pedido.marca,
            "family": pedido.familia,
            "title": pedido.titulo,
            "slides": laminas,
        }
    });
    if let (Some(paleta), Some(objeto)) = (paleta_json(&pedido.paleta), cuerpo.as_object_mut()) {
        objeto.insert("palette".into(), paleta);
    }
    Ok(cuerpo)
}

/// La foto como `data:` URL (el servicio solo acepta imágenes embebidas, nunca direcciones).
fn foto_json(lamina: &LaminaFlyer, numero: usize) -> Result<Value, ErrorRender> {
    let Some(foto) = &lamina.foto else {
        return Ok(Value::Null);
    };
    if !TIPOS_DE_FOTO.contains(&foto.tipo_mime.as_str()) {
        return Err(ErrorRender::Invalido(vec![format!(
            "Lámina {numero}: la foto debe ser PNG, JPEG o WebP."
        )]));
    }
    Ok(json!(format!(
        "data:{};base64,{}",
        foto.tipo_mime,
        STANDARD.encode(&foto.bytes)
    )))
}

/// Una lámina del flyer como la espera `cards.cjs` (`headline`, `aspect`, `critical`…).
fn lamina_flyer_json(lamina: &LaminaFlyer, numero: usize) -> Result<Value, ErrorRender> {
    let aspecto = match lamina.aspecto {
        AspectoFlyer::Feed4x5 => "4:5",
        AspectoFlyer::Historia9x16 => "9:16",
    };
    let datos: Vec<Value> = (lamina.datos.iter())
        .map(|d| json!({ "field": d.campo, "value": d.valor }))
        .collect();
    Ok(json!({
        "n": lamina.numero,
        "total": lamina.total,
        "aspect": aspecto,
        "kicker": lamina.antetitulo,
        "headline": lamina.titular,
        "support": lamina.apoyo,
        "bullets": lamina.puntos,
        "critical": datos,
        "cta": lamina.llamada,
        "person_photo": foto_json(lamina, numero)?,
        "requires_person": lamina.requiere_persona,
        "flags": lamina.banderas,
    }))
}

/// El cuerpo de `POST /cards`: `{"brand", "cards": [...], "palette"?}`.
pub(crate) fn cuerpo_flyer(pedido: &PedidoFlyer) -> Result<Value, ErrorRender> {
    let laminas = (pedido.laminas.iter().enumerate())
        .map(|(i, l)| lamina_flyer_json(l, i + 1))
        .collect::<Result<Vec<_>, _>>()?;
    let mut cuerpo = json!({ "brand": pedido.marca, "cards": laminas });
    if let (Some(paleta), Some(objeto)) = (paleta_json(&pedido.paleta), cuerpo.as_object_mut()) {
        objeto.insert("palette".into(), paleta);
    }
    Ok(cuerpo)
}
