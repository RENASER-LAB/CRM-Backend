//! Cliente HTTP de salida que comparten los módulos para hablar con servicios propios (el puente `chatgpt` y `render`):
//! tiempo máximo por pedido, tope de pedidos a la vez (semáforo, ARCH-07), tope de bytes de la respuesta, sin
//! redirecciones y errores tipados que no llevan datos sensibles (ni la dirección ni las cabeceras).

use std::sync::Arc;
use std::time::Duration;
use thiserror::Error;
use tokio::sync::Semaphore;

/// Lo que puede salir mal al pedir. Ninguna variante guarda la dirección ni las cabeceras: pueden llevar un token.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum ErrorClienteHttp {
    /// No se pudo armar el cliente (configuración inválida).
    #[error("no se pudo crear el cliente HTTP")]
    Construir,
    /// El pedido (espera de turno incluida) pasó el tiempo máximo.
    #[error("el servicio no respondió a tiempo")]
    Tiempo,
    /// No hubo conexión con el servicio.
    #[error("no se pudo conectar con el servicio")]
    Conexion,
    /// La respuesta pasó el tope de bytes.
    #[error("la respuesta del servicio es demasiado grande")]
    MuyGrande,
    /// Cualquier otro fallo de transporte.
    #[error("falló el pedido al servicio")]
    Transporte,
}

/// Respuesta cruda: el código y el cuerpo. Quien llama decide qué significa cada código (429, 503…).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RespuestaHttp {
    pub estado: u16,
    pub cuerpo: Vec<u8>,
}

/// Topes del cliente. Cada servicio arma los suyos desde `config::Config`.
#[derive(Debug, Clone, Copy)]
pub struct TopesHttp {
    pub a_la_vez: usize,
    pub tiempo: Duration,
    pub max_bytes: usize,
}

/// Cliente con sus topes. Se clona barato (comparte el pool y el semáforo); se usa con [`ClienteHttp::post_json`].
#[derive(Clone)]
pub struct ClienteHttp {
    cliente: reqwest::Client,
    turnos: Arc<Semaphore>,
    topes: TopesHttp,
}

impl ClienteHttp {
    /// Crea el cliente sin redirecciones y con el tiempo máximo de `topes`. Un tope de 0 pedidos a la vez se sube a 1.
    pub fn nuevo(topes: TopesHttp) -> Result<Self, ErrorClienteHttp> {
        Self::con_cliente(topes, reqwest::Client::builder())
    }

    /// El proveedor de B3 corre en la máquina. No se envían sus credenciales a un proxy del entorno.
    pub fn local(topes: TopesHttp) -> Result<Self, ErrorClienteHttp> {
        Self::con_cliente(
            topes,
            reqwest::Client::builder()
                .no_proxy()
                .connect_timeout(Duration::from_secs(3)),
        )
    }

    /// Aplica los límites de petición y lectura que comparten el cliente habitual y el simulador.
    fn con_cliente(topes: TopesHttp, constructor: reqwest::ClientBuilder) -> Result<Self, ErrorClienteHttp> {
        let cliente = constructor
            .redirect(reqwest::redirect::Policy::none())
            .timeout(topes.tiempo)
            .build()
            .map_err(|_| ErrorClienteHttp::Construir)?;
        Ok(Self {
            cliente,
            turnos: Arc::new(Semaphore::new(topes.a_la_vez.max(1))),
            topes,
        })
    }

