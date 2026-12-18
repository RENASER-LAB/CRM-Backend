//! El simulador local de la red (spec 023, R13 y P9-A): el ÚNICO adaptador de [`PublicarEnRed`], [`VerificarEnRed`] y
//! [`MedirEnRed`] en esta fase. No tiene cuentas, tokens ni salida a la red: todo pasa en memoria. Es determinista: el id y el enlace
//! salen de la clave (el id del destino), así repetir la entrega devuelve lo mismo también tras reiniciar (023-R15). Aplica los
//! límites de cada red como los aplicaría la red (R17) y el tope de 5 borradores de TikTok cada 24 h (P11-A), y admite fallos
//! provocados por cuenta desde la configuración (rechazar, incierta, límite, lenta; «falla N veces y luego sale») para probar
//! toda la máquina de estados. Lo construye `apps/api` solo con el modo `simulado`.

use publicaciones_application::ports::outbound::{
    DestinoId, Hallazgo, MedirEnRed, Metricas, PublicarEnRed, ResultadoPublicacion, SolicitudPublicacion,
    VerificarEnRed,
};
use publicaciones_domain::{LimitesRed, Plataforma, Ubicacion};
use serde::Deserialize;
use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use time::{Date, OffsetDateTime};

/// Cuántas publicaciones recuerda el simulador: al pasar el tope sale la más vieja.
const TOPE_DE_MEMORIA: usize = 10_000;
/// Cuántos borradores admite TikTok por cuenta cada 24 h sin auditoría (n8n, `docs/conectar-meta-tiktok.md:64`).
const BORRADORES_DE_TIKTOK: usize = 5;
/// Cuántos caracteres del texto recuerda cada publicación, para verificar por su comienzo.
const COMIENZO_RECORDADO: usize = 200;
/// El dominio de los enlaces simulados: no existe fuera de esta máquina.
const DOMINIO_SIMULADO: &str = "https://simulado.local";

/// Un fallo provocado para una cuenta (su `id_externo`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(tag = "tipo", rename_all = "snake_case", deny_unknown_fields)]
pub enum Falla {
    /// La red rechaza la publicación.
    Rechazar {
        #[serde(default = "una_vez")]
        veces: u32,
    },
    /// No se sabe si salió; `salio` dice si en verdad quedó publicada (para probar las dos salidas de la verificación).
    Incierta {
        #[serde(default = "una_vez")]
        veces: u32,
        #[serde(default)]
        salio: bool,
    },
    /// La red pide esperar `espera_segundos`.
    Limite {
        #[serde(default = "una_vez")]
        veces: u32,
        espera_segundos: u64,
    },
    /// La red tarda más que el tiempo máximo: queda incierta (y en verdad salió).
    Lenta {
        #[serde(default = "una_vez")]
        veces: u32,
    },
}

/// Por defecto, un fallo ocurre una vez y luego sale.
const fn una_vez() -> u32 {
    1
}

impl Falla {
    /// Indica cuántas entregas deben fallar antes de simular el éxito.
    fn veces(self) -> u32 {
        match self {
            Self::Rechazar { veces }
            | Self::Incierta { veces, .. }
            | Self::Limite { veces, .. }
            | Self::Lenta { veces } => veces,
        }
    }
}

/// Los fallos provocados por cuenta, leídos de JSON: `{"cuenta-1": {"tipo": "rechazar"}, "cuenta-2": {"tipo": "incierta",
/// "salio": true}}`.
pub fn fallas_desde_json(texto: &str) -> Result<HashMap<String, Falla>, String> {
    if texto.trim().is_empty() {
        return Ok(HashMap::new());
    }
    serde_json::from_str(texto).map_err(|e| format!("fallas simuladas mal escritas: {e}"))
}

/// Una publicación que el simulador «publicó».
#[derive(Debug, Clone)]
struct Publicada {
    clave: uuid::Uuid,
    red: Plataforma,
    cuenta: String,
    comienzo: String,
    id_externo: String,
    enlace: String,
    detalle: Option<String>,
    en: OffsetDateTime,
}

/// Lo que recuerda el simulador.
#[derive(Default)]
struct Memoria {
    publicadas: VecDeque<Publicada>,
    fallas_hechas: HashMap<String, u32>,
}

/// El simulador, compartible entre el servicio y el trabajador.
#[derive(Clone)]
pub struct RedSimulada {
    memoria: Arc<Mutex<Memoria>>,
    fallas: Arc<HashMap<String, Falla>>,
    tiempo_maximo: Duration,
}

