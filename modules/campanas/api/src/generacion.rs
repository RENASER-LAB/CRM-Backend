//! Contrato entre la campaña y quien diseña su página. Solo campañas puede sustituir su borrador.
use kernel::{Actor, CampanaId, EmpresaId, ErrorAlmacen, MarcaId};
use std::future::Future;
use uuid::Uuid;

pub enum Error {
    NoExiste,
    SinPermiso,
    Conflicto,
    Incompleta,
    Almacen(ErrorAlmacen),
}

pub struct Datos {
    pub ajustes: Option<String>,
    pub marca: MarcaId,
    pub producto: Uuid,
    pub fecha_evento: Option<Uuid>,
    pub version: i32,
    pub anterior: Option<Uuid>,
    /// Datos de la campaña listos para el kit. No se envían al modelo.
    pub contexto: String,
}

pub struct Entrega {
    pub trabajo: Uuid,
    pub version: i32,
    pub anterior: Option<Uuid>,
    /// Campañas conserva solo la huella del material del kit al confirmar la entrega.
    pub contexto: String,
    pub paquete: Vec<u8>,
}

pub trait ParaGenerar: Send + Sync {
    /// Evalúa en lote los ensayos del navegador con el mismo cuestionario que el receptor y sin crear contactos.
    fn evaluar_ensayo(
        &self,
        empresa: EmpresaId,
        campana: CampanaId,
        envios: &[crate::EnvioDeRespuestas],
    ) -> impl Future<Output = Result<Vec<crate::Evaluacion>, Error>> + Send;
    /// La comparación usa solo paquetes del generador de otro evento de la misma marca.
    fn ultima_pagina(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        campana: CampanaId,
    ) -> impl Future<Output = Result<Option<Vec<u8>>, Error>> + Send;

    /// Solo quien maneja la campaña puede modificar su edición manual.
    fn guardar_ajustes(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        campana: CampanaId,
        version: i32,
        ajustes: &str,
    ) -> impl Future<Output = Result<(), Error>> + Send;

    /// La lectura y la generación tienen permisos distintos.
    fn datos(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        campana: CampanaId,
        escritura: bool,
    ) -> impl Future<Output = Result<Datos, Error>> + Send;
    /// Una entrega ya confirmada por campañas no se repite si el trabajador cayó antes de cerrar la cola.
    fn entregada(
        &self,
        empresa: EmpresaId,
        campana: CampanaId,
        trabajo: Uuid,
    ) -> impl Future<Output = Result<bool, ErrorAlmacen>> + Send;
    /// Sustituye la edición solo si aún corresponde a los datos consultados.
    fn guardar(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        campana: CampanaId,
        entrega: Entrega,
    ) -> impl Future<Output = Result<(), Error>> + Send;
    /// La descarga del ZIP incluye las fuentes y siempre necesita sesión.
    fn descargar(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        campana: CampanaId,
    ) -> impl Future<Output = Result<Vec<u8>, Error>> + Send;
}
