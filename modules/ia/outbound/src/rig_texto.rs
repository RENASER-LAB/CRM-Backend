//! Adaptador de texto y visión con Rig sobre la suscripción de ChatGPT (`rig_core::providers::chatgpt`). Implementa
//! [`ProveedorTexto`] de `ia-application`.
//!
//! Dos piezas: [`SesionesChatgpt`] resuelve el modelo de una conexión (lee la sesión guardada en disco, la refresca si
//! hace falta y conecta con ella) y [`RigTexto`] arma el pedido, llama con tiempo máximo y traduce el resultado y los
//! errores. [`ConectarModelo`] es la costura entre las dos: las pruebas ponen un modelo doble de Rig en su lugar.
//!
//! Fuente: rig-core 0.47.2 (`~/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/rig-core-0.47.2`), citada en cada
//! función. Hallazgo que cambia el contrato: el dialecto `chatgpt` es Codex y **no envía** `output_schema`, `temperature`
//! ni `max_tokens` (`src/providers/openai/responses_api/mod.rs:603-621`; `wire.rs:195-197`). Por eso el JSON se pide
//! «por prompt» y se valida aquí, como hace `rig-agent` en modo `Prompted` (`rig-agent-0.47.2/src/run/prepare.rs:189-195`).

use crate::errores::{ErrorArmado, desde_autenticacion, desde_rig};
use ia_api::{Consumo, ImagenEntrada, PedidoTexto, RespuestaTexto};
use ia_application::{Destino, ErrorProveedor, ProveedorTexto};
use rig_core::catalog::{Catalog, Transport};
use rig_core::completion::CompletionRequest;
use rig_core::driver::DynModel;
use rig_core::http_client::DynHttpClient;
use rig_core::json_utils::to_canonical_string;
use rig_core::message::{ImageMediaType, Message, MimeType, UserContent};
use rig_core::operation::Completion;
use rig_core::providers::auth::{DeviceCodeHandler, FileTokenStore};
use rig_core::providers::chatgpt::auth::{AuthSource, Authenticator};
use rig_core::providers::registry::ConnectOptions;
use rig_core::structured_output::{
    AUGMENTATION_SEPARATOR, json_in_text, prompted_augmentation, validate_text,
};
use std::collections::HashMap;
use std::future::Future;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::Duration;
use time::OffsetDateTime;

/// Cómo se obtiene el modelo de Rig para un destino. En producción es [`SesionesChatgpt`]; en pruebas, un modelo doble.
/// Lo usa [`RigTexto`].
pub trait ConectarModelo: Send + Sync {
    /// El modelo de completado listo para llamar, o por qué no se pudo conectar (sesión vencida, referencia inválida).
    fn conectar(
        &self,
        destino: &Destino,
    ) -> impl Future<Output = Result<DynModel<Completion>, ErrorProveedor>> + Send;
}

/// Las sesiones de ChatGPT de las conexiones: cada `referencia_secreto` es una carpeta bajo `directorio` donde Rig guarda
/// `chatgpt.json` (`FileTokenStore::path`, `src/providers/auth/store.rs:176`). No hay inicio de sesión aquí: si la carpeta
/// no tiene una sesión que sirva, la llamada falla con [`ErrorProveedor::SesionVencida`] y una persona la reconecta
/// (ejemplo `conectar_chatgpt`).
pub struct SesionesChatgpt {
    directorio: PathBuf,
    http: DynHttpClient,
    direccion: Option<String>,
    autenticadores: Mutex<HashMap<String, Authenticator>>,
}

impl SesionesChatgpt {
    /// Sesiones guardadas bajo `directorio`, con el cliente HTTP compartido de Rig (`Transport::shared`,
    /// `src/catalog/connector.rs:143-153`). Falla si esta compilación de Rig no trae cliente HTTP.
    pub fn nuevo(directorio: impl Into<PathBuf>) -> Result<Self, ErrorArmado> {
        let http = Transport::default().shared().ok_or(ErrorArmado::SinClienteHttp)?;
        Ok(Self {
            directorio: directorio.into(),
            http,
            direccion: None,
            autenticadores: Mutex::new(HashMap::new()),
        })
    }

    /// Manda las llamadas a `direccion` en vez de a `chatgpt.com` (una pasarela propia o, en pruebas, un servidor falso
    /// en `127.0.0.1`). Es `ConnectOptions::base_url` (`src/providers/registry.rs:1007`).
    #[must_use]
    pub fn con_direccion(mut self, direccion: impl Into<String>) -> Self {
        self.direccion = Some(direccion.into());
        self
    }

