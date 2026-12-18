//! El lado de las consultas de aprobar y publicar (CQRS ligero, §8 de `arquitectura.md`, 023-R20): vistas armadas por SQL
//! directo, sin entidades ni puertos de escritura. Las horas vienen en UTC y, además, como texto en la zona de la empresa, que
//! convierte la base (023-R18). Lo implementa `publicaciones-outbound`; lo usa `use_cases::salida::ServicioConsultasSalida`.

use crate::ports::outbound::{DestinoId, PublicacionId};
use kernel::{CanalId, EmpresaId, ErrorAlmacen, Limite, MarcaId, MarcasVisibles, UsuarioId};
use publicaciones_domain::Estado;
use std::future::Future;
use time::{Date, OffsetDateTime};

/// Una decisión de Coordinación, tal como se muestra.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RevisionVista {
    pub decision: String,
    pub nota: Option<String>,
    pub revisor: UsuarioId,
    pub enviada_en: OffsetDateTime,
    pub decidida_en: OffsetDateTime,
}

/// Un destino con su estado y su error, tal como se muestra.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VistaDestino {
    pub id: DestinoId,
    pub canal: CanalId,
    pub ubicacion: String,
    pub estado: String,
    pub programada_para: Option<OffsetDateTime>,
    /// `programada_para` en la zona de la empresa (`AAAA-MM-DDTHH:MM`).
    pub programada_local: Option<String>,
    pub publicada_en: Option<OffsetDateTime>,
    pub id_externo: Option<String>,
    pub enlace: Option<String>,
    pub detalle: Option<String>,
    pub error: Option<String>,
    pub intentos: u16,
}

/// La salida de una publicación: su estado, sus revisiones y sus destinos.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SalidaVista {
    pub publicacion: PublicacionId,
    pub marca: MarcaId,
    pub formato: String,
    pub estado: Estado,
    pub revisiones: Vec<RevisionVista>,
    pub destinos: Vec<VistaDestino>,
}

/// Una fila del calendario o de «lo que no salió».
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FilaCalendario {
    pub destino: DestinoId,
    pub publicacion: PublicacionId,
    pub marca: MarcaId,
    pub titulo: String,
    pub canal: CanalId,
    pub ubicacion: String,
    pub estado: String,
    pub hora: OffsetDateTime,
    /// `hora` en la zona de la empresa (`AAAA-MM-DDTHH:MM`).
    pub hora_local: String,
    /// Otra salida visible de la misma cuenta en la hora local. Solo el calendario muestra el aviso.
    pub choque: Option<bool>,
    pub error: Option<String>,
}

/// Las cifras de un día de un destino.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MetricaVista {
    pub dia: Date,
    pub alcance: u32,
    pub visualizaciones: u32,
    pub interacciones: u32,
    pub clics: u32,
}

/// Lo guardado de las reglas: el interruptor «Revisar todo» (si tiene fila) y las filas de formato con su valor.
pub type ReglasGuardadas = (Option<bool>, Vec<(String, bool)>);

/// Leer la salida de las publicaciones, con la seguridad por fila de la empresa y solo de las marcas que la persona ve.
pub trait LeerSalidas: Send + Sync {
    /// La salida de una publicación; `None` si no existe, es de otra empresa o de una marca que no se ve.
    fn salida(
        &self,
        empresa: EmpresaId,
        publicacion: PublicacionId,
        marcas: &MarcasVisibles,
        zona: &str,
    ) -> impl Future<Output = Result<Option<SalidaVista>, ErrorAlmacen>> + Send;

    /// Los destinos con hora entre `desde` (incluida) y `hasta` (excluida), sin cancelados. Calcula los choques antes de limitar.
    fn calendario(
        &self,
        empresa: EmpresaId,
        desde: OffsetDateTime,
        hasta: OffsetDateTime,
        marcas: &MarcasVisibles,
        zona: &str,
        limite: Limite,
    ) -> impl Future<Output = Result<Vec<FilaCalendario>, ErrorAlmacen>> + Send;

    /// Lo que no salió: destinos `fallida` o `sin_confirmar`, del más nuevo al más viejo, hasta `limite`.
    fn no_salieron(
        &self,
        empresa: EmpresaId,
        marcas: &MarcasVisibles,
        zona: &str,
        limite: Limite,
    ) -> impl Future<Output = Result<Vec<FilaCalendario>, ErrorAlmacen>> + Send;

    /// Lo guardado de las reglas: el interruptor «Revisar todo» (si tiene fila) y las filas de formato.
    fn reglas(
        &self,
        empresa: EmpresaId,
    ) -> impl Future<Output = Result<ReglasGuardadas, ErrorAlmacen>> + Send;

    /// Las cifras diarias de un destino, del día más viejo al más nuevo; `None` si el destino no existe o no se ve.
    fn metricas(
        &self,
        empresa: EmpresaId,
        destino: DestinoId,
        marcas: &MarcasVisibles,
    ) -> impl Future<Output = Result<Option<Vec<MetricaVista>>, ErrorAlmacen>> + Send;
}
