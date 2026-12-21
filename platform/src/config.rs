//! Configuración del servicio, leída una sola vez de las variables de entorno al arrancar.

mod dominios;
pub use dominios::DominiosLocales;
mod meta_local;
mod studios;
use axum::http::HeaderValue;
pub use meta_local::MetaLocal;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::time::Duration;
pub use studios::Studios;

/// Lo que el servicio necesita para arrancar. Los secretos (la URL de la base) nunca se imprimen.
#[derive(Clone)]
pub struct Config {
    pub direccion: SocketAddr,
    pub url_bd: String,
    /// URL del dueño de las tablas, para correr las migraciones al arrancar. Sin ella no se migra.
    pub url_migraciones: Option<String>,
    pub max_conexiones: u32,
    pub tiempo_pedido: Duration,
    /// Cada cuánto el trabajo en segundo plano completa los roles base de las empresas que no los tengan.
    pub intervalo_roles_base: Duration,
    pub keycloak: Keycloak,
    /// Orígenes del navegador que pueden llamar a la API (CORS), por ejemplo el frontend en `http://localhost:3000`.
    /// Vacío: ningún navegador de otro origen puede (se niega por defecto).
    pub origenes_cors: Vec<HeaderValue>,
    pub smtp: Smtp,
    /// El agente de publicaciones (spec 012). Apagado por defecto.
    pub agente: Agente,
    /// El trabajo que vence las ofertas de la lista de espera (spec 020). Encendido por defecto.
    pub ofertas: Ofertas,
    /// Las invitaciones (spec 013, pieza B): la cuenta de servicio de Keycloak y la dirección del frontend.
    pub invitaciones: Invitaciones,
    /// El trabajador que publica lo aprobado (spec 023). En pausa por defecto.
    pub publicar: Publicar,
    /// Campañas y el receptor de registro de las landings (spec 024).
    pub captacion: Captacion,
    /// Los vectores de los documentos de la IA (spec 025).
    pub embeddings: Embeddings,
    /// Studios (spec 041): producciones de video. El trabajador está apagado por defecto.
    pub studios: Studios,
}

/// Lo que configura el receptor de registro y la marca de prueba (spec 024, plan §9 y §13). Todo es opcional:
/// `CRM_CLAVE_MARCA_PRUEBA` (la clave HMAC de la marca de prueba, de al menos 32 caracteres; sin ella cada proceso usa una al
/// azar y las marcas no sirven entre servicios ni tras reiniciar), `CRM_CABECERA_IP` (la cabecera del proxy de donde sale la IP
/// del consentimiento, por ejemplo `x-forwarded-for`; sin ella no se guarda IP), `CRM_REGISTROS_A_LA_VEZ` (5),
/// `CRM_REGISTROS_POR_MINUTO` (120 pedidos: 60 personas, parcial y completo) y `CRM_SALIDA_INTERVALO_MS` (cada cuánto mira la
/// cola de salida el trabajador: 10 000; 0 lo apaga).
#[derive(Clone)]
pub struct Captacion {
    pub dominios: Option<DominiosLocales>,
    pub meta: Option<MetaLocal>,
    /// Diseñador de ensayo en memoria. Solo se admite en la interfaz de bucle local.
    pub generador_local: bool,
    pub render: Option<(String, Duration)>,
    pub clave_prueba: Option<String>,
    pub cabecera_ip: Option<String>,
    pub registros_a_la_vez: u32,
    pub registros_por_minuto: u32,
    pub intervalo_salida: Option<Duration>,
}

impl std::fmt::Debug for Captacion {
    /// Sin la clave.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Captacion")
            .field("generador_local", &self.generador_local)
            .field("clave_prueba", &self.clave_prueba.as_ref().map(|_| "***"))
            .field("cabecera_ip", &self.cabecera_ip)
            .field("registros_a_la_vez", &self.registros_a_la_vez)
            .field("registros_por_minuto", &self.registros_por_minuto)
            .field("intervalo_salida", &self.intervalo_salida)
            .finish()
    }
}

impl Default for Captacion {
    fn default() -> Self {
        Self {
            dominios: None,
            meta: None,
            generador_local: false,
            render: None,
            clave_prueba: None,
            cabecera_ip: None,
            registros_a_la_vez: 5,
            registros_por_minuto: 120,
            intervalo_salida: Some(Duration::from_millis(10_000)),
        }
    }
}

/// El trabajo que vence las ofertas de la lista de espera y ofrece el cupo al siguiente (spec 020, 020-E12). Encendido por
/// defecto (`CRM_OFERTAS_ENCENDIDO`) porque la oferta de 12 horas es una regla del negocio; mira las colas cada `intervalo`
/// (`CRM_OFERTAS_INTERVALO_MS`, 60 000 por defecto, al menos 1).
#[derive(Clone, Copy, Debug)]
pub struct Ofertas {
    pub encendido: bool,
    pub intervalo: Duration,
}

/// El trabajador que publica lo aprobado (spec 023). Solo hay dos modos: `simulado` (el simulador local, sin red) y `pausado`
/// (no sale nada y la cola se conserva). Publicar en Meta o TikTok reales no existe en esta fase: un modo `en_vivo` o cualquier
/// otro no arranca (023-R13, regla «nunca probar en producción»).
#[derive(Debug, Clone)]
pub struct Publicar {
    /// `simulado` o `pausado`.
    pub modo: ModoPublicar,
    /// Descanso entre vueltas; al menos 1 ms.
    pub intervalo: Duration,
    /// Cuántos destinos publica, verifica y mide como máximo por vuelta; al menos 1.
    pub por_vuelta: u16,
    /// Cuánto se reserva un destino tomado; al menos 1 s.
    pub arriendo: Duration,
    /// Intentos en total por destino; al menos 1.
    pub max_intentos: u16,
    /// Cuánto se espera antes de verificar lo incierto.
    pub espera_verificar: Duration,
    /// Tiempo máximo de cada llamada a la red; menor que el arriendo.
    pub tiempo_red: Duration,
    /// Fallos provocados del simulador, en JSON por cuenta (solo para pruebas locales y el E2E). Vacío: ninguno.
    pub fallas_simuladas: String,
}

/// Los dos modos del trabajador de publicar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModoPublicar {
    Simulado,
    Pausado,
}

/// Los vectores de los documentos (spec 025): si corre el trabajador que los calcula, la carpeta con las claves de API de
/// las conexiones (`conexiones_ia.secreto_ref` nombra un archivo de ahí; nunca van a la base), el tiempo máximo de cada
/// llamada y, solo en pruebas locales, la dirección del servidor falso que reemplaza a OpenAI.
#[derive(Debug, Clone)]
pub struct Embeddings {
    /// `CRM_EMBEDDINGS_ENCENDIDO` (`true` por defecto): sin el trabajador, los documentos quedan `procesando`.
    pub encendido: bool,
    /// `CRM_IA_CLAVES`: la carpeta de las claves de API (permisos 0600). Por defecto `./claves-ia`.
    pub dir_claves: PathBuf,
    /// `CRM_EMBEDDINGS_TIEMPO_S`: de 1 a 30 s por llamada (30 s por defecto, Q11).
    pub tiempo: Duration,
    /// `CRM_EMBEDDINGS_URL`: reemplaza a `https://api.openai.com/v1`. Solo para pruebas locales y el E2E: `http` en esta
    /// máquina. Sin ella (lo normal) va a OpenAI.
    pub url: Option<String>,
}

/// Cómo hablar con Keycloak para validar tokens. Las cuatro variables son obligatorias: sin login no se arranca.
#[derive(Clone)]
pub struct Keycloak {
    /// `iss` de los tokens, por ejemplo `http://127.0.0.1:18450/realms/crm`.
    pub emisor: String,
    /// Punto de introspección del realm (RFC 7662).
    pub url_introspeccion: String,
    /// Cliente confidencial del backend en Keycloak.
    pub cliente: String,
    /// Su secreto. Nunca se imprime.
    pub secreto: String,
}

/// Lo que necesitan las invitaciones (spec 013, pieza B). La cuenta de servicio es opcional: sin ella se invita solo a quien entra
/// con Google; con acceso por contraseña, invitar responde 503 y lo dice. El secreto nunca se imprime, tampoco con `{:?}`.
#[derive(Clone, PartialEq, Eq)]
pub struct Invitaciones {
    /// El cliente confidencial de la cuenta de servicio (`crm-invitaciones`); va con su secreto o ninguno de los dos.
    pub cliente: Option<String>,
    /// Su secreto. Nunca se imprime.
    pub secreto: Option<String>,
    /// La dirección del frontend, sin barra final: el enlace del correo es `<url_app>/aceptar-invitacion#token=…`.
    pub url_app: String,
}