    /// Envía `cuerpo` (JSON ya serializado) por POST con las cabeceras dadas. Espera turno en el semáforo y todo el
    /// pedido, espera incluida, queda bajo el tiempo máximo. Lee la respuesta por partes y corta al pasar el tope.
    pub async fn post_json(
        &self,
        url: &str,
        cabeceras: &[(&'static str, &str)],
        cuerpo: Vec<u8>,
    ) -> Result<RespuestaHttp, ErrorClienteHttp> {
        tokio::time::timeout(self.topes.tiempo, self.pedir(url, cabeceras, Some(cuerpo)))
            .await
            .map_err(|_| ErrorClienteHttp::Tiempo)?
    }

    /// Lee la respuesta para el adaptador de Meta con los mismos límites de espera y bytes que POST.
    pub async fn get_json(
        &self,
        url: &str,
        cabeceras: &[(&'static str, &str)],
    ) -> Result<RespuestaHttp, ErrorClienteHttp> {
        tokio::time::timeout(self.topes.tiempo, self.pedir(url, cabeceras, None))
            .await
            .map_err(|_| ErrorClienteHttp::Tiempo)?
    }

    /// Conserva el turno hasta terminar la lectura. La ausencia de cuerpo distingue GET de POST vacío.
    async fn pedir(
        &self,
        url: &str,
        cabeceras: &[(&'static str, &str)],
        cuerpo: Option<Vec<u8>>,
    ) -> Result<RespuestaHttp, ErrorClienteHttp> {
        let _turno = self
            .turnos
            .acquire()
            .await
            .map_err(|_| ErrorClienteHttp::Transporte)?;
        let mut pedido = match cuerpo {
            Some(bytes) => self
                .cliente
                .post(url)
                .header("content-type", "application/json")
                .body(bytes),
            None => self.cliente.get(url),
        };
        for (nombre, valor) in cabeceras {
            pedido = pedido.header(*nombre, *valor);
        }
        let mut respuesta = pedido.send().await.map_err(traducir)?;
        let estado = respuesta.status().as_u16();
        if respuesta
            .content_length()
            .is_some_and(|n| n > self.topes.max_bytes as u64)
        {
            return Err(ErrorClienteHttp::MuyGrande);
        }
        let mut leido = Vec::new();
        while let Some(parte) = respuesta.chunk().await.map_err(traducir)? {
            if leido.len() + parte.len() > self.topes.max_bytes {
                return Err(ErrorClienteHttp::MuyGrande);
            }
            leido.extend_from_slice(&parte);
        }
        Ok(RespuestaHttp {
            estado,
            cuerpo: leido,
        })
    }
}

/// Traduce el error de reqwest a [`ErrorClienteHttp`] sin copiar su texto (puede incluir la dirección).
fn traducir(error: reqwest::Error) -> ErrorClienteHttp {
    if error.is_timeout() {
        ErrorClienteHttp::Tiempo
    } else if error.is_connect() {
        ErrorClienteHttp::Conexion
    } else {
        ErrorClienteHttp::Transporte
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use axum::{Router, routing::post};
    use tokio::net::TcpListener;

    /// Levanta un servidor local con una sola ruta `/` y devuelve su dirección.
    async fn servidor(rutas: Router) -> Result<String, std::io::Error> {
        let escucha = TcpListener::bind("127.0.0.1:0").await?;
        let direccion = escucha.local_addr()?;
        tokio::spawn(async move { axum::serve(escucha, rutas).await });
        Ok(format!("http://{direccion}/"))
    }

    fn topes(tiempo_ms: u64, max_bytes: usize) -> TopesHttp {
        TopesHttp {
            a_la_vez: 1,
            tiempo: Duration::from_millis(tiempo_ms),
            max_bytes,
        }
    }

    /// El GET del simulador conserva la cabecera sin seguir una redirección ni leer de más.
    #[tokio::test]
    async fn lectura_del_simulador() -> Result<(), Box<dyn std::error::Error>> {
        let rutas = Router::new().route(
            "/",
            axum::routing::get(|h: axum::http::HeaderMap| async move {
                if h.get("authorization").is_some_and(|v| v == "Bearer prueba") {
                    "ok"
                } else {
                    "sin permiso"
                }
            }),
        );
        let url = servidor(rutas).await?;
        let cliente = ClienteHttp::local(topes(2000, 2))?;
        let r = cliente
            .get_json(&url, &[("authorization", "Bearer prueba")])
            .await?;
        assert_eq!(r.cuerpo, b"ok");
        assert_eq!(
            cliente.get_json(&url, &[]).await,
            Err(ErrorClienteHttp::MuyGrande)
        );
        let redirige = || async { axum::response::Redirect::temporary("http://127.0.0.1:9/") };
        let url = servidor(Router::new().route("/", axum::routing::get(redirige))).await?;
        assert_eq!(cliente.get_json(&url, &[]).await?.estado, 307);
        Ok(())
    }

    #[tokio::test]
    async fn devuelve_estado_y_cuerpo() -> Result<(), Box<dyn std::error::Error>> {
        let url = servidor(Router::new().route(
            "/",
            post(|| async { (axum::http::StatusCode::TOO_MANY_REQUESTS, "lleno") }),
        ))
        .await?;
        let r = ClienteHttp::nuevo(topes(2000, 1024))?
            .post_json(&url, &[("x-renaser-token", "t")], b"{}".to_vec())
            .await?;
        assert_eq!(
            r,
            RespuestaHttp {
                estado: 429,
                cuerpo: b"lleno".to_vec()
            }
        );
        Ok(())
    }

    #[tokio::test]
    async fn corta_por_tiempo() -> Result<(), Box<dyn std::error::Error>> {
        let lento = || async {
            tokio::time::sleep(Duration::from_millis(500)).await;
            "tarde"
        };
        let url = servidor(Router::new().route("/", post(lento))).await?;
        let r = ClienteHttp::nuevo(topes(100, 1024))?
            .post_json(&url, &[], Vec::new())
            .await;
        assert_eq!(r, Err(ErrorClienteHttp::Tiempo));
        Ok(())
    }

    #[tokio::test]
    async fn corta_si_la_respuesta_es_grande() -> Result<(), Box<dyn std::error::Error>> {
        let url = servidor(Router::new().route("/", post(|| async { "x".repeat(64) }))).await?;
        let r = ClienteHttp::nuevo(topes(2000, 16))?
            .post_json(&url, &[], Vec::new())
            .await;
        assert_eq!(r, Err(ErrorClienteHttp::MuyGrande));
        Ok(())
    }

    #[tokio::test]
    async fn sin_servicio_es_error_de_conexion() -> Result<(), Box<dyn std::error::Error>> {
        let escucha = TcpListener::bind("127.0.0.1:0").await?;
        let url = format!("http://{}/", escucha.local_addr()?);
        drop(escucha);
        let r = ClienteHttp::nuevo(topes(2000, 16))?
            .post_json(&url, &[], Vec::new())
            .await;
        assert_eq!(r, Err(ErrorClienteHttp::Conexion));
        Ok(())
    }

    #[tokio::test]
    async fn no_sigue_redirecciones() -> Result<(), Box<dyn std::error::Error>> {
        let redirige = || async { axum::response::Redirect::temporary("http://127.0.0.1:9/") };
        let url = servidor(Router::new().route("/", post(redirige))).await?;
        let r = ClienteHttp::nuevo(topes(2000, 1024))?
            .post_json(&url, &[], Vec::new())
            .await?;
        assert_eq!(r.estado, 307);
        Ok(())
    }
}
