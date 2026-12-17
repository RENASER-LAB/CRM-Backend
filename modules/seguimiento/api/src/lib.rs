//! Lo único del módulo de seguimiento que otros módulos pueden usar: Chats anota en la línea de tiempo de una oportunidad lo
//! que el bot le dijo a la persona (la interacción del bot no cuenta como atención, 018-R11) y Captación entrega a quien se
//! registró en una landing o en un formulario de Meta ([`RegistrarDesdeLanding`], spec 027). Ninguna operación recibe un actor:
//! quien llama ya decidió el permiso, igual que `BuscarOCrearContacto` de contactos.

use kernel::{
    CampanaId, CoberturaConsentimiento, ContactoId, EmpresaId, ErrorAlmacen, LeadId, MarcaId, OportunidadId,
    PreguntaId,
};
use std::future::Future;
use std::net::IpAddr;
use uuid::Uuid;

/// Por qué no se pudo anotar lo que hizo el bot.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ErrorInteraccionDelBot {
    /// El texto está vacío, es de más de 2 000 caracteres o trae caracteres de control: reintentar no lo arregla.
    #[error("el texto no sirve")]
    TextoInvalido,
    /// La oportunidad no existe en esa empresa (una de otra empresa tampoco existe aquí).
    #[error("la oportunidad no existe")]
    NoExiste,
    #[error("la empresa no existe")]
    EmpresaNoExiste,
    /// Una empresa suspendida no admite cambios.
    #[error("la empresa está suspendida")]
    EmpresaSuspendida,
    /// La base no respondió: se puede reintentar.
    #[error(transparent)]
    Almacen(#[from] ErrorAlmacen),
}

/// Comandos que otros módulos pueden pedirle a seguimiento. La implementa el servicio de comandos de seguimiento y la conecta
/// `apps/api`.
pub trait RegistrarInteraccionDelBot: Send + Sync {
    /// Suma a la línea de tiempo de la oportunidad una interacción del bot con ese texto. No marca `atendido_en`. Deja su
    /// fila de auditoría (autor: el sistema).
    fn registrar_interaccion_del_bot(
        &self,
        empresa: EmpresaId,
        oportunidad: OportunidadId,
        texto: &str,
    ) -> impl Future<Output = Result<(), ErrorInteraccionDelBot>> + Send;
}

/// Por dónde llegó el lead. Es el `origen` de la tabla `leads`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ViaLead {
    /// Llenó una landing (el receptor único de captación).
    Landing,
    /// Llenó un formulario instantáneo de Meta (Lead Ads).
    FormularioMeta,
}

/// Lo que la persona aceptó al registrarse: la versión y el texto que vio, desde qué IP y si lo aceptó. Su `Debug` no imprime el
/// texto ni la IP.
#[derive(Clone, PartialEq, Eq)]
pub struct ConsentimientoLanding {
    /// La versión del texto (de 1 a 40 caracteres).
    pub version: String,
    /// El texto completo que aceptó (de 1 a 2 000 caracteres).
    pub texto: String,
    pub ip: Option<IpAddr>,
    /// Sin `true` no hay registro: [`ErrorRegistro::SinConsentimiento`].
    pub otorgado: bool,
    /// Lo que cubre el texto de esa landing (decisión del dueño, 2026-12-16): cada cobertura (finalidad y canal) se guarda como una
    /// fila del historial de contactos, todas con la misma versión, texto e IP y en la misma transacción. No puede estar vacía
    /// ([`ErrorRegistro::DatoInvalido`] con `cubre`) y las repetidas se guardan una sola vez. Los tipos son de `kernel`, los mismos
    /// de contactos.
    pub cubre: Vec<CoberturaConsentimiento>,
}

impl std::fmt::Debug for ConsentimientoLanding {
    /// Solo la versión, si aceptó y lo que cubre; nunca el texto ni la IP.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ConsentimientoLanding")
            .field("version", &self.version)
            .field("otorgado", &self.otorgado)
            .field("cubre", &self.cubre)
            .finish_non_exhaustive()
    }
}

/// De qué publicidad llegó. Todo es opcional y de 1 a 300 caracteres si viene. Su `Debug` no imprime los identificadores de clic ni
/// de navegador, que señalan a una persona.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct OrigenLanding {
    pub utm_source: Option<String>,
    pub utm_medium: Option<String>,
    pub utm_campaign: Option<String>,
    pub utm_content: Option<String>,
    pub utm_term: Option<String>,
    pub ctwa_clid: Option<String>,
    pub fbclid: Option<String>,
    pub fbp: Option<String>,
    pub fbc: Option<String>,
}

