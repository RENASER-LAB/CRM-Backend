//! Lo que entra y sale por HTTP en aprobar y publicar: cuerpos con campos desconocidos rechazados, horas en RFC 3339 (con su
//! zona; se guardan en UTC) y vistas con las horas también en la zona de la empresa. Los handlers convierten de y hacia los tipos
//! de los puertos de entrada; nada de esto llega al dominio (ARCH-03).

use kernel::{CanalId, Limite};
use publicaciones_application::ports::inbound::salida::{
    DatosAprobacion, DestinoDeEntrada, FilaConChoque, ReglasAprobacion, ResultadoSalida, SalidaConMotivo,
};
use publicaciones_application::ports::inbound::salida::{DestinoId, FilaCalendario, MetricaVista};
use serde::{Deserialize, Serialize};
use time::format_description::well_known::Rfc3339;
use time::{Date, OffsetDateTime};
use uuid::Uuid;

/// Un destino pedido.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DestinoEntradaDto {
    pub canal_id: Uuid,
    pub ubicacion: String,
}

/// `PUT …/destinos`: los destinos y la hora de salida (sin ella, ahora).
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DestinosDto {
    pub destinos: Vec<DestinoEntradaDto>,
    #[serde(default, with = "time::serde::rfc3339::option")]
    pub programada_para: Option<OffsetDateTime>,
}

impl DestinosDto {
    /// Convierte los canales y la hora para el caso de uso que fija los destinos.
    pub fn a_entrada(self) -> (Vec<DestinoDeEntrada>, Option<OffsetDateTime>) {
        let destinos = self
            .destinos
            .into_iter()
            .map(|d| DestinoDeEntrada {
                canal: CanalId::desde(d.canal_id),
                ubicacion: d.ubicacion,
            })
            .collect();
        (destinos, self.programada_para)
    }
}

/// `POST …/aprobar`: otra hora y los destinos que se quitan, los dos opcionales.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AprobarDto {
    #[serde(default, with = "time::serde::rfc3339::option")]
    pub programada_para: Option<OffsetDateTime>,
    #[serde(default)]
    pub quitar: Vec<Uuid>,
}

impl From<AprobarDto> for DatosAprobacion {
    /// Envía a la aprobación la hora elegida y los identificadores que se deben quitar.
    fn from(d: AprobarDto) -> Self {
        Self {
            programada_para: d.programada_para,
            quitar: d.quitar.into_iter().map(DestinoId::desde).collect(),
        }
    }
}

/// `POST …/devolver`: la nota, obligatoria.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DevolverDto {
    pub nota: String,
}

/// `POST …/salida-directa` y `…/reintentar`: la hora, opcional.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HoraDto {
    #[serde(default, with = "time::serde::rfc3339::option")]
    pub programada_para: Option<OffsetDateTime>,
}

/// `PUT …/aprobacion/formatos/{formato}`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RequiereDto {
    pub requiere: bool,
}

/// `PUT …/aprobacion/revisar-todo`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RevisarTodoDto {
    pub activo: bool,
}

/// `GET …/calendario`: el rango, en RFC 3339.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RangoDto {
    pub desde: String,
    pub hasta: String,
    pub limite: Option<u16>,
}

impl RangoDto {
    /// El rango leído; una hora mal escrita dice cuál.
    pub fn leer(&self) -> Result<(OffsetDateTime, OffsetDateTime, Limite), &'static str> {
        let desde = OffsetDateTime::parse(&self.desde, &Rfc3339).map_err(|_| "desde")?;
        let hasta = OffsetDateTime::parse(&self.hasta, &Rfc3339).map_err(|_| "hasta")?;
        Ok((desde, hasta, Limite::desde(self.limite)))
    }
}

/// `GET …/no-salieron`: solo el límite.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LimiteDto {
    pub limite: Option<u16>,
}

/// Un destino tras un comando.
#[derive(Serialize)]
pub struct DestinoDto {
    pub id: Uuid,
    pub canal_id: Uuid,
    pub ubicacion: &'static str,
    pub estado: &'static str,
    #[serde(with = "time::serde::rfc3339::option")]
    pub programada_para: Option<OffsetDateTime>,
}

/// Cómo quedó la publicación tras un comando.
#[derive(Serialize)]
pub struct ResultadoDto {
    pub publicacion_id: Uuid,
    pub estado: &'static str,
    pub destinos: Vec<DestinoDto>,
}

impl From<ResultadoSalida> for ResultadoDto {
    /// Transforma el resultado del comando en el estado y las fechas que lee Marketing.
    fn from(r: ResultadoSalida) -> Self {
        Self {
            publicacion_id: r.publicacion.valor(),
            estado: r.estado.como_texto(),
            destinos: r
                .destinos
                .into_iter()
                .map(|d| DestinoDto {
                    id: d.id.valor(),
                    canal_id: d.canal.valor(),
                    ubicacion: d.ubicacion.como_texto(),
                    estado: d.estado.como_texto(),
                    programada_para: d.programada_para,
                })
                .collect(),
        }
    }
}

/// Una decisión de Coordinación.
#[derive(Serialize)]
pub struct RevisionDto {
    pub decision: String,
    pub nota: Option<String>,
    pub revisor_id: Uuid,
    #[serde(with = "time::serde::rfc3339")]
    pub enviada_en: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339")]
    pub decidida_en: OffsetDateTime,
}