/// Dirección del frontend por defecto: la de desarrollo local. Decisión por confirmar con el dueño y el frontend.
const URL_APP_POR_DEFECTO: &str = "http://localhost:3000";

impl Default for Invitaciones {
    /// Sin cuenta de servicio y con la dirección local del frontend.
    fn default() -> Self {
        Self {
            cliente: None,
            secreto: None,
            url_app: URL_APP_POR_DEFECTO.to_owned(),
        }
    }
}

impl std::fmt::Debug for Invitaciones {
    /// Muestra la configuración sin el secreto.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Invitaciones")
            .field("cliente", &self.cliente)
            .field("secreto", &self.secreto.as_ref().map(|_| "***"))
            .field("url_app", &self.url_app)
            .finish()
    }
}

/// Cómo mandar correo (spec 010). Son textos tal como vienen del entorno: los valida el módulo de notificaciones al
/// arrancar (modo, host de loopback en el modo local, credenciales). La clave nunca se imprime, tampoco con `{:?}`.
#[derive(Clone)]
pub struct Smtp {
    /// `local` (Mailpit, sin TLS), `tls-implicito` o `starttls`.
    pub modo: String,
    pub host: String,
    /// Sin valor, el de cada modo (1025, 465 o 587).
    pub puerto: Option<u16>,
    pub usuario: Option<String>,
    /// Nunca se imprime.
    pub clave: Option<String>,
    /// Quién firma los correos, por ejemplo `CRM Renaser <crm@renaser.pe>`.
    pub remitente: String,
}

impl std::fmt::Debug for Smtp {
    /// Muestra la configuración sin usuario ni clave.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Smtp")
            .field("modo", &self.modo)
            .field("host", &self.host)
            .field("puerto", &self.puerto)
            .field("credenciales", &self.usuario.as_ref().map(|_| "***"))
            .field("remitente", &self.remitente)
            .finish()
    }
}

/// El agente de publicaciones (spec 012): el puente de ChatGPT, `render`, dónde se guardan archivos y sesiones, los topes de
/// cada trabajo y cada cuánto mira la cola. Con `encendido = false` (por defecto) el servicio arranca sin el puente ni
/// `render`: los pedidos se aceptan y esperan en la cola. El token del puente nunca se imprime, tampoco con `{:?}`.
#[derive(Clone)]
pub struct Agente {
    /// Si el trabajador toma pedidos de la cola. Apagado, no se necesita ni el puente ni `render`.
    pub encendido: bool,
    /// Dirección del puente de ChatGPT (imágenes): solo `http`, red interna.
    pub puente_url: String,
    /// Token del puente. Obligatorio solo con el agente encendido. Nunca se imprime.
    pub puente_token: Option<String>,
    /// Tiempo máximo de un pedido de imagen al puente.
    pub puente_tiempo: Duration,
    /// Dirección del servicio `render` (plantillas de láminas).
    pub render_url: String,
    /// Tiempo máximo de un pedido a `render`.
    pub render_tiempo: Duration,
    /// Carpeta donde se guardan los bytes de las imágenes (el almacén en disco de `archivos`).
    pub dir_archivos: PathBuf,
    /// Tope de bytes de un archivo guardado; al menos 1.
    pub max_bytes_archivo: u64,
    /// Carpeta con las sesiones de ChatGPT (una subcarpeta por conexión); nunca va a la base.
    pub dir_sesiones: PathBuf,
    /// Tiempo máximo de cada llamada de texto o juicio a la IA.
    pub tiempo_texto: Duration,
    /// Dirección que reemplaza a `chatgpt.com` en las llamadas de texto (`CRM_TEXTO_CHATGPT_URL`). Solo para pruebas locales
    /// y el E2E: debe ser `http` en esta máquina. Sin ella (lo normal) el texto va al backend de ChatGPT que usa Rig.
    pub texto_url: Option<String>,
    /// Topes de un trabajo: llamadas a la IA, imágenes y tiempo total. Pasos y tiempo, al menos 1.
    pub max_pasos: u16,
    pub max_imagenes: u16,
    pub tiempo_trabajo: Duration,
    /// Rango de láminas de un carrusel (mínimo desde 1; el máximo no puede ser menor).
    pub laminas_min: u8,
    pub laminas_max: u8,
    /// Descanso del trabajador cuando la cola quedó sin pedidos; al menos 1 ms.
    pub intervalo: Duration,
    /// Cuántos pedidos toma el trabajador seguidos antes de descansar; al menos 1.
    pub trabajos_por_vuelta: u16,
    /// Cuánto espera un trabajo sin cupo cuando la conexión no dice cuándo se renueva.
    pub espera_sin_cupo: Duration,
}

impl std::fmt::Debug for Agente {
    /// Muestra la configuración sin el token del puente.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Agente")
            .field("encendido", &self.encendido)
            .field("puente_url", &self.puente_url)
            .field("puente_token", &self.puente_token.as_ref().map(|_| "***"))
            .field("render_url", &self.render_url)
            .field("dir_archivos", &self.dir_archivos)
            .field("dir_sesiones", &self.dir_sesiones)
            .field("max_pasos", &self.max_pasos)
            .field("max_imagenes", &self.max_imagenes)
            .field("tiempo_trabajo", &self.tiempo_trabajo)
            .finish_non_exhaustive()
    }
}