impl std::fmt::Debug for OrigenLanding {
    /// Solo la fuente y la campaña; nunca `ctwa_clid`, `fbclid`, `fbp` ni `fbc`.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OrigenLanding")
            .field("utm_source", &self.utm_source)
            .field("utm_campaign", &self.utm_campaign)
            .finish_non_exhaustive()
    }
}

/// Lo que respondió a una pregunta del cuestionario. Una opción múltiple trae varios valores; sin valores, no se guarda. Su `Debug`
/// dice cuántos valores trae, no cuáles.
#[derive(Clone, PartialEq, Eq)]
pub struct RespuestaLanding {
    pub pregunta_id: PreguntaId,
    pub valores: Vec<String>,
}

impl std::fmt::Debug for RespuestaLanding {
    /// La pregunta y cuántos valores; nunca lo que respondió.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RespuestaLanding")
            .field("pregunta_id", &self.pregunta_id)
            .field("valores", &self.valores.len())
            .finish()
    }
}

/// Todo lo que seguimiento necesita de quien se registró. El teléfono va en E.164 (`+51987654321`). Su `Debug` no imprime datos
/// personales: un registro que cae en una traza o en un error no los filtra.
#[derive(Clone, PartialEq, Eq)]
pub struct RegistroLanding {
    /// La clave de idempotencia (de 1 a 200 caracteres): el id del registro de la landing o el `leadgen_id` de Meta. Repetirla
    /// con la misma vía devuelve el mismo resultado.
    pub id_externo: String,
    pub via: ViaLead,
    /// La marca de la oportunidad. **Debe ser de la empresa**: seguimiento lo comprueba con la API de empresas y una marca de otra
    /// empresa o inexistente es [`ErrorRegistro::DatoInvalido`] con `marca_id`, sin guardar nada.
    pub marca_id: MarcaId,
    /// La campaña de la que llegó. **Precondición de quien llama:** debe ser una campaña de la misma empresa y marca. Todavía no hay
    /// tabla de campañas en esta base, así que seguimiento no lo puede comprobar; el receptor de captación (spec 024) la resuelve
    /// por su código público y es quien responde por ella.
    pub campana_id: Option<CampanaId>,
    /// El producto de la oportunidad. **Precondición de quien llama:** debe ser un producto de la misma empresa y marca. Todavía no
    /// hay tabla de productos, así que seguimiento no lo comprueba.
    pub producto_id: Option<Uuid>,
    /// El código público de la campaña, tal como llegó (hasta 60 caracteres).
    pub codigo_campana: Option<String>,
    pub nombre: String,
    pub telefono: String,
    pub correo: Option<String>,
    pub consentimiento: ConsentimientoLanding,
    pub origen: OrigenLanding,
    pub respuestas: Vec<RespuestaLanding>,
    /// Lo que calculó el servidor con el cuestionario; seguimiento solo lo guarda.
    pub calificado: Option<bool>,
    pub puntaje: Option<i32>,
    /// `false` si la persona dejó sus datos y no terminó el formulario (se guarda ya como lead incompleto); `true` si lo terminó.
    /// El mismo `id_externo` puede llegar dos veces: primero incompleto y después completo; el segundo completa el MISMO lead.
    /// Un registro de [`ViaLead::FormularioMeta`] siempre es completo (Meta entrega el formulario entero), diga lo que diga este
    /// campo.
    pub completo: bool,
}

impl std::fmt::Debug for RegistroLanding {
    /// De dónde llegó y cuánto trae; nunca el id externo, el nombre, el teléfono, el correo, el texto, la IP ni las respuestas.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RegistroLanding")
            .field("via", &self.via)
            .field("marca_id", &self.marca_id)
            .field("campana_id", &self.campana_id)
            .field("origen", &self.origen)
            .field("respuestas", &self.respuestas.len())
            .field("completo", &self.completo)
            .finish_non_exhaustive()
    }
}

