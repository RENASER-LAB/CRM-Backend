//! Lo que entra y sale por HTTP, separado de los tipos del caso de uso (ARCH-03). Las fechas viajan en RFC 3339 y los ids de
//! las personas del equipo y de las marcas son ids: sus nombres viven en otros módulos (ARCH-04).

use kernel::{Limite, MarcaId, OportunidadId, UsuarioId, Version};
use seguimiento_application::{
    BandejaVista, CambiarAsesor, ColumnaVista, ContactoVista, CrearOportunidad, EntradaVista, FichaVista,
    FiltroBandeja, FiltroKanban, InteraccionVista, LeadVista, MoverDeEtapa, OportunidadCreadaVista,
    OportunidadVista, PasoVista, PestanasVista, RegistrarInteraccion, RendimientoVista, ResumenVista,
    TareaDeHoyVista, TareaHechaVista, TareaProximaVista, TareaVista,
};
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use uuid::Uuid;

/// Cuerpo de `POST …/oportunidades`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CrearOportunidadDto {
    telefono: String,
    marca_id: Uuid,
    origen: Option<String>,
    asesor_id: Option<Uuid>,
}

impl From<CrearOportunidadDto> for CrearOportunidad {
    /// Pasa [`CrearOportunidadDto`] a [`CrearOportunidad`], la orden del caso de uso, que valida su contenido; la usa el handler `crear`.
    fn from(d: CrearOportunidadDto) -> Self {
        Self {
            telefono: d.telefono,
            marca_id: MarcaId::desde(d.marca_id),
            origen: d.origen,
            asesor_id: d.asesor_id.map(UsuarioId::desde),
        }
    }
}

/// Cuerpo de `PATCH …/oportunidades/{o}/etapa`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MoverDeEtapaDto {
    version: i32,
    etapa: String,
    motivo_perdida: Option<String>,
}

impl From<MoverDeEtapaDto> for MoverDeEtapa {
    /// Pasa [`MoverDeEtapaDto`] a [`MoverDeEtapa`], la orden del caso de uso, que valida su contenido; la usa el handler `mover_de_etapa`.
    fn from(d: MoverDeEtapaDto) -> Self {
        Self {
            version: Version(d.version),
            etapa: d.etapa,
            motivo_perdida: d.motivo_perdida,
        }
    }
}

/// Cuerpo de `PATCH …/oportunidades/{o}/asesor`. `asesor_id` es obligatorio aunque sea `null` (dejarla sin asesor): faltar
/// el campo no debe quitarlo por descuido.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CambiarAsesorDto {
    version: i32,
    #[serde(deserialize_with = "Option::deserialize")]
    asesor_id: Option<Uuid>,
}

impl From<CambiarAsesorDto> for CambiarAsesor {
    /// Pasa [`CambiarAsesorDto`] a [`CambiarAsesor`], la orden del caso de uso, que valida su contenido; la usa el handler `cambiar_asesor`.
    fn from(d: CambiarAsesorDto) -> Self {
        Self {
            version: Version(d.version),
            asesor_id: d.asesor_id.map(UsuarioId::desde),
        }
    }
}

/// Cuerpo de `POST …/interacciones`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RegistrarInteraccionDto {
    oportunidad_id: Uuid,
    tipo: String,
    texto: String,
}

impl From<RegistrarInteraccionDto> for RegistrarInteraccion {
    /// Pasa [`RegistrarInteraccionDto`] a [`RegistrarInteraccion`], la orden del caso de uso, que valida su contenido; la usa el handler `registrar_interaccion`.
    fn from(d: RegistrarInteraccionDto) -> Self {
        Self {
            oportunidad_id: OportunidadId::desde(d.oportunidad_id),
            tipo: d.tipo,
            texto: d.texto,
        }
    }
}

/// Parámetros de `GET …/leads`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FiltroBandejaDto {
    marca_id: Option<Uuid>,
    estado: Option<String>,
    #[serde(default)]
    sin_asignar: bool,
    limite: Option<u16>,
}

