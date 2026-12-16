//! Lee las respuestas JSON del servicio `render` (`/render` y `/cards`) y las vuelve los tipos del puerto: decodifica cada PNG
//! y reúne los problemas por lámina. Lo usa [`super::RenderHttp`]. Cualquier cosa que no cumpla el contrato es
//! [`ErrorRender::RespuestaInvalida`]; los textos del servicio solo se copian como motivos de un problema.

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use publicaciones_application::ports::outbound::{
    ErrorRender, ImagenRenderizada, ProblemaRender, ResultadoRender,
};
use serde::Deserialize;

/// Los primeros bytes de todo PNG.
const FIRMA_PNG: &[u8] = b"\x89PNG\r\n\x1a\n";
/// Cuántos caracteres de un texto desbordado se copian al motivo (basta para ubicarlo).
const LARGO_DE_TEXTO: usize = 80;

/// Un texto que no cabe en su espacio (`/render`).
#[derive(Deserialize)]
struct Desborde {
    text: Option<String>,
    reason: Option<String>,
}

/// Un recurso que no cargó o una tipografía que falló (`/render`).
#[derive(Deserialize)]
struct Motivo {
    reason: Option<String>,
}

/// Una lámina con problemas en `/render`.
#[derive(Deserialize)]
struct ProblemaPlantilla {
    slide: u32,
    #[serde(default)]
    overflow: Vec<Desborde>,
    #[serde(default)]
    resources: Vec<Motivo>,
    fonts: Option<Motivo>,
}

/// Una lámina con problemas en `/cards`.
#[derive(Deserialize)]
struct ProblemaFlyer {
    n: u32,
    #[serde(default)]
    overflow: Vec<String>,
    #[serde(default)]
    flags: Vec<String>,
}

/// Una lámina de `/render`.
#[derive(Deserialize)]
struct LaminaPlantilla {
    n: u32,
    png_base64: String,
}

/// Una lámina de `/cards`.
#[derive(Deserialize)]
struct LaminaFlyerRespuesta {
    n: u32,
    width: u32,
    height: u32,
    png_base64: String,
    ok: bool,
}

/// La respuesta de `/render`.
#[derive(Deserialize)]
struct RespuestaPlantillas {
    ok: bool,
    width: u32,
    height: u32,
    slides: Vec<LaminaPlantilla>,
    #[serde(default)]
    issues: Vec<ProblemaPlantilla>,
}

/// La respuesta de `/cards`.
#[derive(Deserialize)]
struct RespuestaFlyer {
    ok: bool,
    slides: Vec<LaminaFlyerRespuesta>,
    #[serde(default)]
    issues: Vec<ProblemaFlyer>,
}

/// La respuesta de error del servicio (`{"ok": false, "errors": [...]}`).
#[derive(Deserialize)]
struct RespuestaError {
    #[serde(default)]
    errors: Vec<String>,
}

/// Los motivos que dio el servicio en un 400; si no se pueden leer, uno genérico.
pub(crate) fn motivos_de_rechazo(cuerpo: &[u8]) -> Vec<String> {
    let motivos = serde_json::from_slice::<RespuestaError>(cuerpo)
        .map(|r| r.errors)
        .unwrap_or_default();
    if motivos.is_empty() {
        vec!["el servicio rechazó el pedido".into()]
    } else {
        motivos
    }
}

/// Decodifica el PNG de una lámina y comprueba su firma: base64 roto o un archivo que no es PNG son una respuesta inválida.
fn decodificar_png(base64: &str) -> Result<Vec<u8>, ErrorRender> {
    let bytes = STANDARD
        .decode(base64)
        .map_err(|_| ErrorRender::RespuestaInvalida)?;
    if bytes.starts_with(FIRMA_PNG) {
        Ok(bytes)
    } else {
        Err(ErrorRender::RespuestaInvalida)
    }
}

/// Un texto recortado a [`LARGO_DE_TEXTO`] caracteres.
fn recortar(texto: &str) -> String {
    texto.chars().take(LARGO_DE_TEXTO).collect()
}

/// Agrupa los motivos de las láminas con problemas, en el orden en que llegaron.
fn problemas_de_plantillas(issues: Vec<ProblemaPlantilla>) -> Vec<ProblemaRender> {
    let mut problemas = Vec::new();
    for i in issues {
        let mut motivos = Vec::new();
        for d in i.overflow {
            let razon = d.reason.unwrap_or_else(|| "texto fuera de su espacio".into());
            motivos.push(match d.text {
                Some(t) => format!("{razon}: «{}»", recortar(&t)),
                None => razon,
            });
        }
        motivos.extend(
            i.resources
                .into_iter()
                .map(|r| format!("recurso: {}", r.reason.as_deref().unwrap_or("no cargó"))),
        );
        if let Some(f) = i.fonts {
            motivos.push(f.reason.unwrap_or_else(|| "la tipografía no cargó".into()));
        }
        problemas.push(ProblemaRender {
            numero: i.slide,
            motivos,
        });
    }
    problemas
}

/// Lee la respuesta de `/render` esperando `esperadas` láminas.
pub(crate) fn leer_plantillas(cuerpo: &[u8], esperadas: usize) -> Result<ResultadoRender, ErrorRender> {
    let r: RespuestaPlantillas =
        serde_json::from_slice(cuerpo).map_err(|_| ErrorRender::RespuestaInvalida)?;
    if r.slides.len() != esperadas {
        return Err(ErrorRender::RespuestaInvalida);
    }
    let con_problemas: Vec<u32> = r.issues.iter().map(|i| i.slide).collect();
    let laminas = r
        .slides
        .into_iter()
        .map(|s| {
            Ok(ImagenRenderizada {
                numero: s.n,
                ancho: r.width,
                alto: r.height,
                png: decodificar_png(&s.png_base64)?,
                correcta: !con_problemas.contains(&s.n),
            })
        })
        .collect::<Result<Vec<_>, ErrorRender>>()?;
    Ok(ResultadoRender {
        correcto: r.ok,
        laminas,
        problemas: problemas_de_plantillas(r.issues),
    })
}

/// Lee la respuesta de `/cards` esperando `esperadas` láminas.
pub(crate) fn leer_flyer(cuerpo: &[u8], esperadas: usize) -> Result<ResultadoRender, ErrorRender> {
    let r: RespuestaFlyer = serde_json::from_slice(cuerpo).map_err(|_| ErrorRender::RespuestaInvalida)?;
    if r.slides.len() != esperadas {
        return Err(ErrorRender::RespuestaInvalida);
    }
    let laminas = r
        .slides
        .into_iter()
        .map(|s| {
            Ok(ImagenRenderizada {
                numero: s.n,
                ancho: s.width,
                alto: s.height,
                png: decodificar_png(&s.png_base64)?,
                correcta: s.ok,
            })
        })
        .collect::<Result<Vec<_>, ErrorRender>>()?;
    let problemas = (r.issues.into_iter())
        .map(|i| ProblemaRender {
            numero: i.n,
            motivos: i.overflow.into_iter().chain(i.flags).collect(),
        })
        .collect();
    Ok(ResultadoRender {
        correcto: r.ok,
        laminas,
        problemas,
    })
}