/// Qué hizo un registro. **Quien llama (captación) manda la inscripción, el aviso a Meta y la confirmación UNA sola vez, cuando
/// el lead queda completo**: es decir, con [`ResultadoRegistro::Creado`] con `completo: true` o con
/// [`ResultadoRegistro::Completado`] (lo dice [`ResultadoRegistro::quedo_completo`]). Con cualquier otro resultado no hay nada que
/// avisar. Aun con pedidos a la vez, de todos los que traen el mismo `id_externo` exactamente uno devuelve «quedó completo».
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResultadoRegistro {
    /// Esta llamada creó el lead (con su contacto, su consentimiento, su oportunidad y su cadencia). `completo` dice si nació
    /// terminado o incompleto.
    Creado { completo: bool },
    /// Esta llamada completó el lead que había llegado incompleto con el mismo `id_externo`: agregó sus respuestas, lo calculado
    /// por el servidor y la hora en que se completó, sin crear otro lead, otra oportunidad ni otra cadencia.
    Completado,
    /// No cambió nada: es la repetición de un registro ya completo, o un registro incompleto que llegó tarde (cuando ya había
    /// lead, completo o no). Devuelve los ids del lead que ya existía.
    SinCambios,
}

impl ResultadoRegistro {
    /// `true` si esta llamada dejó el lead completo (creado completo, o completado): el único momento de avisar a Meta, inscribir
    /// y confirmar.
    pub const fn quedo_completo(self) -> bool {
        matches!(self, Self::Creado { completo: true } | Self::Completado)
    }
}

/// Cómo quedó el registro: siempre trae el contacto, el lead y la oportunidad, también con [`ResultadoRegistro::SinCambios`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LeadRegistrado {
    pub contacto: ContactoId,
    pub lead: LeadId,
    /// La oportunidad nueva o la que ya estaba abierta de ese contacto en esa marca (decisión D8 del dueño).
    pub oportunidad: OportunidadId,
    /// Qué hizo esta llamada; dice cuándo avisar ([`ResultadoRegistro::quedo_completo`]).
    pub resultado: ResultadoRegistro,
}

/// Por qué no se pudo registrar.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ErrorRegistro {
    /// La persona no aceptó recibir mensajes: no se guarda nada, ni el contacto.
    #[error("sin consentimiento")]
    SinConsentimiento,
    /// Un dato no sirve; `campo` dice cuál. Reintentar no lo arregla.
    #[error("dato inválido: {campo}")]
    DatoInvalido { campo: &'static str },
    /// La empresa no existe o está suspendida.
    #[error("la empresa no está disponible")]
    EmpresaNoDisponible,
    /// Ese `id_externo` ya es de otro registro: el segundo envío trae OTRO teléfono u otra marca que el primero, y el lead ya es de
    /// otro contacto o de otra marca, así que no se completa. El receptor responde el conflicto y la página genera otro `id_externo`:
    /// reintentar con el mismo no lo arregla. Con los dos envíos a la vez puede quedar guardada la aceptación del segundo (027, límites).
    #[error("el id_externo ya es de otro registro")]
    IdExternoDeOtroRegistro,
    /// La base no respondió: se puede reintentar con el mismo `id_externo`.
    #[error(transparent)]
    Almacen(#[from] ErrorAlmacen),
}

/// Registrar a quien llegó por una landing o un formulario de Meta. La implementa el servicio de comandos de seguimiento y la
/// conecta `apps/api`; la usa el receptor único de captación.
pub trait RegistrarDesdeLanding: Send + Sync {
    /// Busca o crea el contacto por teléfono, registra su consentimiento (versión, texto, IP y lo que cubre), crea el lead con sus
    /// respuestas y la oportunidad con su cadencia (o reusa la abierta de esa marca) y deja su auditoría con autor `sistema`, sin
    /// datos personales. Quien se había dado de baja y vuelve a registrarse queda aceptado otra vez (fila nueva en su historial; la
    /// baja anterior no se toca).
    ///
    /// **Idempotente por `(empresa, vía, id_externo)`, también con pedidos a la vez.** El lead puede nacer incompleto
    /// ([`RegistroLanding::completo`]) y completarse después con el mismo `id_externo`: ver [`ResultadoRegistro`], que dice qué hizo
    /// esta llamada (creó, completó o no cambió nada). Repetir un `id_externo` ya registrado devuelve los ids del lead anterior con
    /// [`ResultadoRegistro::SinCambios`]. Si el segundo envío trae otro teléfono u otra marca,
    /// [`ErrorRegistro::IdExternoDeOtroRegistro`]. Sumar un correo nuevo al contacto sube la versión del contacto (la de su edición
    /// con control de versión).
    fn registrar(
        &self,
        empresa: EmpresaId,
        registro: RegistroLanding,
    ) -> impl Future<Output = Result<LeadRegistrado, ErrorRegistro>> + Send;
}