/// Una variable de entorno que falta o no se puede leer.
#[derive(Debug, thiserror::Error)]
pub enum ErrorConfig {
    #[error("falta la variable de entorno {0}")]
    Falta(&'static str),
    #[error("la variable {0} no es válida: {1}")]
    Invalida(&'static str, String),
}

/// Dirección por defecto: solo esta máquina. Hasta que el login con Keycloak esté listo, el servicio no se expone.
const DIRECCION_POR_DEFECTO: &str = "127.0.0.1:3700";

/// Valores por defecto del agente de publicaciones: servicios propios en esta máquina, archivos y sesiones en carpetas
/// locales y topes de un trabajo que alcanzan para un carrusel de 10 láminas con un reintento de control de calidad por
/// lámina (1 redacción, 1 fuente, 20 pintadas y 20 revisiones caben en 60 pasos y 24 imágenes).
const PUENTE_URL_POR_DEFECTO: &str = "http://127.0.0.1:8791";
const RENDER_URL_POR_DEFECTO: &str = "http://127.0.0.1:8790";
const DIR_ARCHIVOS_POR_DEFECTO: &str = "datos/archivos";
const DIR_SESIONES_POR_DEFECTO: &str = "datos/sesiones-chatgpt";
const MAX_BYTES_ARCHIVO_POR_DEFECTO: u64 = 20 * 1024 * 1024;
const PUENTE_TIEMPO_S_POR_DEFECTO: u64 = 300;
const RENDER_TIEMPO_S_POR_DEFECTO: u64 = 120;
const TIEMPO_TEXTO_S_POR_DEFECTO: u64 = 120;
const MAX_PASOS_POR_DEFECTO: u16 = 60;
const MAX_IMAGENES_POR_DEFECTO: u16 = 24;
const TIEMPO_TRABAJO_S_POR_DEFECTO: u64 = 1800;
const LAMINAS_MIN_POR_DEFECTO: u8 = 3;
const LAMINAS_MAX_POR_DEFECTO: u8 = 10;
const INTERVALO_AGENTE_MS_POR_DEFECTO: u64 = 5_000;
const TRABAJOS_POR_VUELTA_POR_DEFECTO: u16 = 3;
const ESPERA_SIN_CUPO_S_POR_DEFECTO: u64 = 3600;
/// Cada cuánto mira las colas el trabajo de ofertas: un minuto, poco al lado de una oferta de 12 horas.
const INTERVALO_OFERTAS_MS_POR_DEFECTO: u64 = 60_000;
const MAX_TIEMPO_EMBEDDINGS_S: u64 = 30;
const DIR_CLAVES_POR_DEFECTO: &str = "./claves-ia";
/// Los únicos comienzos que acepta `CRM_TEXTO_CHATGPT_URL`: texto sin TLS, solo hacia esta máquina. Así la variable no
/// puede mandar el token de la sesión de ChatGPT a un servidor ajeno.
/// Hosts de esta máquina que acepta `CRM_TEXTO_CHATGPT_URL`, tal como los deja el parser de URL (el IPv6 entre corchetes).
const TEXTO_URL_SOLO_ESTA_MAQUINA: [&str; 3] = ["127.0.0.1", "localhost", "[::1]"];

impl Config {
    /// Lee la configuración con [`Self::leer`]: `DATABASE_URL`, las cuatro `KEYCLOAK_*` y `CRM_SMTP_MODO`, `CRM_SMTP_HOST`
    /// y `CRM_SMTP_REMITENTE` son obligatorias; `DATABASE_URL_MIGRACIONES`, `CRM_SMTP_PUERTO`, `CRM_SMTP_USUARIO` y
    /// `CRM_SMTP_CLAVE` son opcionales; `CRM_DIRECCION`, `CRM_MAX_CONEXIONES`, `CRM_TIEMPO_PEDIDO_MS` y
    /// `CRM_ROLES_BASE_INTERVALO_MS` (60 000 por defecto, al menos 1) tienen valor por defecto. El agente de publicaciones se
    /// configura con las `CRM_AGENTE_*`, `CRM_PUENTE_CHATGPT_*`, `CRM_RENDER_*`, `CRM_ARCHIVOS_*`, `CRM_SESIONES_CHATGPT_DIR` y,
    /// solo en pruebas locales, `CRM_TEXTO_CHATGPT_URL`
    /// (ver [`Agente`] y [`Self::leer_agente`]); todas tienen valor por defecto salvo el token del puente, obligatorio solo
    /// con el agente encendido. El trabajo de ofertas, con `CRM_OFERTAS_ENCENDIDO` y `CRM_OFERTAS_INTERVALO_MS` (ver [`Ofertas`]).
    pub fn desde_entorno() -> Result<Self, ErrorConfig> {
        Self::leer(|clave| std::env::var(clave).ok())
    }

    /// Arma la configuración con una función que da cada variable; así se prueba sin tocar el entorno real.
    pub fn leer(var: impl Fn(&str) -> Option<String>) -> Result<Self, ErrorConfig> {
        let obligatoria = |clave: &'static str| var(clave).ok_or(ErrorConfig::Falta(clave));
        let url_bd = obligatoria("DATABASE_URL")?;
        let keycloak = Keycloak {
            emisor: obligatoria("KEYCLOAK_EMISOR")?,
            url_introspeccion: obligatoria("KEYCLOAK_INTROSPECCION")?,
            cliente: obligatoria("KEYCLOAK_CLIENTE")?,
            secreto: obligatoria("KEYCLOAK_SECRETO")?,
        };
        let smtp = Smtp {
            modo: obligatoria("CRM_SMTP_MODO")?,
            host: obligatoria("CRM_SMTP_HOST")?,
            puerto: match var("CRM_SMTP_PUERTO") {
                None => None,
                Some(p) => Some(
                    p.parse()
                        .map_err(|_| ErrorConfig::Invalida("CRM_SMTP_PUERTO", p))?,
                ),
            },
            usuario: var("CRM_SMTP_USUARIO"),
            clave: var("CRM_SMTP_CLAVE"),
            remitente: obligatoria("CRM_SMTP_REMITENTE")?,
        };
        let direccion = numero_o(&var, "CRM_DIRECCION", DIRECCION_POR_DEFECTO.to_owned())?;
        let max_conexiones = numero_o(&var, "CRM_MAX_CONEXIONES", 10)?;
        let ms: u64 = numero_o(&var, "CRM_TIEMPO_PEDIDO_MS", 10_000)?;
        let intervalo_ms: u64 = numero_o(&var, "CRM_ROLES_BASE_INTERVALO_MS", 60_000)?;
        if intervalo_ms == 0 {
            return Err(ErrorConfig::Invalida("CRM_ROLES_BASE_INTERVALO_MS", "0".into()));
        }
        let direccion: SocketAddr = direccion
            .parse()
            .map_err(|_| ErrorConfig::Invalida("CRM_DIRECCION", direccion))?;
        let mut captacion = Self::leer_captacion(&var, direccion)?;
        let agente = Self::leer_agente(&var)?;
        if captacion.generador_local {
            // El navegador de páginas puede correr separado del render de publicaciones.
            let paginas = numero_o(&var, "CRM_RENDER_PAGINAS_URL", agente.render_url.clone())?;
            captacion.render = Some((paginas, agente.render_tiempo));
        }
        if captacion.generador_local && !direccion.ip().is_loopback() {
            return Err(ErrorConfig::Invalida(
                "CRM_GENERADOR_LOCAL",
                "requiere una dirección de bucle local".into(),
            ));
        }
        Ok(Self {
            direccion,
            url_bd,
            url_migraciones: var("DATABASE_URL_MIGRACIONES"),
            max_conexiones,
            tiempo_pedido: Duration::from_millis(ms),
            intervalo_roles_base: Duration::from_millis(intervalo_ms),
            keycloak,
            origenes_cors: origenes_cors(var("CRM_ORIGENES_CORS"))?,
            smtp,
            agente,
            ofertas: Self::leer_ofertas(&var)?,
            publicar: Self::leer_publicar(&var)?,
            invitaciones: Self::leer_invitaciones(&var)?,
            captacion,
            embeddings: Self::leer_embeddings(&var)?,
            studios: Studios::leer(&var)?,
        })
    }

    /// Lee [`Captacion`]: la clave de la marca de prueba (al menos 32 caracteres), la cabecera de la IP (un nombre de cabecera
    /// válido) y los topes (mayores que 0); el intervalo de la cola de salida en 0 la apaga.
    fn leer_captacion(
        var: &impl Fn(&str) -> Option<String>,
        direccion: SocketAddr,
    ) -> Result<Captacion, ErrorConfig> {
        let no_vacia = |c: &str| var(c).filter(|v| !v.trim().is_empty());
        let clave_prueba = no_vacia("CRM_CLAVE_MARCA_PRUEBA");
        if clave_prueba.as_ref().is_some_and(|c| c.chars().count() < 32) {
            return Err(ErrorConfig::Invalida(
                "CRM_CLAVE_MARCA_PRUEBA",
                "(de menos de 32 caracteres)".into(),
            ));
        }
        let cabecera_ip = no_vacia("CRM_CABECERA_IP").map(|c| c.trim().to_ascii_lowercase());
        if let Some(c) = &cabecera_ip
            && axum::http::HeaderName::from_bytes(c.as_bytes()).is_err()
        {
            return Err(ErrorConfig::Invalida("CRM_CABECERA_IP", c.clone()));
        }
        let por_defecto = Captacion::default();
        let registros_a_la_vez: u32 =
            numero_o(var, "CRM_REGISTROS_A_LA_VEZ", por_defecto.registros_a_la_vez)?;
        let registros_por_minuto: u32 =
            numero_o(var, "CRM_REGISTROS_POR_MINUTO", por_defecto.registros_por_minuto)?;
        if registros_a_la_vez == 0 || registros_por_minuto == 0 {
            return Err(ErrorConfig::Invalida("CRM_REGISTROS_A_LA_VEZ", "0".into()));
        }
        let intervalo_ms: u64 = numero_o(var, "CRM_SALIDA_INTERVALO_MS", 10_000)?;
        Ok(Captacion {
            dominios: var("CRM_DOMINIOS_LOCALES")
                .map(|v| DominiosLocales::leer(&v, direccion))
                .transpose()?,
            meta: MetaLocal::leer(var, direccion)?,
            render: None,
            generador_local: bandera(var, "CRM_GENERADOR_LOCAL", false)?,
            clave_prueba,
            cabecera_ip,
            registros_a_la_vez,
            registros_por_minuto,
            intervalo_salida: (intervalo_ms > 0).then(|| Duration::from_millis(intervalo_ms)),
        })
    }

    /// Lee las `CRM_EMBEDDINGS_*` y `CRM_IA_CLAVES` (ver [`Embeddings`]), todas con valor por defecto. Aplica el máximo de Q11
    /// y exige una dirección de prueba de esta máquina ([`es_de_esta_maquina`]) para evitar enviar la clave a terceros.
    fn leer_embeddings(var: &impl Fn(&str) -> Option<String>) -> Result<Embeddings, ErrorConfig> {
        let encendido = match var("CRM_EMBEDDINGS_ENCENDIDO").as_deref().map(str::trim) {
            None | Some("") | Some("true" | "1") => true,
            Some("false" | "0") => false,
            Some(otro) => return Err(ErrorConfig::Invalida("CRM_EMBEDDINGS_ENCENDIDO", otro.to_owned())),
        };
        let segundos: u64 = numero_o(var, "CRM_EMBEDDINGS_TIEMPO_S", MAX_TIEMPO_EMBEDDINGS_S)?;
        if !(1..=MAX_TIEMPO_EMBEDDINGS_S).contains(&segundos) {
            return Err(ErrorConfig::Invalida(
                "CRM_EMBEDDINGS_TIEMPO_S",
                format!("debe estar entre 1 y {MAX_TIEMPO_EMBEDDINGS_S} segundos"),
            ));
        }
        let url = var("CRM_EMBEDDINGS_URL").filter(|u| !u.trim().is_empty());
        if let Some(u) = &url
            && !es_de_esta_maquina(u)
        {
            return Err(ErrorConfig::Invalida(
                "CRM_EMBEDDINGS_URL",
                "debe ser http en esta máquina (127.0.0.1, localhost o [::1])".into(),
            ));
        }
        Ok(Embeddings {
            encendido,
            dir_claves: numero_o(var, "CRM_IA_CLAVES", PathBuf::from(DIR_CLAVES_POR_DEFECTO))?,
            tiempo: Duration::from_secs(segundos),
            url,
        })
    }

    /// Lee las invitaciones: `CRM_KEYCLOAK_INVITACIONES_CLIENTE` y `CRM_KEYCLOAK_INVITACIONES_SECRETO` (las dos o ninguna; sin
    /// ellas no hay cuenta de servicio) y `CRM_URL_APP` (`http://` o `https://`, sin ruta; por defecto
    /// `http://localhost:3000`). Una variable en blanco cuenta como ausente.
    fn leer_invitaciones(var: &impl Fn(&str) -> Option<String>) -> Result<Invitaciones, ErrorConfig> {
        let no_vacia = |c: &str| var(c).filter(|v| !v.trim().is_empty());
        let (cliente, secreto) = (
            no_vacia("CRM_KEYCLOAK_INVITACIONES_CLIENTE"),
            no_vacia("CRM_KEYCLOAK_INVITACIONES_SECRETO"),
        );
        match (&cliente, &secreto) {
            (Some(_), None) => return Err(ErrorConfig::Falta("CRM_KEYCLOAK_INVITACIONES_SECRETO")),
            (None, Some(_)) => return Err(ErrorConfig::Falta("CRM_KEYCLOAK_INVITACIONES_CLIENTE")),
            _ => {}
        }
        let url = no_vacia("CRM_URL_APP").unwrap_or_else(|| URL_APP_POR_DEFECTO.to_owned());
        let url = url.trim_end_matches('/').to_owned();
        let invalida = || ErrorConfig::Invalida("CRM_URL_APP", url.clone());
        let resto = url
            .strip_prefix("https://")
            .or_else(|| url.strip_prefix("http://"))
            .ok_or_else(invalida)?;
        if resto.is_empty() || resto.contains(['/', '?', '#']) || resto.chars().any(char::is_whitespace) {
            return Err(invalida());
        }
        Ok(Invitaciones {
            cliente,
            secreto,
            url_app: url,
        })
    }

    /// Lee el bloque del trabajo de ofertas con [`bandera`] y [`numero_o`]: un intervalo de 0 no se acepta.
    fn leer_ofertas(var: &impl Fn(&str) -> Option<String>) -> Result<Ofertas, ErrorConfig> {
        let encendido = bandera(var, "CRM_OFERTAS_ENCENDIDO", true)?;
        let intervalo_ms: u64 = numero_o(var, "CRM_OFERTAS_INTERVALO_MS", INTERVALO_OFERTAS_MS_POR_DEFECTO)?;
        if intervalo_ms == 0 {
            return Err(ErrorConfig::Invalida("CRM_OFERTAS_INTERVALO_MS", "0".into()));
        }
        Ok(Ofertas {
            encendido,
            intervalo: Duration::from_millis(intervalo_ms),
        })
    }

    /// Lee el bloque del agente de publicaciones. Todas las variables son opcionales y traen un valor seguro; el agente
    /// arranca apagado (`CRM_AGENTE_ENCENDIDO`: `true`, `false`, `1` o `0`). Con el agente encendido el token del puente
    /// (`CRM_PUENTE_CHATGPT_TOKEN`) es obligatorio y no puede estar en blanco. Rechaza ceros donde no sirven (pasos, tiempos,
    /// intervalo, trabajos por vuelta, bytes) y un rango de láminas al revés.
    fn leer_agente(var: &impl Fn(&str) -> Option<String>) -> Result<Agente, ErrorConfig> {
        let encendido = bandera(var, "CRM_AGENTE_ENCENDIDO", false)?;
        let puente_token = var("CRM_PUENTE_CHATGPT_TOKEN").filter(|t| !t.trim().is_empty());
        if encendido && puente_token.is_none() {
            return Err(ErrorConfig::Falta("CRM_PUENTE_CHATGPT_TOKEN"));
        }
        let segundos = |clave: &'static str, por_defecto: u64| -> Result<Duration, ErrorConfig> {
            let s: u64 = numero_o(var, clave, por_defecto)?;
            if s == 0 {
                return Err(ErrorConfig::Invalida(clave, "0".into()));
            }
            Ok(Duration::from_secs(s))
        };
        let max_bytes_archivo: u64 = numero_o(var, "CRM_ARCHIVOS_MAX_BYTES", MAX_BYTES_ARCHIVO_POR_DEFECTO)?;
        let max_pasos: u16 = numero_o(var, "CRM_AGENTE_MAX_PASOS", MAX_PASOS_POR_DEFECTO)?;
        let intervalo_ms: u64 = numero_o(var, "CRM_AGENTE_INTERVALO_MS", INTERVALO_AGENTE_MS_POR_DEFECTO)?;
        let trabajos_por_vuelta: u16 = numero_o(
            var,
            "CRM_AGENTE_TRABAJOS_POR_VUELTA",
            TRABAJOS_POR_VUELTA_POR_DEFECTO,
        )?;
        let laminas_min: u8 = numero_o(var, "CRM_AGENTE_LAMINAS_MIN", LAMINAS_MIN_POR_DEFECTO)?;
        let laminas_max: u8 = numero_o(var, "CRM_AGENTE_LAMINAS_MAX", LAMINAS_MAX_POR_DEFECTO)?;
        for (clave, es_cero) in [
            ("CRM_ARCHIVOS_MAX_BYTES", max_bytes_archivo == 0),
            ("CRM_AGENTE_MAX_PASOS", max_pasos == 0),
            ("CRM_AGENTE_INTERVALO_MS", intervalo_ms == 0),
            ("CRM_AGENTE_TRABAJOS_POR_VUELTA", trabajos_por_vuelta == 0),
            ("CRM_AGENTE_LAMINAS_MIN", laminas_min == 0),
        ] {
            if es_cero {
                return Err(ErrorConfig::Invalida(clave, "0".into()));
            }
        }
        if laminas_max < laminas_min {
            return Err(ErrorConfig::Invalida(
                "CRM_AGENTE_LAMINAS_MAX",
                format!("{laminas_max} es menor que el mínimo {laminas_min}"),
            ));
        }
        let tiempo_trabajo = segundos("CRM_AGENTE_TIEMPO_TRABAJO_S", TIEMPO_TRABAJO_S_POR_DEFECTO)?;
        let pasos_de_tiempo = [
            (
                "CRM_PUENTE_CHATGPT_TIEMPO_S",
                segundos("CRM_PUENTE_CHATGPT_TIEMPO_S", PUENTE_TIEMPO_S_POR_DEFECTO)?,
            ),
            (
                "CRM_RENDER_TIEMPO_S",
                segundos("CRM_RENDER_TIEMPO_S", RENDER_TIEMPO_S_POR_DEFECTO)?,
            ),
            (
                "CRM_AGENTE_TIEMPO_TEXTO_S",
                segundos("CRM_AGENTE_TIEMPO_TEXTO_S", TIEMPO_TEXTO_S_POR_DEFECTO)?,
            ),
        ];
        // Un paso no puede durar más que el trabajo entero: el arriendo de la cola se calcula con el tiempo del trabajo y el
        // paso más largo, y un paso mayor que el trabajo no tendría sentido.
        for (clave, tiempo) in pasos_de_tiempo {
            if tiempo > tiempo_trabajo {
                return Err(ErrorConfig::Invalida(
                    clave,
                    format!(
                        "{} s es más que el tiempo máximo de un trabajo (CRM_AGENTE_TIEMPO_TRABAJO_S = {} s)",
                        tiempo.as_secs(),
                        tiempo_trabajo.as_secs()
                    ),
                ));
            }
        }
        let texto_url = var("CRM_TEXTO_CHATGPT_URL").filter(|u| !u.trim().is_empty());
        if let Some(url) = &texto_url
            && !es_de_esta_maquina(url)
        {
            return Err(ErrorConfig::Invalida(
                "CRM_TEXTO_CHATGPT_URL",
                "debe ser http en esta máquina (127.0.0.1, localhost o [::1])".into(),
            ));
        }
        Ok(Agente {
            encendido,
            puente_url: numero_o(var, "CRM_PUENTE_CHATGPT_URL", PUENTE_URL_POR_DEFECTO.to_owned())?,
            puente_token,
            puente_tiempo: segundos("CRM_PUENTE_CHATGPT_TIEMPO_S", PUENTE_TIEMPO_S_POR_DEFECTO)?,
            render_url: numero_o(var, "CRM_RENDER_URL", RENDER_URL_POR_DEFECTO.to_owned())?,
            render_tiempo: segundos("CRM_RENDER_TIEMPO_S", RENDER_TIEMPO_S_POR_DEFECTO)?,
            dir_archivos: numero_o(var, "CRM_ARCHIVOS_DIR", PathBuf::from(DIR_ARCHIVOS_POR_DEFECTO))?,
            max_bytes_archivo,
            dir_sesiones: numero_o(
                var,
                "CRM_SESIONES_CHATGPT_DIR",
                PathBuf::from(DIR_SESIONES_POR_DEFECTO),
            )?,
            tiempo_texto: segundos("CRM_AGENTE_TIEMPO_TEXTO_S", TIEMPO_TEXTO_S_POR_DEFECTO)?,
            texto_url,
            max_pasos,
            max_imagenes: numero_o(var, "CRM_AGENTE_MAX_IMAGENES", MAX_IMAGENES_POR_DEFECTO)?,
            tiempo_trabajo,
            laminas_min,
            laminas_max,
            intervalo: Duration::from_millis(intervalo_ms),
            trabajos_por_vuelta,
            espera_sin_cupo: segundos("CRM_AGENTE_ESPERA_SIN_CUPO_S", ESPERA_SIN_CUPO_S_POR_DEFECTO)?,
        })
    }
}

/// Valores por defecto del trabajador de publicar (spec 023): en pausa hasta que se pida el simulador; una vuelta cada 30 s;
/// arriendo de 2 min y 30 s por llamada a la red; 3 intentos y 5 min antes de verificar (P7-A, como n8n).
const PUBLICAR_INTERVALO_MS_POR_DEFECTO: u64 = 30_000;
const PUBLICAR_POR_VUELTA_POR_DEFECTO: u16 = 5;
const PUBLICAR_ARRIENDO_S_POR_DEFECTO: u64 = 120;
const PUBLICAR_MAX_INTENTOS_POR_DEFECTO: u16 = 3;
const PUBLICAR_ESPERA_VERIFICAR_S_POR_DEFECTO: u64 = 300;
const PUBLICAR_TIEMPO_RED_S_POR_DEFECTO: u64 = 30;

impl Config {
    /// Lee el trabajador de publicar: `CRM_PUBLICAR_MODO` (`simulado` o `pausado`, por defecto `pausado`; cualquier otro, también
    /// `en_vivo`, no arranca), `CRM_PUBLICAR_INTERVALO_MS`, `CRM_PUBLICAR_POR_VUELTA`, `CRM_PUBLICAR_ARRIENDO_S`,
    /// `CRM_PUBLICAR_MAX_INTENTOS`, `CRM_PUBLICAR_ESPERA_VERIFICAR_S`, `CRM_PUBLICAR_TIEMPO_RED_S` y `CRM_PUBLICAR_FALLAS_SIMULADAS`.
    /// Rechaza ceros donde no sirven y un tiempo de red que no quepa en el arriendo.
    fn leer_publicar(var: &impl Fn(&str) -> Option<String>) -> Result<Publicar, ErrorConfig> {
        let modo = match var("CRM_PUBLICAR_MODO").as_deref() {
            None | Some("pausado") => ModoPublicar::Pausado,
            Some("simulado") => ModoPublicar::Simulado,
            Some(otro) => {
                return Err(ErrorConfig::Invalida(
                    "CRM_PUBLICAR_MODO",
                    format!(
                        "«{otro}» no existe: usa simulado o pausado (publicar en Meta o TikTok reales necesita la aprobación del dueño)"
                    ),
                ));
            }
        };
        let intervalo_ms: u64 = numero_o(
            var,
            "CRM_PUBLICAR_INTERVALO_MS",
            PUBLICAR_INTERVALO_MS_POR_DEFECTO,
        )?;
        let por_vuelta: u16 = numero_o(var, "CRM_PUBLICAR_POR_VUELTA", PUBLICAR_POR_VUELTA_POR_DEFECTO)?;
        let arriendo_s: u64 = numero_o(var, "CRM_PUBLICAR_ARRIENDO_S", PUBLICAR_ARRIENDO_S_POR_DEFECTO)?;
        let max_intentos: u16 = numero_o(
            var,
            "CRM_PUBLICAR_MAX_INTENTOS",
            PUBLICAR_MAX_INTENTOS_POR_DEFECTO,
        )?;
        let tiempo_red_s: u64 = numero_o(
            var,
            "CRM_PUBLICAR_TIEMPO_RED_S",
            PUBLICAR_TIEMPO_RED_S_POR_DEFECTO,
        )?;
        for (clave, es_cero) in [
            ("CRM_PUBLICAR_INTERVALO_MS", intervalo_ms == 0),
            ("CRM_PUBLICAR_POR_VUELTA", por_vuelta == 0),
            ("CRM_PUBLICAR_ARRIENDO_S", arriendo_s == 0),
            ("CRM_PUBLICAR_MAX_INTENTOS", max_intentos == 0),
            ("CRM_PUBLICAR_TIEMPO_RED_S", tiempo_red_s == 0),
        ] {
            if es_cero {
                return Err(ErrorConfig::Invalida(clave, "0".into()));
            }
        }
        if tiempo_red_s >= arriendo_s {
            return Err(ErrorConfig::Invalida(
                "CRM_PUBLICAR_TIEMPO_RED_S",
                format!(
                    "{tiempo_red_s} s no cabe en el arriendo de {arriendo_s} s (CRM_PUBLICAR_ARRIENDO_S)"
                ),
            ));
        }
        Ok(Publicar {
            modo,
            intervalo: Duration::from_millis(intervalo_ms),
            por_vuelta,
            arriendo: Duration::from_secs(arriendo_s),
            max_intentos,
            espera_verificar: Duration::from_secs(numero_o(
                var,
                "CRM_PUBLICAR_ESPERA_VERIFICAR_S",
                PUBLICAR_ESPERA_VERIFICAR_S_POR_DEFECTO,
            )?),
            tiempo_red: Duration::from_secs(tiempo_red_s),
            fallas_simuladas: var("CRM_PUBLICAR_FALLAS_SIMULADAS").unwrap_or_default(),
        })
    }
}

/// Lee `CRM_ORIGENES_CORS`, separados por comas. Cada uno tiene que ser `http://` o `https://` y nunca `*`: con login,
/// abrir la API a cualquier origen no es aceptable. Sin la variable, la lista queda vacía.
fn origenes_cors(valor: Option<String>) -> Result<Vec<HeaderValue>, ErrorConfig> {
    let invalido = |o: &str| ErrorConfig::Invalida("CRM_ORIGENES_CORS", o.to_owned());
    valor
        .unwrap_or_default()
        .split(',')
        .map(str::trim)
        .filter(|o| !o.is_empty())
        .map(|o| {
            // Solo «esquema://host[:puerto]», como llega en la cabecera Origin: con ruta, barra o comodín nunca
            // coincidiría, y es mejor que el error de tipeo falle al arrancar.
            let host = o.strip_prefix("https://").or_else(|| o.strip_prefix("http://"));
            let valido = host.is_some_and(|h| !h.is_empty() && !h.contains(['/', '*', '?', '#']));
            if !valido {
                return Err(invalido(o));
            }
            HeaderValue::from_str(o).map_err(|_| invalido(o))
        })
        .collect()
}

/// Lee una variable de sí o no (`true`, `false`, `1` o `0`); si no está, devuelve `por_defecto`. La usan el agente y el
/// trabajo de ofertas para encenderse o apagarse.
fn bandera(
    var: &impl Fn(&str) -> Option<String>,
    clave: &'static str,
    por_defecto: bool,
) -> Result<bool, ErrorConfig> {
    match var(clave).as_deref() {
        None => Ok(por_defecto),
        Some("false" | "0") => Ok(false),
        Some("true" | "1") => Ok(true),
        Some(otro) => Err(ErrorConfig::Invalida(clave, otro.to_owned())),
    }
}

/// Lee `clave` y la convierte con `FromStr`; si no está, devuelve `por_defecto`.
fn numero_o<T: std::str::FromStr>(
    var: &impl Fn(&str) -> Option<String>,
    clave: &'static str,
    por_defecto: T,
) -> Result<T, ErrorConfig> {
    match var(clave) {
        None => Ok(por_defecto),
        Some(v) => v.parse().map_err(|_| ErrorConfig::Invalida(clave, v)),
    }
}

/// Si `url` es http hacia esta máquina: la analiza con el parser de URL (no por prefijo) y exige esquema http, host de
/// [`TEXTO_URL_SOLO_ESTA_MAQUINA`] y nada de usuario ni clave. Así el token de la sesión de ChatGPT no sale a otro
/// servidor. La usan las lecturas de `CRM_TEXTO_CHATGPT_URL` y de `CRM_EMBEDDINGS_URL`.
fn es_de_esta_maquina(url: &str) -> bool {
    reqwest::Url::parse(url).is_ok_and(|u| {
        u.scheme() == "http"
            && u.username().is_empty()
            && u.password().is_none()
            && u.host_str()
                .is_some_and(|h| TEXTO_URL_SOLO_ESTA_MAQUINA.contains(&h))
    })
}

#[cfg(test)]
mod pruebas {
    use super::*;

