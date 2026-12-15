//! Adaptador de imagen al puente `chatgpt` (servicio Node que se conserva, `~/Documentos/N8NPublicaciones/chatgpt`).
//! Implementa [`ProveedorImagen`] de `ia-application` con [`ClienteHttp`] de `plataforma`: tiempo máximo, tope de pedidos a
//! la vez y tope de bytes los pone ese cliente, que arma `apps/api` desde la configuración.
//!
//! Contrato leído en el código del puente (`images.cjs` y `server.cjs`, solo lectura):
//! - `POST {base}/v1/images/responses` con la cabecera `x-renaser-token` (`server.cjs:84`, `:101`).
//! - Cuerpo con formato Responses: `input[].content[]` con partes `input_text` y `input_image` (`image_url` = data:URL base64
//!   de png, jpeg, webp o gif) y **una sola** herramienta `image_generation` con `model: "gpt-image-2"`, `size`
//!   `NNNxNNNN` y `output_format: "png"` (`images.cjs:46-72`). Hasta 16 imágenes, prompt de hasta 100 000 caracteres.
//! - Éxito: 200 con `output[]` y un elemento `type: "image_generation_call"` cuyo `result` es el PNG en base64
//!   (`images.cjs:104-107`).
//! - Fallos: `{"error":{"code","message"}}` (`server.cjs:154`). 429 `image_plan_limit` = cupo del plan agotado
//!   (`images.cjs:92`); 503 `images_reauthorize` o `chatgpt_login_required` = sesión vencida (`images.cjs:92-94`,
//!   `auth.cjs:155`); 401 `unauthorized` = token del servicio mal puesto (`server.cjs:84`).

use crate::errores::ErrorArmado;
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use ia_api::{Consumo, ImagenEntrada, ImagenGenerada, PedidoImagen};
use ia_application::{Destino, ErrorProveedor, ProveedorImagen};
use plataforma::cliente_http::{ClienteHttp, ErrorClienteHttp};
use rig_core::message::{ImageMediaType, MimeType};
use serde::Deserialize;
use serde_json::json;

/// Modelo único que acepta el puente de cuenta (`images.cjs:6`, `:47`).
const MODELO_IMAGEN: &str = "gpt-image-2";
/// Cabecera con el token del servicio (`server.cjs:84`).
const CABECERA_TOKEN: &str = "x-renaser-token";
/// Máximo de imágenes de referencia que acepta el puente (`images.cjs:52`).
const MAX_REFERENCIAS: usize = 16;
/// Máximo de caracteres del prompt que acepta el puente (`images.cjs:49`).
const MAX_PROMPT: usize = 100_000;
/// Firma de un archivo PNG; el puente también la exige (`images.cjs:100`).
const FIRMA_PNG: [u8; 8] = [137, 80, 78, 71, 13, 10, 26, 10];
/// Un PNG real mide al menos esto (`images.cjs:100`).
const MIN_BYTES_PNG: usize = 24;

/// El puente de imágenes: dirección base y token del servicio. Implementa [`ProveedorImagen`]; el [`Destino`] no lo usa
/// porque el puente es una sola instancia con una sola cuenta de imágenes y un solo modelo.
pub struct PuenteImagen {
    cliente: ClienteHttp,
    url: String,
    token: String,
}

impl std::fmt::Debug for PuenteImagen {
    /// Muestra la dirección y oculta el token.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PuenteImagen")
            .field("url", &self.url)
            .field("token", &"<oculto>")
            .finish()
    }
}

impl PuenteImagen {
    /// Un puente en `base` (por ejemplo `http://127.0.0.1:8791` o, en Docker, `http://chatgpt:8791`) con el `token` del
    /// servicio. Falla si el token está vacío o la base no es una URL `http://`. Solo `http`: el puente vive en la red
    /// interna (loopback o red de Docker), y `reqwest` 0.12.28 está sin TLS (`Cargo.toml` raíz); la TLS se decide antes de
    /// desplegar, como la de Keycloak. Un `https://` fallaría en ejecución y un host público llevaría el token en claro,
    /// así que se rechaza al armar. El token solo se guarda aquí y solo viaja en la cabecera del pedido.
    pub fn nuevo(cliente: ClienteHttp, base: &str, token: &str) -> Result<Self, ErrorArmado> {
        if token.trim().is_empty() {
            return Err(ErrorArmado::TokenVacio);
        }
        let base = base.trim().trim_end_matches('/');
        if !base.starts_with("http://") || base.contains(char::is_whitespace) {
            return Err(ErrorArmado::DireccionInvalida);
        }
        Ok(Self {
            cliente,
            url: format!("{base}/v1/images/responses"),
            token: token.to_owned(),
        })
    }
}