/// Un destino con todo su estado.
#[derive(Serialize)]
pub struct DestinoVistaDto {
    pub id: Uuid,
    pub canal_id: Uuid,
    pub ubicacion: String,
    pub estado: String,
    #[serde(with = "time::serde::rfc3339::option")]
    pub programada_para: Option<OffsetDateTime>,
    pub programada_local: Option<String>,
    #[serde(with = "time::serde::rfc3339::option")]
    pub publicada_en: Option<OffsetDateTime>,
    pub id_externo: Option<String>,
    pub enlace: Option<String>,
    pub detalle: Option<String>,
    pub error: Option<String>,
    pub intentos: u16,
}

/// `GET …/{publicacion_id}/salida`.
#[derive(Serialize)]
pub struct SalidaDto {
    pub publicacion_id: Uuid,
    pub estado: &'static str,
    pub formato: String,
    pub motivo_de_aprobacion: Option<&'static str>,
    pub zona_horaria: String,
    pub revisiones: Vec<RevisionDto>,
    pub destinos: Vec<DestinoVistaDto>,
}

impl From<SalidaConMotivo> for SalidaDto {
    /// Muestra la revisión y los destinos junto al motivo calculado por la consulta.
    fn from(s: SalidaConMotivo) -> Self {
        let v = s.salida;
        Self {
            publicacion_id: v.publicacion.valor(),
            estado: v.estado.como_texto(),
            formato: v.formato,
            motivo_de_aprobacion: s.motivo_de_aprobacion.map(|m| m.como_texto()),
            zona_horaria: s.zona_horaria,
            revisiones: v
                .revisiones
                .into_iter()
                .map(|r| RevisionDto {
                    decision: r.decision,
                    nota: r.nota,
                    revisor_id: r.revisor.valor(),
                    enviada_en: r.enviada_en,
                    decidida_en: r.decidida_en,
                })
                .collect(),
            destinos: v
                .destinos
                .into_iter()
                .map(|d| DestinoVistaDto {
                    id: d.id.valor(),
                    canal_id: d.canal.valor(),
                    ubicacion: d.ubicacion,
                    estado: d.estado,
                    programada_para: d.programada_para,
                    programada_local: d.programada_local,
                    publicada_en: d.publicada_en,
                    id_externo: d.id_externo,
                    enlace: d.enlace,
                    detalle: d.detalle,
                    error: d.error,
                    intentos: d.intentos,
                })
                .collect(),
        }
    }
}

/// Una fila del calendario o de lo que no salió.
#[derive(Serialize)]
pub struct FilaDto {
    pub destino_id: Uuid,
    pub publicacion_id: Uuid,
    pub marca_id: Uuid,
    pub titulo: String,
    pub canal_id: Uuid,
    pub ubicacion: String,
    pub estado: String,
    #[serde(with = "time::serde::rfc3339")]
    pub hora: OffsetDateTime,
    pub hora_local: String,
    pub error: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub choque: Option<bool>,
}

impl FilaDto {
    /// Convierte la misma fila para el calendario con choques y para las salidas fallidas.
    pub fn de(f: FilaCalendario, choque: Option<bool>) -> Self {
        Self {
            destino_id: f.destino.valor(),
            publicacion_id: f.publicacion.valor(),
            marca_id: f.marca.valor(),
            titulo: f.titulo,
            canal_id: f.canal.valor(),
            ubicacion: f.ubicacion,
            estado: f.estado,
            hora: f.hora,
            hora_local: f.hora_local,
            error: f.error,
            choque,
        }
    }
}

impl From<FilaConChoque> for FilaDto {
    /// Incluye en el calendario los choques que detectó el caso de uso.
    fn from(f: FilaConChoque) -> Self {
        Self::de(f.fila, Some(f.choque))
    }
}

/// Una lista sin paginar (con tope).
#[derive(Serialize)]
pub struct ListaDto<T> {
    pub datos: Vec<T>,
}

/// Un formato con su regla.
#[derive(Serialize)]
pub struct FormatoDto {
    pub formato: &'static str,
    pub requiere: bool,
}

/// Las reglas de aprobación con sus valores efectivos.
#[derive(Serialize)]
pub struct ReglasDto {
    pub revisar_todo: bool,
    pub formatos: Vec<FormatoDto>,
}

impl From<ReglasAprobacion> for ReglasDto {
    /// Devuelve cada formato con la regla vigente para decidir si requiere revisión.
    fn from(r: ReglasAprobacion) -> Self {
        Self {
            revisar_todo: r.revisar_todo(),
            formatos: r
                .formatos()
                .into_iter()
                .map(|(formato, requiere)| FormatoDto { formato, requiere })
                .collect(),
        }
    }
}

/// Las cifras de un día.
#[derive(Serialize)]
pub struct MetricaDto {
    pub dia: String,
    pub alcance: u32,
    pub visualizaciones: u32,
    pub interacciones: u32,
    pub clics: u32,
}

impl From<MetricaVista> for MetricaDto {
    /// Convierte la fecha de la consulta y conserva las cifras medidas del día.
    fn from(m: MetricaVista) -> Self {
        Self {
            dia: dia_iso(m.dia),
            alcance: m.alcance,
            visualizaciones: m.visualizaciones,
            interacciones: m.interacciones,
            clics: m.clics,
        }
    }
}

/// `AAAA-MM-DD`.
fn dia_iso(d: Date) -> String {
    format!("{:04}-{:02}-{:02}", d.year(), u8::from(d.month()), d.day())
}