    /// Las variables obligatorias más `pares`, que pueden pisarlas; un valor vacío quita la variable.
    fn con(pares: &[(&str, &str)]) -> impl Fn(&str) -> Option<String> + use<> {
        let mut vars: std::collections::HashMap<String, String> = [
            ("DATABASE_URL", "postgres://x"),
            ("KEYCLOAK_EMISOR", "http://kc/realms/crm"),
            (
                "KEYCLOAK_INTROSPECCION",
                "http://kc/realms/crm/protocol/openid-connect/token/introspect",
            ),
            ("KEYCLOAK_CLIENTE", "crm-backend"),
            ("KEYCLOAK_SECRETO", "secreto"),
            ("CRM_SMTP_MODO", "local"),
            ("CRM_SMTP_HOST", "127.0.0.1"),
            ("CRM_SMTP_REMITENTE", "CRM Renaser <crm@renaser.pe>"),
        ]
        .iter()
        .map(|(k, v)| ((*k).into(), (*v).into()))
        .collect();
        for (k, v) in pares {
            if v.is_empty() {
                vars.remove(*k);
            } else {
                vars.insert((*k).into(), (*v).into());
            }
        }
        move |k| vars.get(k).cloned()
    }

    /// Solo el generador de ensayo lee el servidor de páginas. El cliente verifica el origen local.
    #[test]
    fn separa_el_navegador_de_paginas_del_render_de_publicaciones() {
        let local = ("CRM_GENERADOR_LOCAL", "true");
        let paginas = ("CRM_RENDER_PAGINAS_URL", "http://127.0.0.1:38936");
        assert!(Config::leer(con(&[paginas])).unwrap().captacion.render.is_none());
        let base = Config::leer(con(&[local])).unwrap();
        assert_eq!(base.captacion.render.unwrap().0, base.agente.render_url);
        let separado = Config::leer(con(&[local, paginas])).unwrap();
        assert_eq!(separado.captacion.render.unwrap().0, paginas.1);
        assert_eq!(separado.agente.render_url, base.agente.render_url);
    }

