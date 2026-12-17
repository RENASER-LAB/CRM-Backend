//! Lo que el módulo devuelve hacia afuera: datos simples, independientes del dominio (ARCH-03). Las consultas las arman directo
//! desde la base (el adaptador de lectura), con el nombre del contacto que completa el caso de uso; los comandos, desde las
//! entidades (los `From` viven en `use_cases/comandos.rs`).

use kernel::{ContactoId, MarcaId, OportunidadId, TareaId, UsuarioId, Version};
use seguimiento_domain::Atencion;
use time::OffsetDateTime;

/// Lo que se sabe de la persona interesada para mostrarla: viene de `contactos-api`, no de este módulo (ARCH-04).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContactoVista {
    pub id: ContactoId,
    pub nombre: Option<String>,
    /// El teléfono principal, en E.164.
    pub telefono: Option<String>,
    pub correo: Option<String>,
}

impl ContactoVista {
    /// Un contacto del que solo se sabe el id: lo que arma el adaptador de lectura, que no puede mirar las tablas de contactos.
    /// El caso de uso lo completa con [`crate::ports::outbound::LeerContactos`].
    pub fn solo_id(id: ContactoId) -> Self {
        Self {
            id,
            nombre: None,
            telefono: None,
            correo: None,
        }
    }
}

/// Cómo está una oportunidad frente al equipo, con el estado como texto de la API.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AtencionVista {
    pub estado: &'static str,
    pub minutos_espera: i64,
    pub en_alerta: bool,
}

impl From<Atencion> for AtencionVista {
    /// Copia la atención del dominio con el estado como texto.
    fn from(a: Atencion) -> Self {
        Self {
            estado: a.estado.como_texto(),
            minutos_espera: a.minutos_espera,
            en_alerta: a.en_alerta,
        }
    }
}

/// La próxima tarea pendiente de una oportunidad (la de menor `vence_en`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TareaProximaVista {
    pub id: TareaId,
    pub canal: &'static str,
    pub texto: String,
    pub vence_en: OffsetDateTime,
}

/// Una oportunidad en la bandeja o en una tarjeta del kanban (`LeadVista` del frontend).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LeadVista {
    pub id: OportunidadId,
    pub contacto: ContactoVista,
    pub marca_id: MarcaId,
    pub asesor_id: Option<UsuarioId>,
    pub etapa: &'static str,
    pub version: Version,
    /// De dónde llegó, si tiene lead.
    pub origen: Option<&'static str>,
    pub ingreso: OffsetDateTime,
    pub atencion: AtencionVista,
    pub proxima_tarea: Option<TareaProximaVista>,
}

/// Cuántas oportunidades hay en cada pestaña de la bandeja (con el filtro de marca aplicado).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PestanasVista {
    pub sin_atender: i64,
    pub hoy: i64,
    pub vencida: i64,
    pub todos: i64,
    /// Las que no tienen asesor.
    pub sin_asignar: i64,
}

/// La bandeja: las pestañas, las oportunidades por urgencia (hasta el límite) y si había más.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BandejaVista {
    pub pestanas: PestanasVista,
    pub datos: Vec<LeadVista>,
    pub hay_mas: bool,
}

/// Una columna del kanban: una etapa, cuántas oportunidades tiene en total y las primeras (hasta el límite).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ColumnaVista {
    pub etapa: &'static str,
    pub total: i64,
    pub oportunidades: Vec<LeadVista>,
}

/// Una tarea de seguimiento.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TareaVista {
    pub id: TareaId,
    /// El día de la cadencia (0, 1, 3 o 7); `None` si no es de la cadencia.
    pub paso_cadencia: Option<u8>,
    pub canal: &'static str,
    pub texto: String,
    pub vence_en: OffsetDateTime,
    pub hecha_en: Option<OffsetDateTime>,
}

/// Una oportunidad tal como quedó tras un comando.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OportunidadVista {
    pub id: OportunidadId,
    pub contacto_id: ContactoId,
    pub marca_id: MarcaId,
    pub asesor_id: Option<UsuarioId>,
    pub etapa: &'static str,
    pub motivo_perdida: Option<String>,
    pub atendido_en: Option<OffsetDateTime>,
    pub version: Version,
    pub creado_en: OffsetDateTime,
}