impl From<FiltroBandejaDto> for FiltroBandeja {
    /// Pasa [`FiltroBandejaDto`] a [`FiltroBandeja`], el filtro del caso de uso, que valida su contenido; la usa el handler `bandeja`.
    fn from(f: FiltroBandejaDto) -> Self {
        Self {
            marca: f.marca_id.map(MarcaId::desde),
            estado: f.estado,
            sin_asignar: f.sin_asignar,
            limite: Limite::desde(f.limite),
        }
    }
}

/// Parámetros de `GET …/kanban`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FiltroKanbanDto {
    marca_id: Option<Uuid>,
    #[serde(default)]
    sin_asignar: bool,
    limite: Option<u16>,
}

impl From<FiltroKanbanDto> for FiltroKanban {
    /// Pasa [`FiltroKanbanDto`] a [`FiltroKanban`], el filtro del caso de uso, que valida su contenido; la usa el handler `kanban`.
    fn from(f: FiltroKanbanDto) -> Self {
        Self {
            marca: f.marca_id.map(MarcaId::desde),
            sin_asignar: f.sin_asignar,
            limite: Limite::desde(f.limite),
        }
    }
}

/// El contacto en la respuesta.
#[derive(Serialize)]
pub struct ContactoDto {
    id: Uuid,
    nombre: Option<String>,
    telefono: Option<String>,
    correo: Option<String>,
}

impl From<ContactoVista> for ContactoDto {
    /// Pasa [`ContactoVista`] a [`ContactoDto`]; la usan los DTO que la contienen (la ficha, la bandeja, el kanban y las tareas de hoy).
    fn from(c: ContactoVista) -> Self {
        Self {
            id: c.id.valor(),
            nombre: c.nombre,
            telefono: c.telefono,
            correo: c.correo,
        }
    }
}

/// La próxima tarea de una oportunidad en la respuesta.
#[derive(Serialize)]
pub struct TareaProximaDto {
    id: Uuid,
    canal: &'static str,
    texto: String,
    #[serde(with = "time::serde::rfc3339")]
    vence_en: OffsetDateTime,
}

impl From<TareaProximaVista> for TareaProximaDto {
    /// Pasa [`TareaProximaVista`] a [`TareaProximaDto`]; la usan los DTO que la contienen (cada lead).
    fn from(t: TareaProximaVista) -> Self {
        Self {
            id: t.id.valor(),
            canal: t.canal,
            texto: t.texto,
            vence_en: t.vence_en,
        }
    }
}

/// Una oportunidad de la bandeja o una tarjeta del kanban en la respuesta.
#[derive(Serialize)]
pub struct LeadDto {
    id: Uuid,
    contacto: ContactoDto,
    marca_id: Uuid,
    asesor_id: Option<Uuid>,
    etapa: &'static str,
    version: i32,
    origen: Option<&'static str>,
    #[serde(with = "time::serde::rfc3339")]
    ingreso: OffsetDateTime,
    estado: &'static str,
    minutos_espera: i64,
    en_alerta: bool,
    proxima_tarea: Option<TareaProximaDto>,
}

impl From<LeadVista> for LeadDto {
    /// Pasa [`LeadVista`] a [`LeadDto`]; la usan los DTO que la contienen (la bandeja y el kanban).
    fn from(l: LeadVista) -> Self {
        Self {
            id: l.id.valor(),
            contacto: l.contacto.into(),
            marca_id: l.marca_id.valor(),
            asesor_id: l.asesor_id.map(UsuarioId::valor),
            etapa: l.etapa,
            version: l.version.0,
            origen: l.origen,
            ingreso: l.ingreso,
            estado: l.atencion.estado,
            minutos_espera: l.atencion.minutos_espera,
            en_alerta: l.atencion.en_alerta,
            proxima_tarea: l.proxima_tarea.map(Into::into),
        }
    }
}

/// Las cuentas de las pestañas de la bandeja.
#[derive(Serialize)]
pub struct PestanasDto {
    sin_atender: i64,
    hoy: i64,
    vencida: i64,
    todos: i64,
    sin_asignar: i64,
}

impl From<PestanasVista> for PestanasDto {
    /// Pasa [`PestanasVista`] a [`PestanasDto`]; la usan los DTO que la contienen (la bandeja).
    fn from(p: PestanasVista) -> Self {
        Self {
            sin_atender: p.sin_atender,
            hoy: p.hoy,
            vencida: p.vencida,
            todos: p.todos,
            sin_asignar: p.sin_asignar,
        }
    }
}