impl ProveedorImagen for PuenteImagen {
    /// Arma el cuerpo con [`armar_cuerpo`], lo manda por `ClienteHttp::post_json` y traduce la respuesta con
    /// [`leer_respuesta`]. Los fallos de transporte pasan por [`desde_transporte`]; nunca se registra el cuerpo ni el token.
    async fn imagen(
        &self,
        _destino: &Destino,
        pedido: &PedidoImagen,
    ) -> Result<ImagenGenerada, ErrorProveedor> {
        let cuerpo = armar_cuerpo(pedido)?;
        let respuesta = self
            .cliente
            .post_json(&self.url, &[(CABECERA_TOKEN, self.token.as_str())], cuerpo)
            .await
            .map_err(|error| {
                let motivo = desde_transporte(&error);
                tracing::warn!(?motivo, "el puente de imágenes no respondió");
                motivo
            })?;
        leer_respuesta(respuesta.estado, &respuesta.cuerpo).inspect_err(|motivo| {
            tracing::warn!(?motivo, estado = respuesta.estado, "el puente de imágenes falló");
        })
    }
}

/// Arma el JSON del pedido en formato Responses (`images.cjs:46-72`): un mensaje de usuario con el prompt (`input_text`) y
/// cada referencia (`input_image` con data:URL base64), y la única herramienta `image_generation`. Un pedido que el puente
/// rechazaría (prompt vacío o enorme, más de 16 referencias, tamaño fuera de `NNNxNNNN` o imagen que no es png, jpeg,
/// webp ni gif) no sale: es [`ErrorProveedor::Proveedor`]. El tipo de cada imagen se saca de sus bytes, porque el puente
/// los comprueba contra el tipo declarado (`images.cjs:61-68`).
fn armar_cuerpo(pedido: &PedidoImagen) -> Result<Vec<u8>, ErrorProveedor> {
    let prompt = pedido.prompt.trim();
    if prompt.is_empty() || prompt.chars().count() > MAX_PROMPT || pedido.referencias.len() > MAX_REFERENCIAS
    {
        return Err(ErrorProveedor::Proveedor);
    }
    if !(100..=9999).contains(&pedido.ancho) || !(100..=9999).contains(&pedido.alto) {
        return Err(ErrorProveedor::Proveedor);
    }
    let mut partes = vec![json!({"type": "input_text", "text": prompt})];
    for referencia in &pedido.referencias {
        partes.push(json!({"type": "input_image", "image_url": data_url(referencia)?}));
    }
    let cuerpo = json!({
        "input": [{"role": "user", "content": partes}],
        "tools": [{
            "type": "image_generation",
            "model": MODELO_IMAGEN,
            "size": format!("{}x{}", pedido.ancho, pedido.alto),
            "output_format": "png",
        }],
    });
    serde_json::to_vec(&cuerpo).map_err(|_| ErrorProveedor::Proveedor)
}

/// La imagen como `data:image/<tipo>;base64,...`. Solo los tipos que acepta el puente (png, jpeg, webp, gif), decididos
/// por los primeros bytes (`ImageMediaType::sniff`, rig-core `message.rs:1021`).
fn data_url(imagen: &ImagenEntrada) -> Result<String, ErrorProveedor> {
    let tipo = match ImageMediaType::sniff(&imagen.bytes) {
        Some(
            tipo @ (ImageMediaType::PNG | ImageMediaType::JPEG | ImageMediaType::GIF | ImageMediaType::WEBP),
        ) => tipo,
        _ => return Err(ErrorProveedor::Proveedor),
    };
    Ok(format!(
        "data:{};base64,{}",
        tipo.to_mime_type(),
        STANDARD.encode(&imagen.bytes)
    ))
}