    /// La configuración general protege tanto al proveedor como a las rutas públicas del ensayo.
    // Aceptación: 032-R4
    // Seguridad: nunca permitir una URL de red, la escucha externa ni un secreto en el diagnóstico.
    #[test]
    fn limita_meta_a_un_puerto_local() {
        let mut vars = vec![
            ("CRM_META_PUERTO_LOCAL", "9000"),
            ("CRM_META_TOKEN_LOCAL", "token-de-prueba"),
            ("CRM_META_FIRMA_LOCAL", "firma-de-prueba"),
            ("CRM_META_VERIFICACION_LOCAL", "reto-de-prueba"),
        ];
        assert!(Config::leer(con(&[])).unwrap().captacion.meta.is_none());
        assert!(Config::leer(con(&vars[..3])).is_err());
        let c = Config::leer(con(&vars)).unwrap().captacion;
        assert!(!format!("{c:?}").contains("-de-prueba"));
        let local = c.meta.unwrap();
        assert_eq!(local.base(), "http://127.0.0.1:9000");
        assert_eq!(local.lectura, Some(Duration::from_secs(1800)));
        vars.push(("CRM_META_LECTURA_S", "-"));
        assert!(
            Config::leer(con(&vars))
                .unwrap()
                .captacion
                .meta
                .unwrap()
                .lectura
                .is_none()
        );
        for par in [
            ("CRM_DIRECCION", "0.0.0.0:3700"),
            ("CRM_META_PUERTO_LOCAL", "0"),
            ("CRM_META_PUERTO_LOCAL", "https://example.test"),
            ("CRM_META_LECTURA_S", "0"),
        ] {
            vars.push(par);
            assert!(Config::leer(con(&vars)).is_err());
            vars.pop();
        }
    }

