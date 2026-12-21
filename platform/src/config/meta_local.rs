//! B3 únicamente permite un puerto en la máquina de ensayo. Ninguna URL proviene de una campaña.
use super::ErrorConfig;
use std::{net::SocketAddr, num::NonZeroU16, time::Duration};

/// Credenciales efímeras del simulador. Sin Debug para no imprimir valores de la configuración.
#[derive(Clone)]
pub struct MetaLocal {
    puerto: NonZeroU16,
    pub token: String,
    pub firma: Vec<u8>,
    pub verificacion: String,
    pub lectura: Option<Duration>,
}

impl MetaLocal {
    /// Fija el origen de Graph en el bucle local para los tres adaptadores de salida.
    pub fn base(&self) -> String {
        format!("http://127.0.0.1:{}", self.puerto)
    }

    /// Los adaptadores validan el mismo origen local aun cuando reciben una configuración de prueba inyectada.
    pub fn origen(base: &str) -> Option<SocketAddr> {
        base.strip_prefix("http://")?
            .parse::<SocketAddr>()
            .ok()
            .filter(|d| d.ip().is_loopback() && d.port() != 0)
    }

    /// Lee B3 solo si se solicitó un simulador. Rechaza exponerlo por las interfaces de la red.
    pub(super) fn leer(
        var: &impl Fn(&str) -> Option<String>,
        direccion: SocketAddr,
    ) -> Result<Option<Self>, ErrorConfig> {
        const PUERTO: &str = "CRM_META_PUERTO_LOCAL";
        let Some(dato) = var(PUERTO) else { return Ok(None) };
        if !direccion.ip().is_loopback() {
            return Err(ErrorConfig::Invalida(
                PUERTO,
                "requiere una API en bucle local".into(),
            ));
        }
        let puerto = dato
            .parse()
            .map_err(|_| ErrorConfig::Invalida(PUERTO, "se requiere un puerto válido".into()))?;
        let secreto = |nombre: &'static str| {
            var(nombre)
                .filter(|v| !v.is_empty() && v.bytes().all(|b| b.is_ascii_graphic()))
                .ok_or(ErrorConfig::Falta(nombre))
        };
        let lectura = match var("CRM_META_LECTURA_S").as_deref() {
            Some("-") => None,
            None => Some(Duration::from_secs(1800)),
            Some(valor) => {
                let segundos = valor
                    .parse::<u64>()
                    .ok()
                    .filter(|v| *v > 0 && *v <= 86400)
                    .ok_or_else(|| {
                        ErrorConfig::Invalida("CRM_META_LECTURA_S", "use segundos de 1 a 86400 o -".into())
                    })?;
                Some(Duration::from_secs(segundos))
            }
        };
        Ok(Some(Self {
            puerto,
            lectura,
            token: secreto("CRM_META_TOKEN_LOCAL")?,
            verificacion: secreto("CRM_META_VERIFICACION_LOCAL")?,
            firma: secreto("CRM_META_FIRMA_LOCAL")?.into_bytes(),
        }))
    }
}