/// La bandeja en la respuesta.
#[derive(Serialize)]
pub struct BandejaDto {
    pestanas: PestanasDto,
    datos: Vec<LeadDto>,
    hay_mas: bool,
}

impl From<BandejaVista> for BandejaDto {
    /// Pasa [`BandejaVista`] a [`BandejaDto`], el cuerpo de la respuesta; la arma el handler con `.into()`.
    fn from(b: BandejaVista) -> Self {
        Self {
            pestanas: b.pestanas.into(),
            datos: b.datos.into_iter().map(Into::into).collect(),
            hay_mas: b.hay_mas,
        }
    }
}

/// Una columna del kanban en la respuesta.
#[derive(Serialize)]
pub struct ColumnaDto {
    etapa: &'static str,
    total: i64,
    oportunidades: Vec<LeadDto>,
}

impl From<ColumnaVista> for ColumnaDto {
    /// Pasa [`ColumnaVista`] a [`ColumnaDto`]; la usan los DTO que la contienen (el kanban).
    fn from(c: ColumnaVista) -> Self {
        Self {
            etapa: c.etapa,
            total: c.total,
            oportunidades: c.oportunidades.into_iter().map(Into::into).collect(),
        }
    }
}

/// El kanban en la respuesta: sus seis columnas.
#[derive(Serialize)]
pub struct KanbanDto {
    pub etapas: Vec<ColumnaDto>,
}

/// Una oportunidad tal como quedó tras un comando.
#[derive(Serialize)]
pub struct OportunidadDto {
    id: Uuid,
    contacto_id: Uuid,
    marca_id: Uuid,
    asesor_id: Option<Uuid>,
    etapa: &'static str,
    motivo_perdida: Option<String>,
    #[serde(with = "time::serde::rfc3339::option")]
    atendido_en: Option<OffsetDateTime>,
    version: i32,
    #[serde(with = "time::serde::rfc3339")]
    ingreso: OffsetDateTime,
}

impl From<OportunidadVista> for OportunidadDto {
    /// Pasa [`OportunidadVista`] a [`OportunidadDto`], el cuerpo de la respuesta; la arma el handler con `.into()`.
    fn from(o: OportunidadVista) -> Self {
        Self {
            id: o.id.valor(),
            contacto_id: o.contacto_id.valor(),
            marca_id: o.marca_id.valor(),
            asesor_id: o.asesor_id.map(UsuarioId::valor),
            etapa: o.etapa,
            motivo_perdida: o.motivo_perdida,
            atendido_en: o.atendido_en,
            version: o.version.0,
            ingreso: o.creado_en,
        }
    }
}

/// Una tarea en la respuesta.
#[derive(Serialize)]
pub struct TareaDto {
    id: Uuid,
    paso_cadencia: Option<u8>,
    canal: &'static str,
    texto: String,
    #[serde(with = "time::serde::rfc3339")]
    vence_en: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339::option")]
    hecha_en: Option<OffsetDateTime>,
}

impl From<TareaVista> for TareaDto {
    /// Pasa [`TareaVista`] a [`TareaDto`]; la usan los DTO que la contienen (la creación y la tarea hecha).
    fn from(t: TareaVista) -> Self {
        Self {
            id: t.id.valor(),
            paso_cadencia: t.paso_cadencia,
            canal: t.canal,
            texto: t.texto,
            vence_en: t.vence_en,
            hecha_en: t.hecha_en,
        }
    }
}

/// Lo que responde crear una oportunidad.
#[derive(Serialize)]
pub struct OportunidadCreadaDto {
    oportunidad: OportunidadDto,
    contacto: ContactoDto,
    tareas: Vec<TareaDto>,
}

impl From<OportunidadCreadaVista> for OportunidadCreadaDto {
    /// Pasa [`OportunidadCreadaVista`] a [`OportunidadCreadaDto`], el cuerpo de la respuesta; la arma el handler con `.into()`.
    fn from(c: OportunidadCreadaVista) -> Self {
        Self {
            oportunidad: c.oportunidad.into(),
            contacto: c.contacto.into(),
            tareas: c.tareas.into_iter().map(Into::into).collect(),
        }
    }
}

