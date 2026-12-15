//! Las filas que devuelve PostgreSQL y cómo se vuelven entidades (comandos) o vistas (consultas). Una fila que no cumple las
//! reglas del dominio no puede salir de las tablas (sus restricciones lo impiden): si pasa, es una falla interna.

use kernel::{ContactoId, ErrorAlmacen, MarcaId, OportunidadId, TareaId, UsuarioId, Version};
use seguimiento_application::{AtencionVista, ContactoVista, LeadVista, TareaProximaVista};
use seguimiento_domain::{Atencion, CanalTarea, EstadoAtencion, Etapa, Oportunidad, Origen};
use sqlx::FromRow;
use time::OffsetDateTime;
use uuid::Uuid;

/// Una falla interna por un valor de la base que el dominio no conoce.
pub(crate) fn corrupto(que: &str) -> ErrorAlmacen {
    ErrorAlmacen::Interno(format!("seguimiento: fila con {que} inválido"))
}

/// Lee una etapa de la base.
pub(crate) fn etapa_de(texto: &str) -> Result<Etapa, ErrorAlmacen> {
    Etapa::desde_texto(texto).map_err(|_| corrupto("etapa"))
}

/// Lee un canal de tarea de la base.
pub(crate) fn canal_de(texto: &str) -> Result<CanalTarea, ErrorAlmacen> {
    CanalTarea::desde_texto(texto).ok_or_else(|| corrupto("canal"))
}

/// Una oportunidad tal como la devuelve una escritura (`RETURNING`) o una lectura sencilla.
#[derive(FromRow)]
pub(crate) struct FilaOportunidad {
    id: Uuid,
    contacto_id: Uuid,
    marca_id: Uuid,
    asesor_id: Option<Uuid>,
    etapa: String,
    motivo_perdida: Option<String>,
    atendido_en: Option<OffsetDateTime>,
    version: i32,
    creado_en: OffsetDateTime,
}

impl FilaOportunidad {
    /// Pasa la fila a la entidad del dominio.
    pub(crate) fn a_oportunidad(&self) -> Result<Oportunidad, ErrorAlmacen> {
        Ok(Oportunidad {
            id: OportunidadId::desde(self.id),
            contacto: ContactoId::desde(self.contacto_id),
            marca: MarcaId::desde(self.marca_id),
            asesor: self.asesor_id.map(UsuarioId::desde),
            etapa: etapa_de(&self.etapa)?,
            motivo_perdida: self.motivo_perdida.clone(),
            atendido_en: self.atendido_en,
            version: Version(self.version),
            creado_en: self.creado_en,
        })
    }
}

/// Una oportunidad con su próxima tarea, su estado y su espera ya calculados por la base (la bandeja, el kanban y las tareas de
/// hoy).
#[derive(FromRow)]
pub(crate) struct FilaLead {
    pub(crate) id: Uuid,
    pub(crate) contacto_id: Uuid,
    marca_id: Uuid,
    asesor_id: Option<Uuid>,
    etapa: String,
    version: i32,
    creado_en: OffsetDateTime,
    origen: Option<String>,
    tarea_id: Option<Uuid>,
    tarea_canal: Option<String>,
    tarea_texto: Option<String>,
    tarea_vence: Option<OffsetDateTime>,
    estado: String,
    minutos_espera: i64,
}

impl FilaLead {
    /// La etapa como texto, para agrupar el kanban.
    pub(crate) fn etapa(&self) -> &str {
        &self.etapa
    }

    /// La vista de la bandeja: el contacto solo con su id (el caso de uso lo completa con `contactos`) y la atención con la
    /// alerta decidida por el dominio ([`Atencion::nueva`]).
    pub(crate) fn a_lead(&self) -> Result<LeadVista, ErrorAlmacen> {
        let estado = EstadoAtencion::desde_texto(&self.estado).map_err(|_| corrupto("estado"))?;
        let proxima_tarea = match (
            self.tarea_id,
            &self.tarea_canal,
            &self.tarea_texto,
            self.tarea_vence,
        ) {
            (Some(id), Some(canal), Some(texto), Some(vence_en)) => Some(TareaProximaVista {
                id: TareaId::desde(id),
                canal: canal_de(canal)?.como_texto(),
                texto: texto.clone(),
                vence_en,
            }),
            _ => None,
        };
        Ok(LeadVista {
            id: OportunidadId::desde(self.id),
            contacto: ContactoVista::solo_id(ContactoId::desde(self.contacto_id)),
            marca_id: MarcaId::desde(self.marca_id),
            asesor_id: self.asesor_id.map(UsuarioId::desde),
            etapa: etapa_de(&self.etapa)?.como_texto(),
            version: Version(self.version),
            origen: self
                .origen
                .as_deref()
                .map(|o| Origen::desde_texto(o).map(Origen::como_texto))
                .transpose()
                .map_err(|_| corrupto("origen"))?,
            ingreso: self.creado_en,
            atencion: AtencionVista::from(Atencion::nueva(estado, self.minutos_espera)),
            proxima_tarea,
        })
    }
}
