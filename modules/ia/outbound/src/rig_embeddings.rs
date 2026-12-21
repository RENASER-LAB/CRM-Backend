//! Adaptador de embeddings con Rig y la **clave de API** de OpenAI (spec 025, Q1 a Q4). Implementa [`ProveedorEmbeddings`]
//! de `ia-application`. La suscripción de ChatGPT no da embeddings: por eso los vectores van solo con clave (lo exige también
//! el CHECK `ia_rutas_embeddings_con_clave`).
//!
//! Dos piezas: [`ClavesApi`] lee la clave del archivo que nombra `conexiones_ia.secreto_ref`, dentro de una carpeta propia
//! (la del servicio, `CRM_IA_CLAVES`), nunca de la base; y [`RigEmbeddings`] arma el modelo, llama con tiempo máximo y tope
//! de pedidos a la vez, valida cada vector y traduce los errores. Ni la clave ni el texto del proveedor salen en un error ni
//! en una traza.
//!
//! Fuente: rig-core 0.47.2 (`~/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/rig-core-0.47.2`):
//! `OpenAIConfig::new` (`src/providers/openai/wire.rs:633-637`), su campo público `base_url` (`:589`), `client()` sobre el
//! cliente compartido (`src/client/macros.rs:39-45`), `OpenAI::embedding(modelo, ndims)` (`src/client/openai.rs:66-69`), que
//! manda `dimensions` y exige `usage` en la respuesta (`src/providers/openai/wire/modality.rs:198-209`, `:580-604`), y
//! `Model::call(Vec<String>)` (`src/embeddings/embedding.rs:17-25`).

use crate::errores::{ErrorArmado, desde_rig};
use crate::rig_texto::referencia_valida;
use ia_api::Consumo;
use ia_application::{Destino, ErrorProveedor, ProveedorEmbeddings, VectoresCalculados};
use ia_domain::{DIMENSION_EMBEDDING, Embedding};
use rig_core::ProviderError;
use rig_core::providers::openai::OpenAIConfig;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use time::OffsetDateTime;
use tokio::sync::Semaphore;

/// Cuántos bytes puede tener el archivo de una clave: una clave de API real tiene menos de 300.
const MAX_BYTES_CLAVE: usize = 4096;

/// Las claves de API de las conexiones: cada `referencia_secreto` es un archivo bajo `directorio` (con permisos 0600) que
/// solo tiene la clave. No hay claves en la base ni en las variables de cada conexión.
#[derive(Debug, Clone)]
pub struct ClavesApi {
    directorio: PathBuf,
}

impl ClavesApi {
    /// Claves guardadas bajo `directorio`.
    pub fn nuevo(directorio: impl Into<PathBuf>) -> Self {
        Self {
            directorio: directorio.into(),
        }
    }

    /// La clave de `referencia`, sin espacios en los bordes. Una referencia que saldría de la carpeta es un error del
    /// proveedor; un archivo que falta, vacío o demasiado grande es «sesión vencida»: una persona tiene que poner la clave.
    /// Lee con `tokio::fs` para no bloquear el runtime.
    async fn clave(&self, referencia: &str) -> Result<String, ErrorProveedor> {
        if !referencia_valida(referencia) {
            tracing::warn!("referencia de clave de API inválida");
            return Err(ErrorProveedor::Proveedor);
        }
        let ruta = self.directorio.join(referencia);
        let datos = tokio::fs::symlink_metadata(&ruta)
            .await
            .map_err(|_| ErrorProveedor::SesionVencida)?;
        if !datos.is_file() || datos.len() > MAX_BYTES_CLAVE as u64 {
            return Err(ErrorProveedor::SesionVencida);
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            if datos.permissions().mode() & 0o077 != 0 {
                tracing::warn!("la clave de API debe ser privada");
                return Err(ErrorProveedor::SesionVencida);
            }
        }
        let bytes = tokio::fs::read(ruta).await.map_err(|_| {
            tracing::warn!(referencia, "no se pudo leer la clave de API de la conexión");
            ErrorProveedor::SesionVencida
        })?;
        let clave = String::from_utf8(bytes)
            .ok()
            .map(|c| c.trim().to_owned())
            .filter(|c| !c.is_empty() && c.len() <= MAX_BYTES_CLAVE);
        clave.ok_or_else(|| {
            tracing::warn!(
                referencia,
                "el archivo de la clave de API está vacío o no es válido"
            );
            ErrorProveedor::SesionVencida
        })
    }
}