impl RedSimulada {
    /// Un simulador con esos fallos provocados y ese tiempo máximo por llamada.
    pub fn nueva(fallas: HashMap<String, Falla>, tiempo_maximo: Duration) -> Self {
        Self {
            memoria: Arc::default(),
            fallas: Arc::new(fallas),
            tiempo_maximo,
        }
    }

    /// El id y el enlace de la clave en esa red.
    fn ids(red: Plataforma, clave: uuid::Uuid) -> (String, String) {
        let id = format!("sim-{}-{}", red.como_texto(), clave.simple());
        let enlace = format!("{DOMINIO_SIMULADO}/{}/{id}", red.como_texto());
        (id, enlace)
    }

    /// El fallo que le toca a esta cuenta ahora, si le queda alguno; lo cuenta como hecho.
    fn falla_de(&self, cuenta: &str) -> Option<Falla> {
        let falla = *self.fallas.get(cuenta)?;
        let mut m = self.memoria.lock().ok()?;
        let hechas = m.fallas_hechas.entry(cuenta.to_owned()).or_default();
        if *hechas >= falla.veces() {
            return None;
        }
        *hechas += 1;
        Some(falla)
    }

    /// Lo que la red rechaza por sus límites, como lo haría la red (sin texto que venga de fuera).
    fn rechazo_por_limites(s: &SolicitudPublicacion) -> Option<&'static str> {
        let limites = LimitesRed::de(s.red);
        if s.laminas.is_empty() {
            return Some("La red rechazó la publicación: no trae imágenes.");
        }
        if limites.max_texto.is_some_and(|m| s.texto.chars().count() > m) {
            return Some("La red rechazó la publicación: el texto pasa su límite.");
        }
        if limites.max_titulo.is_some_and(|m| s.titulo.chars().count() > m) {
            return Some("La red rechazó la publicación: el título pasa su límite.");
        }
        if limites.max_laminas.is_some_and(|m| s.laminas.len() > m) {
            return Some("La red rechazó la publicación: trae más imágenes de las que admite.");
        }
        None
    }

    /// El aviso que deja la red: TikTok en modo borrador (P11-A) y las historias, que se completan a mano (n8n).
    fn detalle(s: &SolicitudPublicacion) -> Option<String> {
        if s.red == Plataforma::Tiktok {
            return Some("Enviado a la bandeja de TikTok: falta pulsar «publicar» en la app.".into());
        }
        (s.ubicacion == Ubicacion::Historia).then(|| "Historia: pon el enlace a mano en la app.".into())
    }

    /// Guarda la publicación en la memoria acotada y la devuelve como resultado.
    fn recordar(&self, s: &SolicitudPublicacion) -> ResultadoPublicacion {
        let (id_externo, enlace) = Self::ids(s.red, s.clave_idempotencia.valor());
        let detalle = Self::detalle(s);
        if let Ok(mut m) = self.memoria.lock() {
            if m.publicadas.len() >= TOPE_DE_MEMORIA {
                m.publicadas.pop_front();
            }
            m.publicadas.push_back(Publicada {
                clave: s.clave_idempotencia.valor(),
                red: s.red,
                cuenta: s.cuenta_externa.clone(),
                comienzo: s.texto.chars().take(COMIENZO_RECORDADO).collect(),
                id_externo: id_externo.clone(),
                enlace: enlace.clone(),
                detalle: detalle.clone(),
                en: OffsetDateTime::now_utc(),
            });
        }
        ResultadoPublicacion::Publicada {
            id_externo,
            enlace,
            detalle,
        }
    }

    /// Lo ya publicado con esta clave, si lo hay (repetir la entrega no publica otra vez).
    fn ya_publicada(&self, s: &SolicitudPublicacion) -> Option<ResultadoPublicacion> {
        let m = self.memoria.lock().ok()?;
        m.publicadas
            .iter()
            .find(|p| p.clave == s.clave_idempotencia.valor())
            .map(|p| ResultadoPublicacion::Publicada {
                id_externo: p.id_externo.clone(),
                enlace: p.enlace.clone(),
                detalle: p.detalle.clone(),
            })
    }

    /// Si la cuenta de TikTok ya tiene sus 5 borradores de las últimas 24 h, cuándo vuelve a admitir otro.
    fn tope_de_tiktok(&self, s: &SolicitudPublicacion) -> Option<OffsetDateTime> {
        if s.red != Plataforma::Tiktok {
            return None;
        }
        let m = self.memoria.lock().ok()?;
        let desde = OffsetDateTime::now_utc() - time::Duration::DAY;
        let recientes: Vec<OffsetDateTime> = m
            .publicadas
            .iter()
            .filter(|p| p.red == Plataforma::Tiktok && p.cuenta == s.cuenta_externa && p.en > desde)
            .map(|p| p.en)
            .collect();
        (recientes.len() >= BORRADORES_DE_TIKTOK)
            .then(|| recientes.into_iter().min().map(|t| t + time::Duration::DAY))
            .flatten()
    }

    /// La entrega sin el tiempo máximo: idempotencia, límites, fallos provocados y el tope de TikTok, en ese orden.
    async fn entregar(&self, s: &SolicitudPublicacion) -> ResultadoPublicacion {
        if let Some(ya) = self.ya_publicada(s) {
            return ya;
        }
        if let Some(motivo) = Self::rechazo_por_limites(s) {
            return ResultadoPublicacion::Rechazada {
                motivo: motivo.into(),
            };
        }
        match self.falla_de(&s.cuenta_externa) {
            Some(Falla::Rechazar { .. }) => {
                return ResultadoPublicacion::Rechazada {
                    motivo: "La red rechazó la publicación (falla simulada).".into(),
                };
            }
            Some(Falla::Incierta { salio, .. }) => {
                if salio {
                    self.recordar(s);
                }
                return ResultadoPublicacion::Incierta {
                    motivo: "La red no confirmó si salió (falla simulada).".into(),
                };
            }
            Some(Falla::Limite { espera_segundos, .. }) => {
                return ResultadoPublicacion::LimiteDeRed {
                    vuelve_en: OffsetDateTime::now_utc()
                        + time::Duration::seconds(i64::try_from(espera_segundos).unwrap_or(i64::MAX)),
                };
            }
            Some(Falla::Lenta { .. }) => {
                self.recordar(s);
                tokio::time::sleep(self.tiempo_maximo.saturating_mul(2)).await;
            }
            None => {}
        }
        if let Some(vuelve_en) = self.tope_de_tiktok(s) {
            return ResultadoPublicacion::LimiteDeRed { vuelve_en };
        }
        self.recordar(s)
    }
}