    #[test]
    fn el_receptor_de_registro_lee_su_clave_su_cabecera_y_sus_topes() {
        let c = Config::leer(con(&[])).unwrap().captacion;
        assert_eq!(
            (c.clave_prueba, c.registros_a_la_vez, c.registros_por_minuto),
            (None, 5, 120)
        );
        let c = Config::leer(con(&[
            ("CRM_CLAVE_MARCA_PRUEBA", &"k".repeat(32)),
            ("CRM_CABECERA_IP", "X-Forwarded-For"),
            ("CRM_SALIDA_INTERVALO_MS", "0"),
        ]))
        .unwrap()
        .captacion;
        assert_eq!(c.cabecera_ip.as_deref(), Some("x-forwarded-for"));
        assert_eq!(c.intervalo_salida, None);
        assert!(!format!("{c:?}").contains("kkkk"), "la clave no se imprime");
        assert!(Config::leer(con(&[("CRM_CLAVE_MARCA_PRUEBA", "corta")])).is_err());
        assert!(Config::leer(con(&[("CRM_CABECERA_IP", "no valida")])).is_err());
        assert!(Config::leer(con(&[("CRM_REGISTROS_POR_MINUTO", "0")])).is_err());
    }

    // Aceptación: 023-R13 — el modo en vivo no existe: no arranca, con un error que lo dice.
    #[test]
    fn publicar_solo_acepta_simulado_o_pausado_y_nace_en_pausa() {
        assert_eq!(
            Config::leer(con(&[])).unwrap().publicar.modo,
            ModoPublicar::Pausado
        );
        let simulado = Config::leer(con(&[("CRM_PUBLICAR_MODO", "simulado")])).unwrap();
        assert_eq!(simulado.publicar.modo, ModoPublicar::Simulado);
        for malo in ["en_vivo", "real", "SIMULADO"] {
            let e = Config::leer(con(&[("CRM_PUBLICAR_MODO", malo)])).err().unwrap();
            assert!(e.to_string().contains("usa simulado o pausado"), "{malo}: {e}");
        }
    }

    #[test]
    fn publicar_rechaza_ceros_y_un_tiempo_de_red_que_no_cabe_en_el_arriendo() {
        for clave in [
            "CRM_PUBLICAR_POR_VUELTA",
            "CRM_PUBLICAR_MAX_INTENTOS",
            "CRM_PUBLICAR_ARRIENDO_S",
        ] {
            assert!(Config::leer(con(&[(clave, "0")])).is_err(), "{clave}");
        }
        let e = Config::leer(con(&[("CRM_PUBLICAR_TIEMPO_RED_S", "120")]))
            .err()
            .unwrap();
        assert!(e.to_string().contains("arriendo"), "{e}");
    }

    // Aceptación: 013-R8
    #[test]
    fn la_cuenta_de_servicio_de_invitaciones_va_completa_o_no_va() {
        let c = Config::leer(con(&[])).unwrap();
        assert_eq!(c.invitaciones, Invitaciones::default());
        let c = Config::leer(con(&[
            ("CRM_KEYCLOAK_INVITACIONES_CLIENTE", "crm-invitaciones"),
            ("CRM_KEYCLOAK_INVITACIONES_SECRETO", "clave-secreta"),
            ("CRM_URL_APP", "https://crm.renaser.pe/"),
        ]))
        .unwrap();
        assert_eq!(c.invitaciones.cliente.as_deref(), Some("crm-invitaciones"));
        assert_eq!(c.invitaciones.url_app, "https://crm.renaser.pe");
        // El secreto nunca se imprime.
        assert!(!format!("{:?}", c.invitaciones).contains("clave-secreta"));
        // El camino que falla: el cliente sin su secreto, o al revés.
        assert!(matches!(
            Config::leer(con(&[("CRM_KEYCLOAK_INVITACIONES_CLIENTE", "x")])),
            Err(ErrorConfig::Falta("CRM_KEYCLOAK_INVITACIONES_SECRETO"))
        ));
        assert!(matches!(
            Config::leer(con(&[("CRM_KEYCLOAK_INVITACIONES_SECRETO", "x")])),
            Err(ErrorConfig::Falta("CRM_KEYCLOAK_INVITACIONES_CLIENTE"))
        ));
    }

    #[test]
    fn la_direccion_del_frontend_tiene_que_ser_http_sin_ruta() {
        for mala in [
            "localhost:3000",
            "ftp://x.pe",
            "http://",
            "http://x.pe/ruta",
            "http://x.pe?a=1",
            "http://x .pe",
        ] {
            assert!(
                matches!(
                    Config::leer(con(&[("CRM_URL_APP", mala)])),
                    Err(ErrorConfig::Invalida("CRM_URL_APP", _))
                ),
                "{mala}"
            );
        }
    }

