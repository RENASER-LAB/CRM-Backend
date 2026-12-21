//! Contrato de navegador de ensayo 033/036. El servicio devuelve medidas, nunca una aprobación.
pub(super) mod html;
pub mod paridad;
mod registro;
mod ronda;
pub(super) use ronda::Ensayo;
mod ficha;
mod referencias;

use generador_application::Error;
use plataforma::cliente_http::{ClienteHttp, ErrorClienteHttp, TopesHttp};
use serde_json::{Value, json};
use std::{collections::BTreeMap, net::SocketAddr, time::Duration};
use uuid::Uuid;

pub(crate) type Sitio = BTreeMap<String, Vec<u8>>;
pub(crate) const SIN_MEDIDAS: Error = Error::Dato("revision", "El navegador no pudo comprobar esta versión.");
const MAX_JSON: usize = 64 * 1024 * 1024;
const VISTAS: [(u32, u32); 2] = [(390, 844), (1440, 900)];

#[derive(Clone)]
pub struct Render {
    http: ClienteHttp,
    raiz: String,
}

/// Cada llamada pide ambas dimensiones. La correlación se comprueba antes de procesar un solo control.
fn vistas() -> Value {
    Value::Array(
        VISTAS
            .map(|(ancho, alto)| json!({"ancho":ancho,"alto":alto}))
            .into(),
    )
}

impl Render {
    /// Solo admite el origen local configurado. La referencia nunca decide adónde se conecta el cliente.
    pub fn nuevo(url: &str, tiempo: Duration) -> Result<Self, ErrorClienteHttp> {
        let origen = url
            .strip_prefix("http://")
            .and_then(|v| v.parse::<SocketAddr>().ok())
            .filter(|s| s.ip().is_loopback() && s.port() != 0 && !tiempo.is_zero())
            .ok_or(ErrorClienteHttp::Construir)?;
        Ok(Self {
            raiz: format!("http://{origen}"),
            http: ClienteHttp::local(TopesHttp {
                a_la_vez: 1,
                tiempo,
                max_bytes: MAX_JSON,
            })?,
        })
    }

    /// Sella cada pedido con una ronda única, limita el tamaño y descarta evidencias de otros intentos.
    async fn pedir(&self, operacion: &'static str, mut datos: Value) -> Result<Value, Error> {
        let ronda = Uuid::now_v7().to_string();
        datos["ronda"] = json!(ronda);
        datos["vistas"] = vistas();
        let cuerpo = serde_json::to_vec(&datos).map_err(|_| SIN_MEDIDAS)?;
        if cuerpo.len() > MAX_JSON {
            return Err(SIN_MEDIDAS);
        }
        let respuesta = self
            .http
            .post_json(&format!("{}/pagina/{operacion}", self.raiz), &[], cuerpo)
            .await
            .map_err(|_| SIN_MEDIDAS)?;
        if respuesta.estado != 200 {
            return Err(SIN_MEDIDAS);
        }
        tokio::task::spawn_blocking(move || validar(&ronda, &datos, &respuesta.cuerpo))
            .await
            .map_err(|_| SIN_MEDIDAS)?
    }

    /// Las referencias provienen del catálogo autorizado. No se aceptan URL, rutas o credenciales.
    pub async fn capturar(&self, referencia: &str) -> Result<Value, Error> {
        if !generador_domain::revision::clave_valida(referencia) {
            return Err(SIN_MEDIDAS);
        }
        self.pedir("capturar", json!({"referencia":referencia})).await
    }

    /// El sitio no contiene las fuentes de diseño. Los binarios se transportan en hexadecimal.
    pub async fn sondear(
        &self,
        base: &str,
        sitio: &Sitio,
        casos: &[Value],
        ahora: &str,
    ) -> Result<Value, Error> {
        let mut archivos = Vec::new();
        for (ruta, bytes) in sitio {
            if ruta
                .split('/')
                .any(|s| s.is_empty() || s.starts_with('.') || s.starts_with('_'))
                || !ruta
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'/' | b'-' | b'_' | b'.'))
            {
                return Err(SIN_MEDIDAS);
            }
            archivos.push(if ruta.ends_with(".html") {
                json!({"ruta":ruta,"texto":std::str::from_utf8(bytes).map_err(|_|SIN_MEDIDAS)?})
            } else {
                json!({"ruta":ruta,"hex":hex::encode(bytes)})
            });
        }
        self.pedir(
            "sondear",
            json!({"base":base,"archivos":archivos,"casos":casos,"ahora":ahora}),
        )
        .await
    }
}