/// El proveedor de embeddings de OpenAI con clave de API: tiempo máximo por llamada y a lo sumo `a_la_vez` pedidos
/// simultáneos (Q11: 2). Lo arma `apps/api` y lo usa el ejecutor de IA (`VectoresDelEjecutor`).
pub struct RigEmbeddings {
    claves: ClavesApi,
    direccion: Option<String>,
    tiempo_maximo: Duration,
    a_la_vez: Arc<Semaphore>,
    ahora: fn() -> OffsetDateTime,
}

impl RigEmbeddings {
    /// Con las claves de `claves`, `tiempo_maximo` por llamada y `a_la_vez` pedidos simultáneos (al menos 1).
    pub fn nuevo(claves: ClavesApi, tiempo_maximo: Duration, a_la_vez: usize) -> Self {
        Self {
            claves,
            direccion: None,
            tiempo_maximo,
            a_la_vez: Arc::new(Semaphore::new(a_la_vez.max(1))),
            ahora: OffsetDateTime::now_utc,
        }
    }

    /// Manda las llamadas a `direccion` (por ejemplo `http://127.0.0.1:9000/v1`, el servidor falso de las pruebas y del
    /// E2E) en vez de a OpenAI. Tiene que ser una URL http o https.
    pub fn con_direccion(mut self, direccion: impl Into<String>) -> Result<Self, ErrorArmado> {
        let direccion = direccion.into();
        if !(direccion.starts_with("http://") || direccion.starts_with("https://")) {
            return Err(ErrorArmado::DireccionInvalida);
        }
        self.direccion = Some(direccion.trim_end_matches('/').to_owned());
        Ok(self)
    }
}

impl ProveedorEmbeddings for RigEmbeddings {
    /// Toma un lugar del semáforo, lee la clave ([`ClavesApi`]), arma el modelo de embeddings de OpenAI con
    /// [`DIMENSION_EMBEDDING`] dimensiones y llama con [`tokio::time::timeout`]. Cada vector pasa por
    /// [`Embedding::desde_f64`]: otra dimensión, un valor no finito o una cantidad distinta de vectores es
    /// [`ErrorProveedor::SalidaInvalida`] (también si Rig ve otro ancho). Los demás errores de Rig se traducen con [`desde_rig`]
    /// (429 sin cupo, 401/403 clave inválida).
    async fn embeber(
        &self,
        destino: &Destino,
        textos: &[String],
    ) -> Result<VectoresCalculados, ErrorProveedor> {
        let _lugar = self
            .a_la_vez
            .acquire()
            .await
            .map_err(|_| ErrorProveedor::Proveedor)?;
        let clave = self.claves.clave(&destino.referencia_secreto).await?;
        let mut config = OpenAIConfig::new(clave);
        if let Some(direccion) = &self.direccion {
            config.base_url.clone_from(direccion);
        }
        let modelo = config
            .client()
            .embedding(destino.modelo.clone(), Some(DIMENSION_EMBEDDING));
        let respuesta = tokio::time::timeout(self.tiempo_maximo, modelo.call(textos.to_vec()))
            .await
            .map_err(|_| {
                tracing::warn!("el proveedor de embeddings no respondió a tiempo");
                ErrorProveedor::Tiempo
            })?
            .map_err(|error| {
                // Otro ancho que el pedido lo detecta Rig (`ProviderError::MismatchedDimensions`, `src/error.rs:311-321`):
                // es una respuesta que no sirve, no una caída del proveedor.
                let motivo = if matches!(error, ProviderError::MismatchedDimensions { .. }) {
                    ErrorProveedor::SalidaInvalida
                } else {
                    desde_rig(&error, (self.ahora)())
                };
                tracing::warn!(?motivo, "el proveedor de embeddings falló");
                motivo
            })?;
        let vectores = respuesta
            .embeddings
            .iter()
            .map(|e| Embedding::desde_f64(&e.vec))
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| {
                tracing::warn!(error = %e, "el proveedor devolvió un vector que no sirve");
                ErrorProveedor::SalidaInvalida
            })?;
        if vectores.len() != textos.len() {
            return Err(ErrorProveedor::SalidaInvalida);
        }
        Ok(VectoresCalculados {
            vectores,
            consumo: Consumo {
                tokens_entrada: respuesta.usage.input_tokens.unwrap_or(0),
                tokens_salida: 0,
                costo_usd: None,
            },
        })
    }
}