    #[test]
    fn el_trabajo_de_ofertas_nace_encendido_y_se_apaga_o_ajusta_por_entorno() {
        let por_defecto = Config::leer(con(&[])).unwrap().ofertas;
        assert!(por_defecto.encendido);
        assert_eq!(por_defecto.intervalo, Duration::from_secs(60));
        let ajustado = Config::leer(con(&[
            ("CRM_OFERTAS_ENCENDIDO", "0"),
            ("CRM_OFERTAS_INTERVALO_MS", "500"),
        ]))
        .unwrap()
        .ofertas;
        assert!(!ajustado.encendido);
        assert_eq!(ajustado.intervalo, Duration::from_millis(500));
        for (clave, valor) in [("CRM_OFERTAS_ENCENDIDO", "si"), ("CRM_OFERTAS_INTERVALO_MS", "0")] {
            assert!(matches!(
                Config::leer(con(&[(clave, valor)])),
                Err(ErrorConfig::Invalida(c, _)) if c == clave
            ));
        }
    }

    #[test]
    fn sin_url_de_la_base_no_arranca() {
        assert!(matches!(
            Config::leer(con(&[("DATABASE_URL", "")])),
            Err(ErrorConfig::Falta("DATABASE_URL"))
        ));
    }

    #[test]
    fn sin_keycloak_no_arranca() {
        assert!(matches!(
            Config::leer(con(&[("KEYCLOAK_SECRETO", "")])),
            Err(ErrorConfig::Falta("KEYCLOAK_SECRETO"))
        ));
    }

    #[test]
    fn sin_la_configuracion_de_correo_no_arranca() {
        for faltante in ["CRM_SMTP_MODO", "CRM_SMTP_HOST", "CRM_SMTP_REMITENTE"] {
            assert!(
                matches!(Config::leer(con(&[(faltante, "")])), Err(ErrorConfig::Falta(f)) if f == faltante),
                "{faltante}"
            );
        }
    }

    #[test]
    fn el_correo_trae_sus_valores_y_el_puerto_es_opcional() {
        let c = Config::leer(con(&[])).unwrap();
        assert_eq!(
            (c.smtp.modo.as_str(), c.smtp.puerto, c.smtp.usuario),
            ("local", None, None)
        );
        let c = Config::leer(con(&[("CRM_SMTP_PUERTO", "2525"), ("CRM_SMTP_USUARIO", "crm")])).unwrap();
        assert_eq!(
            (c.smtp.puerto, c.smtp.usuario.as_deref()),
            (Some(2525), Some("crm"))
        );
        let r = Config::leer(con(&[("CRM_SMTP_PUERTO", "no")]));
        assert!(matches!(r, Err(ErrorConfig::Invalida("CRM_SMTP_PUERTO", _))));
    }

    #[test]
    fn la_clave_del_correo_nunca_sale_en_debug() {
        let c = Config::leer(con(&[
            ("CRM_SMTP_USUARIO", "crm"),
            ("CRM_SMTP_CLAVE", "clave-secreta"),
        ]))
        .unwrap();
        let texto = format!("{:?}", c.smtp);
        assert!(
            !texto.contains("clave-secreta") && !texto.contains("\"crm\""),
            "{texto}"
        );
    }

    #[test]
    fn por_defecto_escucha_solo_en_esta_maquina() {
        let c = Config::leer(con(&[])).unwrap();
        assert!(c.direccion.ip().is_loopback());
        assert_eq!(c.max_conexiones, 10);
    }

    // Aceptación: 008-R4 — `CRM_ORIGENES_CORS` rechaza comodines, barras finales y lo que no sea http(s).
    #[test]
    fn los_origenes_cors_se_leen_y_un_comodin_o_algo_raro_se_rechaza() {
        let c = Config::leer(con(&[(
            "CRM_ORIGENES_CORS",
            "http://localhost:3000, http://localhost:3100",
        )]))
        .unwrap();
        assert_eq!(
            c.origenes_cors,
            ["http://localhost:3000", "http://localhost:3100"]
        );
        assert!(Config::leer(con(&[])).unwrap().origenes_cors.is_empty());
        for malo in [
            "*",
            "localhost:3000",
            "http://localhost:3000/",
            "https://*.renaser.pe",
            "http://",
            "http://localhost:3000/ruta",
        ] {
            assert!(
                matches!(
                    Config::leer(con(&[("CRM_ORIGENES_CORS", malo)])),
                    Err(ErrorConfig::Invalida("CRM_ORIGENES_CORS", _))
                ),
                "{malo}"
            );
        }
    }

    #[test]
    fn el_intervalo_de_los_roles_base_es_de_60_s_y_se_puede_cambiar_pero_no_a_cero() {
        assert_eq!(
            Config::leer(con(&[])).unwrap().intervalo_roles_base,
            Duration::from_secs(60)
        );
        let c = Config::leer(con(&[("CRM_ROLES_BASE_INTERVALO_MS", "250")])).unwrap();
        assert_eq!(c.intervalo_roles_base, Duration::from_millis(250));
        let cero = Config::leer(con(&[("CRM_ROLES_BASE_INTERVALO_MS", "0")]));
        assert!(matches!(
            cero,
            Err(ErrorConfig::Invalida("CRM_ROLES_BASE_INTERVALO_MS", _))
        ));
    }

    #[test]
    fn un_numero_mal_escrito_se_rechaza() {
        let r = Config::leer(con(&[("CRM_MAX_CONEXIONES", "diez")]));
        assert!(matches!(r, Err(ErrorConfig::Invalida("CRM_MAX_CONEXIONES", _))));
    }
    #[test]
    fn el_agente_arranca_apagado_y_sin_token_con_valores_por_defecto_seguros() {
        let a = Config::leer(con(&[])).unwrap().agente;
        assert!(!a.encendido);
        assert_eq!(a.puente_token, None);
        assert_eq!(a.puente_url, "http://127.0.0.1:8791");
        assert_eq!(a.render_url, "http://127.0.0.1:8790");
        assert_eq!((a.max_pasos, a.max_imagenes), (60, 24));
        assert_eq!(a.tiempo_trabajo, Duration::from_secs(1800));
        assert_eq!((a.laminas_min, a.laminas_max), (3, 10));
        assert_eq!(a.intervalo, Duration::from_secs(5));
        assert_eq!(a.trabajos_por_vuelta, 3);
        assert_eq!(a.max_bytes_archivo, 20 * 1024 * 1024);
        assert!(a.dir_archivos.is_relative() && a.dir_sesiones.is_relative());
    }

    #[test]
    fn un_paso_no_puede_durar_mas_que_el_trabajo_entero() {
        // El puente por defecto tarda hasta 300 s: un trabajo de 200 s no lo cubre.
        let r = Config::leer(con(&[("CRM_AGENTE_TIEMPO_TRABAJO_S", "200")]));
        assert!(
            matches!(&r, Err(ErrorConfig::Invalida("CRM_PUENTE_CHATGPT_TIEMPO_S", m)) if m.contains("200 s")),
            "{:?}",
            r.err()
        );
        for (clave, valor) in [
            ("CRM_RENDER_TIEMPO_S", "700"),
            ("CRM_AGENTE_TIEMPO_TEXTO_S", "700"),
        ] {
            let r = Config::leer(con(&[("CRM_AGENTE_TIEMPO_TRABAJO_S", "600"), (clave, valor)]));
            assert!(
                matches!(&r, Err(ErrorConfig::Invalida(c, _)) if *c == clave),
                "{clave}"
            );
        }
        let ok = Config::leer(con(&[
            ("CRM_AGENTE_TIEMPO_TRABAJO_S", "300"),
            ("CRM_PUENTE_CHATGPT_TIEMPO_S", "300"),
        ]));
        assert!(ok.is_ok(), "un paso igual al trabajo cabe");
    }

    #[test]
    fn la_direccion_del_texto_no_se_engana_con_usuario_ni_barras() {
        // Hallazgo de la revisión: con prefijos, `http://127.0.0.1:80@evil.com/` pasaba y su host real es evil.com.
        for mala in [
            "http://127.0.0.1:80@evil.com/",
            "http://127.0.0.1@evil.com",
            "http://usuario:clave@127.0.0.1:4000",
            "http://evil.com\\@127.0.0.1",
            "http://127.0.0.1.evil.com",
        ] {
            let r = Config::leer(con(&[("CRM_TEXTO_CHATGPT_URL", mala)]));
            assert!(
                matches!(r, Err(ErrorConfig::Invalida("CRM_TEXTO_CHATGPT_URL", _))),
                "{mala}"
            );
        }
    }