    /// El autenticador de la conexión `referencia`, creado la primera vez y compartido después (sus copias comparten el
    /// candado de refresco, `src/providers/chatgpt/auth/mod.rs:84-87`). `allow_device_flow = false`: nunca abre un inicio
    /// de sesión interactivo en el servicio. Rechaza referencias que salgan de `directorio`.
    fn autenticador(&self, referencia: &str) -> Result<Authenticator, ErrorProveedor> {
        if !referencia_valida(referencia) {
            return Err(ErrorProveedor::Proveedor);
        }
        let mut mapa = match self.autenticadores.lock() {
            Ok(mapa) => mapa,
            Err(envenenado) => envenenado.into_inner(),
        };
        let autenticador = mapa.entry(referencia.to_owned()).or_insert_with(|| {
            Authenticator::new(
                AuthSource::OAuth,
                FileTokenStore::new(self.directorio.join(referencia)),
                DeviceCodeHandler::default(),
                false,
            )
        });
        Ok(autenticador.clone())
    }
}

/// Una referencia de secreto es un nombre simple: letras, números, `-`, `_` y `.`, sin ser `.` ni `..`. Así no se escapa
/// de la carpeta de sesiones. También la usa [`crate::rig_embeddings::ClavesApi`] con la carpeta de claves.
pub(crate) fn referencia_valida(referencia: &str) -> bool {
    !referencia.is_empty()
        && referencia != "."
        && referencia != ".."
        && referencia
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
}

impl ConectarModelo for SesionesChatgpt {
    /// Pide el token con `Authenticator::auth_context` (`chatgpt/auth/native.rs:137-189`: lo lee del disco, lo refresca si
    /// venció) y conecta el modelo `chatgpt/<modelo>` del catálogo con `Catalog::connect_with` y `ConnectOptions`
    /// (`registry.rs:1099-1150`). Sin sesión, sesión rota o refresco rechazado: sesión vencida.
    async fn conectar(&self, destino: &Destino) -> Result<DynModel<Completion>, ErrorProveedor> {
        let autenticador = self.autenticador(&destino.referencia_secreto)?;
        let contexto = autenticador.auth_context(&self.http).await.map_err(|error| {
            let motivo = desde_autenticacion(&error);
            tracing::warn!(?motivo, "no hay una sesión de ChatGPT que sirva");
            motivo
        })?;
        let mut opciones = ConnectOptions::new()
            .api_key(contexto.api_key.clone())
            .http(self.http.clone());
        if let Some(cuenta) = &contexto.account_id {
            opciones = opciones.account_id(cuenta);
        }
        if let Some(direccion) = self.direccion.as_ref().or(contexto.api_base.as_ref()) {
            opciones = opciones.base_url(direccion);
        }
        let referencia = format!("chatgpt/{}", destino.modelo);
        Catalog::builtin()
            .connect_with(referencia.as_str(), opciones)
            .map_err(|_| {
                tracing::warn!("Rig no pudo conectar el modelo de ChatGPT");
                ErrorProveedor::Proveedor
            })
    }
}

/// El proveedor de texto: arma el pedido de Rig, llama con tiempo máximo y devuelve texto (validado si hay esquema) y
/// consumo. Implementa [`ProveedorTexto`]; la conexión la da [`ConectarModelo`].
pub struct RigTexto<C> {
    conexion: C,
    tiempo_maximo: Duration,
    ahora: fn() -> OffsetDateTime,
}

impl<C: ConectarModelo> RigTexto<C> {
    /// Un proveedor sobre `conexion` que corta cada llamada a los `tiempo_maximo` (ARCH: todo pedido tiene tiempo máximo).
    pub fn nuevo(conexion: C, tiempo_maximo: Duration) -> Self {
        Self {
            conexion,
            tiempo_maximo,
            ahora: OffsetDateTime::now_utc,
        }
    }

    /// Cambia el reloj con el que se calcula la hora de vuelta de un cupo agotado. Solo para pruebas.
    #[must_use]
    pub fn con_reloj(mut self, ahora: fn() -> OffsetDateTime) -> Self {
        self.ahora = ahora;
        self
    }
}