/// Lo que responde marcar una tarea como hecha.
#[derive(Serialize)]
pub struct TareaHechaDto {
    tarea: TareaDto,
    oportunidad_id: Uuid,
    intentos: i64,
}

impl From<TareaHechaVista> for TareaHechaDto {
    /// Pasa [`TareaHechaVista`] a [`TareaHechaDto`], el cuerpo de la respuesta; la arma el handler con `.into()`.
    fn from(t: TareaHechaVista) -> Self {
        Self {
            tarea: t.tarea.into(),
            oportunidad_id: t.oportunidad_id.valor(),
            intentos: t.intentos,
        }
    }
}

/// Lo que responde registrar una interacción.
#[derive(Serialize)]
pub struct InteraccionDto {
    oportunidad_id: Uuid,
    tipo: &'static str,
    texto: String,
    #[serde(with = "time::serde::rfc3339")]
    creado_en: OffsetDateTime,
    marco_atencion: bool,
}

impl From<InteraccionVista> for InteraccionDto {
    /// Pasa [`InteraccionVista`] a [`InteraccionDto`], el cuerpo de la respuesta; la arma el handler con `.into()`.
    fn from(i: InteraccionVista) -> Self {
        Self {
            oportunidad_id: i.oportunidad_id.valor(),
            tipo: i.tipo,
            texto: i.texto,
            creado_en: i.creado_en,
            marco_atencion: i.marco_atencion,
        }
    }
}

/// Un paso de la cadencia en la ficha.
#[derive(Serialize)]
pub struct PasoDto {
    tarea_id: Uuid,
    dia: u8,
    canal: &'static str,
    texto: String,
    #[serde(with = "time::serde::rfc3339")]
    vence_en: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339::option")]
    hecha_en: Option<OffsetDateTime>,
    #[serde(with = "time::serde::rfc3339::option")]
    cancelada_en: Option<OffsetDateTime>,
    estado: &'static str,
}

impl From<PasoVista> for PasoDto {
    /// Pasa [`PasoVista`] a [`PasoDto`]; la usan los DTO que la contienen (la ficha).
    fn from(p: PasoVista) -> Self {
        Self {
            tarea_id: p.tarea_id.valor(),
            dia: p.dia,
            canal: p.canal,
            texto: p.texto,
            vence_en: p.vence_en,
            hecha_en: p.hecha_en,
            cancelada_en: p.cancelada_en,
            estado: p.estado,
        }
    }
}

/// Una entrada de la línea de tiempo en la ficha.
#[derive(Serialize)]
pub struct EntradaDto {
    #[serde(with = "time::serde::rfc3339")]
    fecha: OffsetDateTime,
    clase: &'static str,
    tipo: Option<&'static str>,
    texto: Option<String>,
    etapa: Option<&'static str>,
    autor_tipo: &'static str,
    autor_id: Option<Uuid>,
}

impl From<EntradaVista> for EntradaDto {
    /// Pasa [`EntradaVista`] a [`EntradaDto`]; la usan los DTO que la contienen (la ficha).
    fn from(e: EntradaVista) -> Self {
        Self {
            fecha: e.fecha,
            clase: e.clase,
            tipo: e.tipo,
            texto: e.texto,
            etapa: e.etapa,
            autor_tipo: e.autor_tipo,
            autor_id: e.autor_id.map(UsuarioId::valor),
        }
    }
}