impl PublicarEnRed for RedSimulada {
    /// Entrega con tiempo máximo: si tarda de más, el resultado es incierto (no se sabe si salió).
    async fn publicar(&self, s: &SolicitudPublicacion) -> ResultadoPublicacion {
        match tokio::time::timeout(self.tiempo_maximo, self.entregar(s)).await {
            Ok(r) => r,
            Err(_) => ResultadoPublicacion::Incierta {
                motivo: "La red tardó más que el tiempo máximo.".into(),
            },
        }
    }
}

impl VerificarEnRed for RedSimulada {
    /// Exige la clave de la entrega además de la red, cuenta y texto para no confirmar otro destino.
    async fn buscar_reciente(
        &self,
        destino: DestinoId,
        red: Plataforma,
        cuenta: &str,
        comienzo: &str,
    ) -> Option<Hallazgo> {
        let m = self.memoria.lock().ok()?;
        m.publicadas
            .iter()
            .rev()
            .find(|p| {
                p.clave == destino.valor()
                    && p.red == red
                    && p.cuenta == cuenta
                    && p.comienzo.starts_with(comienzo)
            })
            .map(|p| Hallazgo {
                id_externo: p.id_externo.clone(),
                enlace: p.enlace.clone(),
            })
    }
}

/// Un número determinista de `texto` (FNV-1a de 64 bits): las mismas entradas dan las mismas cifras en cada corrida.
fn huella(texto: &str) -> u64 {
    texto.bytes().fold(0xcbf2_9ce4_8422_2325, |h, b| {
        (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
    })
}

impl MedirEnRed for RedSimulada {
    /// Cifras deterministas y no negativas de un id del simulador en ese día; un id que no es del simulador no tiene cifras.
    async fn medir(&self, _: Plataforma, _: &str, id_externo: &str, dia: Date) -> Option<Metricas> {
        if !id_externo.starts_with("sim-") {
            return None;
        }
        let h = huella(&format!("{id_externo}|{dia}"));
        let parte = |desde: u32, modulo: u64| u32::try_from((h >> desde) % modulo).unwrap_or(0);
        let alcance = parte(0, 5_000);
        Some(Metricas {
            alcance,
            visualizaciones: alcance + parte(13, 3_000),
            interacciones: parte(26, 400),
            clics: parte(39, 100),
        })
    }
}