impl<C: ConectarModelo> ProveedorTexto for RigTexto<C> {
    /// Arma el pedido con [`armar_pedido`], conecta el modelo del `destino` (puede refrescar el token por red) y llama con
    /// `DynModel::call` (`driver/dyn_model.rs:152`), las dos cosas **bajo el mismo tiempo máximo total**: el cliente
    /// compartido de Rig no trae tiempo propio (`rig-reqwest-0.47.2/src/lib.rs:132-137`). Lee la respuesta con
    /// [`leer_respuesta`]. Un fallo de Rig se clasifica con [`desde_rig`]; solo se registra su clase, nunca su texto.
    async fn texto(&self, destino: &Destino, pedido: &PedidoTexto) -> Result<RespuestaTexto, ErrorProveedor> {
        let (peticion, esquema) = armar_pedido(pedido)?;
        let conectar_y_llamar = async {
            let modelo = self.conexion.conectar(destino).await?;
            modelo.call(peticion).await.map_err(|error| {
                let motivo = desde_rig(&error, (self.ahora)());
                tracing::warn!(?motivo, estado = ?error.provider_response_status(), "la llamada de texto falló");
                motivo
            })
        };
        let respuesta = tokio::time::timeout(self.tiempo_maximo, conectar_y_llamar)
            .await
            .map_err(|_| ErrorProveedor::Tiempo)??;
        if respuesta.error.is_some() {
            tracing::warn!("el modelo reportó un fallo en su respuesta");
            return Err(ErrorProveedor::Proveedor);
        }
        let consumo = Consumo {
            tokens_entrada: respuesta.usage.input_tokens.unwrap_or(0),
            tokens_salida: respuesta.usage.output_tokens.unwrap_or(0),
            costo_usd: None,
        };
        let texto = leer_respuesta(&respuesta.text(), esquema.as_ref())?;
        Ok(RespuestaTexto { texto, consumo })
    }
}

/// Arma el `CompletionRequest` de Rig: `instrucciones` como `preamble` (`request.rs:1581`), con la orden de responder solo
/// JSON según el esquema si lo hay (`structured_output::prompted_augmentation`, `structured_output.rs:33`), y `entrada` más
/// las imágenes como un solo mensaje de usuario (`UserContent::text` e `image_raw`, `message.rs:1304` y `1262`; Rig las
/// pasa a base64). Devuelve también el esquema ya leído para validar la salida. Una imagen de tipo desconocido o un
/// esquema que no es JSON es un pedido mal armado, no un fallo del modelo: [`ErrorProveedor::Proveedor`].
fn armar_pedido(
    pedido: &PedidoTexto,
) -> Result<(CompletionRequest, Option<serde_json::Value>), ErrorProveedor> {
    let esquema = match &pedido.esquema_json {
        Some(texto) => {
            Some(serde_json::from_str::<serde_json::Value>(texto).map_err(|_| ErrorProveedor::Proveedor)?)
        }
        None => None,
    };
    let mut contenido = vec![UserContent::text(pedido.entrada.clone())];
    for imagen in &pedido.imagenes {
        contenido.push(contenido_de_imagen(imagen)?);
    }
    let instrucciones = match &esquema {
        Some(esquema) => format!(
            "{}{AUGMENTATION_SEPARATOR}{}",
            pedido.instrucciones,
            prompted_augmentation(&to_canonical_string(esquema))
        ),
        None => pedido.instrucciones.clone(),
    };
    let peticion = CompletionRequest::new(Message::from(contenido)).preamble(instrucciones);
    Ok((peticion, esquema))
}

/// Una imagen de entrada como contenido de usuario de Rig. El tipo sale del MIME declarado (`MimeType::from_mime_type`,
/// `message.rs:1393-1396`) y, si no sirve, de los primeros bytes (`ImageMediaType::sniff`, `message.rs:1021`).
fn contenido_de_imagen(imagen: &ImagenEntrada) -> Result<UserContent, ErrorProveedor> {
    let tipo = ImageMediaType::from_mime_type(&imagen.tipo_mime)
        .or_else(|| ImageMediaType::sniff(&imagen.bytes))
        .ok_or(ErrorProveedor::Proveedor)?;
    Ok(UserContent::image_raw(imagen.bytes.clone(), Some(tipo), None))
}

/// Lo que se entrega del texto del modelo. Sin esquema, el texto tal cual (vacío es salida inválida). Con esquema, debe
/// traer un JSON que lo cumpla (`structured_output::validate_text`, `structured_output.rs:112`, que acepta JSON envuelto
/// en prosa o en una cerca de código); se devuelve ese JSON en una línea, sin el envoltorio.
fn leer_respuesta(texto: &str, esquema: Option<&serde_json::Value>) -> Result<String, ErrorProveedor> {
    let limpio = texto.trim();
    if limpio.is_empty() {
        return Err(ErrorProveedor::SalidaInvalida);
    }
    let Some(esquema) = esquema else {
        return Ok(limpio.to_owned());
    };
    validate_text(Some(esquema), limpio).map_err(|_| ErrorProveedor::SalidaInvalida)?;
    let valor = json_in_text::<serde_json::Value>(limpio).map_err(|_| ErrorProveedor::SalidaInvalida)?;
    serde_json::to_string(&valor).map_err(|_| ErrorProveedor::SalidaInvalida)
}