    #[test]
    fn la_direccion_del_texto_solo_acepta_http_en_esta_maquina() {
        assert_eq!(Config::leer(con(&[])).unwrap().agente.texto_url, None);
        for ok in [
            "http://127.0.0.1:4000",
            "http://localhost",
            "http://[::1]:9/x",
            "http://127.0.0.1",
        ] {
            let a = Config::leer(con(&[("CRM_TEXTO_CHATGPT_URL", ok)]))
                .unwrap()
                .agente;
            assert_eq!(a.texto_url.as_deref(), Some(ok));
        }
        for mala in [
            "https://127.0.0.1",
            "http://chatgpt.com",
            "http://127.0.0.1.ejemplo.pe",
            "http://localhost.ejemplo.pe:80",
            "127.0.0.1:4000",
        ] {
            let r = Config::leer(con(&[("CRM_TEXTO_CHATGPT_URL", mala)]));
            assert!(
                matches!(r, Err(ErrorConfig::Invalida("CRM_TEXTO_CHATGPT_URL", _))),
                "{mala}"
            );
        }
    }

    #[test]
    fn el_agente_encendido_exige_el_token_del_puente() {
        for token in ["", "   "] {
            let r = Config::leer(con(&[
                ("CRM_AGENTE_ENCENDIDO", "true"),
                ("CRM_PUENTE_CHATGPT_TOKEN", token),
            ]));
            assert!(
                matches!(r, Err(ErrorConfig::Falta("CRM_PUENTE_CHATGPT_TOKEN"))),
                "{token:?}"
            );
        }
        let a = Config::leer(con(&[
            ("CRM_AGENTE_ENCENDIDO", "1"),
            ("CRM_PUENTE_CHATGPT_TOKEN", "t-secreto"),
        ]))
        .unwrap()
        .agente;
        assert!(a.encendido);
        assert_eq!(a.puente_token.as_deref(), Some("t-secreto"));
    }

    #[test]
    fn el_agente_apagado_no_necesita_token_y_acepta_uno_de_sobra() {
        assert!(Config::leer(con(&[("CRM_AGENTE_ENCENDIDO", "false")])).is_ok());
        let a = Config::leer(con(&[("CRM_PUENTE_CHATGPT_TOKEN", "t")]))
            .unwrap()
            .agente;
        assert!(!a.encendido);
    }

    #[test]
    fn el_interruptor_del_agente_solo_acepta_true_false_1_o_0() {
        for malo in ["si", "TRUE", "encendido", "2"] {
            let r = Config::leer(con(&[("CRM_AGENTE_ENCENDIDO", malo)]));
            assert!(
                matches!(r, Err(ErrorConfig::Invalida("CRM_AGENTE_ENCENDIDO", _))),
                "{malo}"
            );
        }
    }

    #[test]
    fn el_token_del_puente_nunca_sale_en_debug() {
        let a = Config::leer(con(&[
            ("CRM_AGENTE_ENCENDIDO", "true"),
            ("CRM_PUENTE_CHATGPT_TOKEN", "t-secreto-123"),
        ]))
        .unwrap()
        .agente;
        let texto = format!("{a:?}");
        assert!(!texto.contains("t-secreto-123"), "{texto}");
        assert!(texto.contains("***"), "{texto}");
    }

    #[test]
    fn los_topes_y_los_tiempos_del_agente_se_pueden_cambiar_pero_no_a_cero() {
        let a = Config::leer(con(&[
            ("CRM_AGENTE_MAX_PASOS", "10"),
            ("CRM_AGENTE_MAX_IMAGENES", "0"),
            ("CRM_AGENTE_TIEMPO_TRABAJO_S", "600"),
            ("CRM_AGENTE_INTERVALO_MS", "250"),
            ("CRM_PUENTE_CHATGPT_URL", "http://chatgpt:8791"),
            ("CRM_ARCHIVOS_DIR", "/var/crm/archivos"),
        ]))
        .unwrap()
        .agente;
        // Cero imágenes es válido (un post de solo texto); lo demás se cambió.
        assert_eq!((a.max_pasos, a.max_imagenes), (10, 0));
        assert_eq!(a.tiempo_trabajo, Duration::from_secs(600));
        assert_eq!(a.intervalo, Duration::from_millis(250));
        assert_eq!(a.puente_url, "http://chatgpt:8791");
        assert_eq!(a.dir_archivos, PathBuf::from("/var/crm/archivos"));
        for clave in [
            "CRM_AGENTE_MAX_PASOS",
            "CRM_AGENTE_TIEMPO_TRABAJO_S",
            "CRM_AGENTE_TIEMPO_TEXTO_S",
            "CRM_PUENTE_CHATGPT_TIEMPO_S",
            "CRM_RENDER_TIEMPO_S",
            "CRM_AGENTE_ESPERA_SIN_CUPO_S",
            "CRM_AGENTE_INTERVALO_MS",
            "CRM_AGENTE_TRABAJOS_POR_VUELTA",
            "CRM_ARCHIVOS_MAX_BYTES",
            "CRM_AGENTE_LAMINAS_MIN",
        ] {
            let r = Config::leer(con(&[(clave, "0")]));
            assert!(
                matches!(&r, Err(ErrorConfig::Invalida(c, _)) if *c == clave),
                "{clave}: {:?}",
                r.err()
            );
        }
    }

    #[test]
    fn el_rango_de_laminas_al_reves_o_mal_escrito_se_rechaza() {
        let al_reves = Config::leer(con(&[
            ("CRM_AGENTE_LAMINAS_MIN", "5"),
            ("CRM_AGENTE_LAMINAS_MAX", "4"),
        ]));
        assert!(matches!(
            al_reves,
            Err(ErrorConfig::Invalida("CRM_AGENTE_LAMINAS_MAX", _))
        ));
        let texto = Config::leer(con(&[("CRM_AGENTE_MAX_PASOS", "muchos")]));
        assert!(matches!(
            texto,
            Err(ErrorConfig::Invalida("CRM_AGENTE_MAX_PASOS", _))
        ));
        let ok = Config::leer(con(&[
            ("CRM_AGENTE_LAMINAS_MIN", "5"),
            ("CRM_AGENTE_LAMINAS_MAX", "5"),
        ]))
        .unwrap();
        assert_eq!((ok.agente.laminas_min, ok.agente.laminas_max), (5, 5));
    }

    #[test]
    fn el_tiempo_de_embeddings_no_puede_superar_los_treinta_segundos() {
        // Aceptación: 025-R3
        // El tope de Q11 evita que la espera del proveedor sobrepase el arriendo del trabajador (#75).
        let clave = "CRM_EMBEDDINGS_TIEMPO_S";
        for (valor, segundos) in [("1", 1), ("30", 30)] {
            let c = Config::leer(con(&[(clave, valor)])).unwrap();
            assert_eq!(c.embeddings.tiempo, Duration::from_secs(segundos));
        }
        for valor in ["0", "150", "31"] {
            let r = Config::leer(con(&[(clave, valor)]));
            assert!(
                matches!(r, Err(ErrorConfig::Invalida(c, _)) if c == clave),
                "se aceptó {clave}={valor}"
            );
        }
    }

    #[test]
    fn los_vectores_traen_valores_seguros_y_la_direccion_de_prueba_solo_puede_ser_de_esta_maquina() {
        // Seguridad: la clave de API no puede salir a un servidor ajeno por CRM_EMBEDDINGS_URL (spec 025).
        let por_defecto = Config::leer(con(&[])).unwrap().embeddings;
        assert!(por_defecto.encendido);
        assert_eq!(por_defecto.dir_claves, PathBuf::from("./claves-ia"));
        assert_eq!(por_defecto.tiempo, Duration::from_secs(30));
        assert!(por_defecto.url.is_none(), "sin la variable va a OpenAI");
        let local = Config::leer(con(&[
            ("CRM_EMBEDDINGS_URL", "http://127.0.0.1:9100/v1"),
            ("CRM_EMBEDDINGS_ENCENDIDO", "false"),
            ("CRM_IA_CLAVES", "/srv/claves"),
        ]))
        .unwrap()
        .embeddings;
        assert_eq!(local.url.as_deref(), Some("http://127.0.0.1:9100/v1"));
        assert!(!local.encendido);
        assert_eq!(local.dir_claves, PathBuf::from("/srv/claves"));
        for (clave, mala) in [
            ("CRM_EMBEDDINGS_URL", "https://api.otro.com/v1"),
            ("CRM_EMBEDDINGS_URL", "http://10.0.0.5/v1"),
            ("CRM_EMBEDDINGS_ENCENDIDO", "quizas"),
        ] {
            let r = Config::leer(con(&[(clave, mala)]));
            assert!(
                matches!(&r, Err(ErrorConfig::Invalida(c, _)) if *c == clave),
                "{clave}={mala}"
            );
        }
    }
}