/// Cuerpo de error del puente: `{"error":{"code":"..."}}` (`server.cjs:154`).
#[derive(Deserialize)]
struct CuerpoError {
    error: Option<DetalleError>,
}

/// El `code` del error del puente.
#[derive(Deserialize)]
struct DetalleError {
    code: Option<String>,
}

/// Respuesta de éxito del puente: la lista `output` y el `usage` que reporta (`images.cjs:109-113`).
#[derive(Deserialize)]
struct RespuestaPuente {
    #[serde(default)]
    output: Vec<ElementoSalida>,
    usage: Option<serde_json::Value>,
}

/// Un elemento de `output`; el que importa es `image_generation_call` con su `result`.
#[derive(Deserialize)]
struct ElementoSalida {
    #[serde(rename = "type")]
    tipo: String,
    result: Option<String>,
}

/// Traduce lo que respondió el puente. 200 se lee con [`leer_imagen`]; un error se clasifica primero por su `code`
/// (`image_plan_limit` es cupo; `images_reauthorize`, `chatgpt_login_required` e `images_off` piden a una persona
/// reconectar la cuenta) y si no, por el estado (429 cupo; 401 es el token del servicio mal configurado y, como el resto,
/// es del proveedor).
fn leer_respuesta(estado: u16, cuerpo: &[u8]) -> Result<ImagenGenerada, ErrorProveedor> {
    if estado == 200 {
        return leer_imagen(cuerpo);
    }
    let codigo = serde_json::from_slice::<CuerpoError>(cuerpo)
        .ok()
        .and_then(|c| c.error)
        .and_then(|e| e.code);
    match (codigo.as_deref(), estado) {
        (Some("image_plan_limit"), _) | (_, 429) => Err(ErrorProveedor::SinCupo { vuelve_en: None }),
        (Some("images_reauthorize" | "chatgpt_login_required" | "images_off"), _) => {
            Err(ErrorProveedor::SesionVencida)
        }
        _ => Err(ErrorProveedor::Proveedor),
    }
}

/// Saca el PNG de una respuesta 200: el primer `image_generation_call` con `result` en base64 que sea un PNG de verdad
/// (firma y largo mínimo, como lo comprueba el puente). Cualquier otra forma es [`ErrorProveedor::SalidaInvalida`]. Los
/// tokens salen de `usage.input_tokens` y `usage.output_tokens` si vienen como números; el costo va vacío (suscripción).
fn leer_imagen(cuerpo: &[u8]) -> Result<ImagenGenerada, ErrorProveedor> {
    let respuesta: RespuestaPuente =
        serde_json::from_slice(cuerpo).map_err(|_| ErrorProveedor::SalidaInvalida)?;
    let base64 = respuesta
        .output
        .iter()
        .find(|e| e.tipo == "image_generation_call")
        .and_then(|e| e.result.as_deref())
        .ok_or(ErrorProveedor::SalidaInvalida)?;
    let png = STANDARD
        .decode(base64)
        .map_err(|_| ErrorProveedor::SalidaInvalida)?;
    if png.len() < MIN_BYTES_PNG || !png.starts_with(&FIRMA_PNG) {
        return Err(ErrorProveedor::SalidaInvalida);
    }
    let contar = |campo: &str| {
        respuesta
            .usage
            .as_ref()
            .and_then(|u| u.get(campo))
            .and_then(serde_json::Value::as_u64)
            .unwrap_or(0)
    };
    Ok(ImagenGenerada {
        png,
        consumo: Consumo {
            tokens_entrada: contar("input_tokens"),
            tokens_salida: contar("output_tokens"),
            costo_usd: None,
        },
    })
}

/// Un fallo del transporte: pasarse del tiempo es [`ErrorProveedor::Tiempo`]; no llegar al puente, una respuesta
/// demasiado grande o cualquier otro fallo es del proveedor.
fn desde_transporte(error: &ErrorClienteHttp) -> ErrorProveedor {
    match error {
        ErrorClienteHttp::Tiempo => ErrorProveedor::Tiempo,
        _ => ErrorProveedor::Proveedor,
    }
}