/// Comprueba identidad y cardinalidad de casos, vistas y capturas antes de devolver la evidencia.
fn validar(ronda: &str, pedido: &Value, cuerpo: &[u8]) -> Result<Value, Error> {
    let mut r: Value = serde_json::from_slice(cuerpo).map_err(|_| SIN_MEDIDAS)?;
    let vistas = r["vistas"].as_array().ok_or(SIN_MEDIDAS)?;
    let casos = r["casos"].as_array().ok_or(SIN_MEDIDAS)?;
    let esperados = pedido["casos"].as_array().map(Vec::as_slice).unwrap_or_default();
    if r["ronda"] != ronda
        || vistas.len() != 2
        || casos.len() != esperados.len()
        || esperados
            .iter()
            .any(|p| casos.iter().filter(|c| c["id"] == p["id"]).count() != 1)
    {
        return Err(SIN_MEDIDAS);
    }
    let vistas = r["vistas"].as_array_mut().ok_or(SIN_MEDIDAS)?;
    for (ancho, alto) in VISTAS {
        let v = vistas
            .iter_mut()
            .find(|v| v["ancho"] == ancho && v["alto"] == alto)
            .ok_or(SIN_MEDIDAS)?;
        let png = hex::decode(v["png_hex"].as_str().ok_or(SIN_MEDIDAS)?).map_err(|_| SIN_MEDIDAS)?;
        let imagen = paridad::leer(&png, ancho, alto).ok_or(SIN_MEDIDAS)?;
        // Se calcula del PNG, incluso si el servicio incluye su propia afirmación de visibilidad.
        v["contenido_visible"] = json!(ronda::contenido_visible(&imagen));
        v["ficha"] = ficha::limpiar(&v["ficha"]).ok_or(SIN_MEDIDAS)?;
        let medidas = v["medidas"].as_array().ok_or(SIN_MEDIDAS)?;
        for medida in medidas {
            let tramos = medida["tramos_png_hex"].as_array().ok_or(SIN_MEDIDAS)?;
            for (n, tramo) in tramos.iter().enumerate() {
                let png = hex::decode(tramo.as_str().ok_or(SIN_MEDIDAS)?).map_err(|_| SIN_MEDIDAS)?;
                let altura = if n + 1 == tramos.len() {
                    paridad::alto_tramo(&png, ancho, alto).ok_or(SIN_MEDIDAS)?
                } else {
                    alto
                };
                paridad::leer(&png, ancho, altura).ok_or(SIN_MEDIDAS)?;
            }
        }
        if !medidas.iter().any(|m| m["pagina"] == "landing") {
            return Err(SIN_MEDIDAS);
        }
    }
    Ok(r)
}

#[cfg(test)]
mod pruebas {
    use super::*;
    /// La raíz viene del entorno y una respuesta tardía no puede validar la nueva propuesta.
    #[test]
    fn sin_servicio_ajeno_ni_captura_invalida() {
        // Seguridad: solo la dirección local y nunca una redirección indicada por el pedido.
        for url in [
            "http://10.1.2.3:9",
            "http://localhost:9",
            "http://127.0.0.1:9/ruta",
            "http://127.0.0.1:9@otro",
        ] {
            assert!(Render::nuevo(url, Duration::from_secs(1)).is_err());
        }
        let mut r = json!({"ronda":"r1","vistas":vistas(),"casos":[]});
        assert!(validar("r2", &Value::Null, r.to_string().as_bytes()).is_err());
        r["vistas"][0]["png_hex"] = json!("89");
        assert!(validar("r1", &Value::Null, r.to_string().as_bytes()).is_err());
    }
}
