//! Adaptador HTTP del servicio `render` (Node, aparte): implementa [`Render`] con `POST /render` (plantillas de láminas, 1080x1350)
//! y `POST /cards` (flyer 4:5 y 9:16). Usa el [`ClienteHttp`] de `plataforma` (tiempo máximo, tope de pedidos a la vez y de
//! bytes), sin duplicarlo. Un 503 (servicio ocupado) se reintenta con límite y espera creciente; un 504 o el tiempo máximo
//! es [`ErrorRender::Tiempo`]; un 400 es [`ErrorRender::Invalido`] y no se reintenta. El servicio no lleva token. El cuerpo
//! lo arma `pedido.rs` y la respuesta la lee `respuesta.rs`.

mod pedido;
mod respuesta;

use plataforma::cliente_http::{ClienteHttp, ErrorClienteHttp, RespuestaHttp};
use publicaciones_application::ports::outbound::{
    ErrorRender, PedidoFlyer, PedidoLaminas, Render, ResultadoRender,
};
use serde_json::Value;
use std::time::Duration;

/// Cuántas veces se reintenta un 503 y cuánto se espera entre intentos (la espera crece: espera, 2×espera…).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReintentoRender {
    /// Intentos en total (el primero cuenta); mínimo 1.
    pub intentos: u32,
    pub espera: Duration,
}

/// El cliente de `render`: dirección base del servicio, el cliente HTTP con sus topes y la política de reintento.
#[derive(Clone)]
pub struct RenderHttp {
    cliente: ClienteHttp,
    base: String,
    reintento: ReintentoRender,
}

impl RenderHttp {
    /// Arma el adaptador con la dirección base (por ejemplo `http://127.0.0.1:8790`, sin la ruta) que da la configuración.
    pub fn nuevo(cliente: ClienteHttp, base: &str, reintento: ReintentoRender) -> Self {
        Self {
            cliente,
            base: base.trim_end_matches('/').to_owned(),
            reintento: ReintentoRender {
                intentos: reintento.intentos.max(1),
                ..reintento
            },
        }
    }

    /// Manda `cuerpo` a `ruta` y devuelve el cuerpo de la respuesta 200. Reintenta el 503 hasta el tope; traduce el resto de
    /// los códigos y los fallos de transporte a [`ErrorRender`].
    async fn pedir(&self, ruta: &str, cuerpo: &Value) -> Result<Vec<u8>, ErrorRender> {
        let url = format!("{}{ruta}", self.base);
        let bytes = cuerpo.to_string().into_bytes();
        for intento in 1..=self.reintento.intentos {
            let r = self
                .cliente
                .post_json(&url, &[], bytes.clone())
                .await
                .map_err(traducir)?;
            match r.estado {
                200 => return Ok(r.cuerpo),
                503 if intento < self.reintento.intentos => {
                    tokio::time::sleep(self.reintento.espera * intento).await;
                }
                _ => return Err(traducir_estado(&r)),
            }
        }
        Err(ErrorRender::Ocupado)
    }
}

/// Traduce un fallo de transporte: el tiempo máximo es [`ErrorRender::Tiempo`], una respuesta demasiado grande rompe el
/// contrato y lo demás es que el servicio no está.
fn traducir(error: ErrorClienteHttp) -> ErrorRender {
    match error {
        ErrorClienteHttp::Tiempo => ErrorRender::Tiempo,
        ErrorClienteHttp::MuyGrande => ErrorRender::RespuestaInvalida,
        _ => ErrorRender::NoDisponible,
    }
}

/// Traduce un código que no es 200: 503 ocupado, 504 tiempo, 400 o 413 pedido inválido, otros 5xx no disponible y el
/// resto una respuesta fuera del contrato.
fn traducir_estado(r: &RespuestaHttp) -> ErrorRender {
    match r.estado {
        503 => ErrorRender::Ocupado,
        504 => ErrorRender::Tiempo,
        400 | 413 => ErrorRender::Invalido(respuesta::motivos_de_rechazo(&r.cuerpo)),
        500..=599 => ErrorRender::NoDisponible,
        _ => ErrorRender::RespuestaInvalida,
    }
}

impl Render for RenderHttp {
    /// Arma el cuerpo con [`pedido::cuerpo_laminas`], lo manda a `/render` y lee las láminas con
    /// [`respuesta::leer_plantillas`].
    async fn laminas(&self, pedido: &PedidoLaminas) -> Result<ResultadoRender, ErrorRender> {
        let cuerpo = pedido::cuerpo_laminas(pedido)?;
        let respuesta = self.pedir("/render", &cuerpo).await?;
        respuesta::leer_plantillas(&respuesta, pedido.laminas.len())
    }

    /// Arma el cuerpo con [`pedido::cuerpo_flyer`], lo manda a `/cards` y lee las láminas con [`respuesta::leer_flyer`].
    async fn flyer(&self, pedido: &PedidoFlyer) -> Result<ResultadoRender, ErrorRender> {
        let cuerpo = pedido::cuerpo_flyer(pedido)?;
        let respuesta = self.pedir("/cards", &cuerpo).await?;
        respuesta::leer_flyer(&respuesta, pedido.laminas.len())
    }
}