/// El embudo en la ficha.
#[derive(Serialize)]
pub struct EmbudoDto {
    camino: [&'static str; 5],
    etapa: &'static str,
    perdida: bool,
}

/// La ficha en la respuesta.
#[derive(Serialize)]
pub struct FichaDto {
    id: Uuid,
    contacto: ContactoDto,
    marca_id: Uuid,
    asesor_id: Option<Uuid>,
    etapa: &'static str,
    motivo_perdida: Option<String>,
    origen: Option<&'static str>,
    #[serde(with = "time::serde::rfc3339")]
    ingreso: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339::option")]
    atendido_en: Option<OffsetDateTime>,
    version: i32,
    intentos: i64,
    estado: &'static str,
    minutos_espera: i64,
    en_alerta: bool,
    embudo: EmbudoDto,
    cadencia: Vec<PasoDto>,
    linea_de_tiempo: Vec<EntradaDto>,
}

impl From<FichaVista> for FichaDto {
    /// Pasa [`FichaVista`] a [`FichaDto`], el cuerpo de la respuesta; la arma el handler con `.into()`.
    fn from(f: FichaVista) -> Self {
        Self {
            id: f.id.valor(),
            contacto: f.contacto.into(),
            marca_id: f.marca_id.valor(),
            asesor_id: f.asesor_id.map(UsuarioId::valor),
            etapa: f.etapa,
            motivo_perdida: f.motivo_perdida,
            origen: f.origen,
            ingreso: f.ingreso,
            atendido_en: f.atendido_en,
            version: f.version.0,
            intentos: f.intentos,
            estado: f.atencion.estado,
            minutos_espera: f.atencion.minutos_espera,
            en_alerta: f.atencion.en_alerta,
            embudo: EmbudoDto {
                camino: f.embudo.camino,
                etapa: f.embudo.etapa,
                perdida: f.embudo.perdida,
            },
            cadencia: f.cadencia.into_iter().map(Into::into).collect(),
            linea_de_tiempo: f.linea_de_tiempo.into_iter().map(Into::into).collect(),
        }
    }
}

/// Una tarea de hoy en la respuesta.
#[derive(Serialize)]
pub struct TareaDeHoyDto {
    tarea_id: Uuid,
    oportunidad_id: Uuid,
    contacto: ContactoDto,
    asesor_id: Option<Uuid>,
    canal: &'static str,
    texto: String,
    #[serde(with = "time::serde::rfc3339")]
    vence_en: OffsetDateTime,
    vencida: bool,
}

impl From<TareaDeHoyVista> for TareaDeHoyDto {
    /// Pasa [`TareaDeHoyVista`] a [`TareaDeHoyDto`], el cuerpo de la respuesta; la arma el handler con `.into()`.
    fn from(t: TareaDeHoyVista) -> Self {
        Self {
            tarea_id: t.tarea_id.valor(),
            oportunidad_id: t.oportunidad_id.valor(),
            contacto: t.contacto.into(),
            asesor_id: t.asesor_id.map(UsuarioId::valor),
            canal: t.canal,
            texto: t.texto,
            vence_en: t.vence_en,
            vencida: t.vencida,
        }
    }
}

/// Los indicadores en la respuesta.
#[derive(Serialize)]
pub struct ResumenDto {
    sin_atender: i64,
    vencidas: i64,
    inscritos_semana: i64,
    minutos_primera_respuesta: i64,
    porcentaje_contactados: i64,
}

impl From<ResumenVista> for ResumenDto {
    /// Pasa [`ResumenVista`] a [`ResumenDto`], el cuerpo de la respuesta; la arma el handler con `.into()`.
    fn from(r: ResumenVista) -> Self {
        Self {
            sin_atender: r.sin_atender,
            vencidas: r.vencidas,
            inscritos_semana: r.inscritos_semana,
            minutos_primera_respuesta: r.minutos_primera_respuesta,
            porcentaje_contactados: r.porcentaje_contactados,
        }
    }
}

/// El rendimiento de un asesor en la respuesta.
#[derive(Serialize)]
pub struct RendimientoDto {
    asesor_id: Uuid,
    nombre: Option<String>,
    asignados: i64,
    contactados: i64,
    inscritos: i64,
    vencidas: i64,
}

impl From<RendimientoVista> for RendimientoDto {
    /// Pasa [`RendimientoVista`] a [`RendimientoDto`], el cuerpo de la respuesta; la arma el handler con `.into()`.
    fn from(r: RendimientoVista) -> Self {
        Self {
            asesor_id: r.asesor_id.valor(),
            nombre: r.nombre,
            asignados: r.asignados,
            contactados: r.contactados,
            inscritos: r.inscritos,
            vencidas: r.vencidas,
        }
    }
}