/// Lo que responde crear una oportunidad: ella, su contacto y sus cuatro tareas de cadencia.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OportunidadCreadaVista {
    pub oportunidad: OportunidadVista,
    pub contacto: ContactoVista,
    pub tareas: Vec<TareaVista>,
}

/// Lo que responde marcar una tarea como hecha.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TareaHechaVista {
    pub tarea: TareaVista,
    pub oportunidad_id: OportunidadId,
    /// Los pasos de la cadencia hechos de esa oportunidad, contados los de esta tarea (los «intentos»).
    pub intentos: i64,
}

/// Lo que responde registrar una interacción.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InteraccionVista {
    pub oportunidad_id: OportunidadId,
    pub tipo: &'static str,
    pub texto: String,
    pub creado_en: OffsetDateTime,
    /// `true` si esta interacción fue la que marcó `atendido_en` (la primera de una persona del equipo).
    pub marco_atencion: bool,
}

/// En qué parte del embudo está: el camino de cinco etapas y la actual; `perdida` se muestra aparte.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EmbudoVista {
    pub camino: [&'static str; 5],
    pub etapa: &'static str,
    pub perdida: bool,
}

/// Un paso de la cadencia con su tarea y cómo va.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PasoVista {
    pub tarea_id: TareaId,
    pub dia: u8,
    pub canal: &'static str,
    pub texto: String,
    pub vence_en: OffsetDateTime,
    pub hecha_en: Option<OffsetDateTime>,
    pub cancelada_en: Option<OffsetDateTime>,
    pub estado: &'static str,
}

/// Una entrada de la línea de tiempo: una interacción o un cambio de etapa.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EntradaVista {
    pub fecha: OffsetDateTime,
    /// `interaccion` o `etapa`.
    pub clase: &'static str,
    /// `llamada`, `nota` o `correo`, si es una interacción.
    pub tipo: Option<&'static str>,
    pub texto: Option<String>,
    /// La etapa a la que pasó, si es un cambio de etapa.
    pub etapa: Option<&'static str>,
    /// Siempre `equipo`: hoy no hay otro autor.
    pub autor_tipo: &'static str,
    pub autor_id: Option<UsuarioId>,
}

/// La ficha de una oportunidad: sus datos, el embudo, la cadencia y la línea de tiempo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FichaVista {
    pub id: OportunidadId,
    pub contacto: ContactoVista,
    pub marca_id: MarcaId,
    pub asesor_id: Option<UsuarioId>,
    pub etapa: &'static str,
    pub motivo_perdida: Option<String>,
    pub origen: Option<&'static str>,
    pub ingreso: OffsetDateTime,
    pub atendido_en: Option<OffsetDateTime>,
    pub version: Version,
    /// Los pasos de la cadencia ya hechos.
    pub intentos: i64,
    pub atencion: AtencionVista,
    pub embudo: EmbudoVista,
    pub cadencia: Vec<PasoVista>,
    pub linea_de_tiempo: Vec<EntradaVista>,
}

/// Una tarea que vence hoy o ya venció, con la persona a la que hay que escribir.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TareaDeHoyVista {
    pub tarea_id: TareaId,
    pub oportunidad_id: OportunidadId,
    pub contacto: ContactoVista,
    pub asesor_id: Option<UsuarioId>,
    pub canal: &'static str,
    pub texto: String,
    pub vence_en: OffsetDateTime,
    pub vencida: bool,
}

/// Los indicadores de gerencia (`ResumenSeguimiento` del frontend).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ResumenVista {
    pub sin_atender: i64,
    pub vencidas: i64,
    pub inscritos_semana: i64,
    pub minutos_primera_respuesta: i64,
    pub porcentaje_contactados: i64,
}

/// El rendimiento de un asesor (`RendimientoResponsable` del frontend).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RendimientoVista {
    pub asesor_id: UsuarioId,
    /// El nombre que su empresa le puso, si sigue en el equipo (activa y con `seguimiento:manejar`).
    pub nombre: Option<String>,
    pub asignados: i64,
    pub contactados: i64,
    pub inscritos: i64,
    pub vencidas: i64,
}
