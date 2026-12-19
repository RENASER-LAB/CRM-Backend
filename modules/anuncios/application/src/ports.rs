//! Los puertos de salida de anuncios: la empresa y las marcas de la persona (por las API de empresas y usuarios), escribir
//! (`GuardarAnuncios`, con su auditoría en la misma transacción) y leer vistas (`LeerAnuncios`).

use anuncios_api::{CuentaAnunciosId, PixelLeido, RecursoId};
use anuncios_domain::{NuevaCuenta, NuevoRecurso};
use kernel::{Autor, EmpresaId, ErrorAlmacen, MarcaId, MarcasVisibles, UsuarioId};
use std::future::Future;

/// El estado de una empresa, como lo necesita anuncios.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EstadoEmpresa {
    Activa,
    Suspendida,
}

/// El estado de la empresa (por `empresas-api`).
pub trait ConsultaEmpresa: Send + Sync {
    fn estado(
        &self,
        empresa: EmpresaId,
    ) -> impl Future<Output = Result<Option<EstadoEmpresa>, ErrorAlmacen>> + Send;
}

/// Las marcas que ve una persona (por `usuarios-api`).
pub trait LeerMarcasVisibles: Send + Sync {
    fn marcas_visibles(
        &self,
        empresa: EmpresaId,
        usuario: UsuarioId,
    ) -> impl Future<Output = Result<MarcasVisibles, ErrorAlmacen>> + Send;
}

/// Una cuenta tal como se muestra (sin `secreto_ref`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VistaCuenta {
    pub id: CuentaAnunciosId,
    pub plataforma: String,
    pub nombre: String,
    pub id_externo: String,
    pub estado: String,
    pub pixel_recurso_id: Option<RecursoId>,
}

/// Un recurso de la biblioteca tal como se muestra.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VistaRecurso {
    pub id: RecursoId,
    pub marca_id: Option<MarcaId>,
    pub tipo: String,
    pub nombre: String,
    pub texto: Option<String>,
    pub detalle: Option<String>,
    pub tiene_permiso: bool,
    pub padre_id: Option<RecursoId>,
    pub tiene_archivo: bool,
}

/// Lo que cambia de una cuenta: cada campo `None` queda igual; `pixel: Some(None)` le quita el Pixel.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CambioCuenta {
    pub nombre: Option<String>,
    pub conectada: Option<bool>,
    pub pixel: Option<Option<RecursoId>>,
}

/// Por qué no se pudo guardar.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ErrorGuardar {
    /// Ya existe (una cuenta con ese id de la plataforma, un Pixel con ese id).
    #[error("ya existe")]
    Repetido,
    /// Lo que se nombra no existe en la empresa (la marca, la cuenta).
    #[error("no existe")]
    NoExiste,
    #[error(transparent)]
    Almacen(#[from] ErrorAlmacen),
}

/// Escribe cuentas y recursos, cada cambio con su fila de `anuncios.auditoria` en la misma transacción.
pub trait GuardarAnuncios: Send + Sync {
    /// Registra la cuenta (conectada) con su Pixel por defecto.
    fn crear_cuenta(
        &self,
        autor: &Autor,
        empresa: EmpresaId,
        cuenta: &NuevaCuenta,
        pixel: Option<RecursoId>,
    ) -> impl Future<Output = Result<CuentaAnunciosId, ErrorGuardar>> + Send;

    /// Cambia la cuenta; [`ErrorGuardar::NoExiste`] si no es de la empresa.
    fn cambiar_cuenta(
        &self,
        autor: &Autor,
        empresa: EmpresaId,
        cuenta: CuentaAnunciosId,
        cambio: &CambioCuenta,
    ) -> impl Future<Output = Result<(), ErrorGuardar>> + Send;

    /// Registra un recurso de la marca.
    fn crear_recurso(
        &self,
        autor: &Autor,
        empresa: EmpresaId,
        marca: MarcaId,
        recurso: &NuevoRecurso,
    ) -> impl Future<Output = Result<RecursoId, ErrorGuardar>> + Send;
}

/// Lee vistas de anuncios con la empresa fijada.
pub trait LeerAnuncios: Send + Sync {
    fn cuentas(
        &self,
        empresa: EmpresaId,
    ) -> impl Future<Output = Result<Vec<VistaCuenta>, ErrorAlmacen>> + Send;

    fn cuenta(
        &self,
        empresa: EmpresaId,
        cuenta: CuentaAnunciosId,
    ) -> impl Future<Output = Result<Option<VistaCuenta>, ErrorAlmacen>> + Send;

    /// Los recursos de una marca, del más nuevo al más viejo.
    fn recursos(
        &self,
        empresa: EmpresaId,
        marca: MarcaId,
    ) -> impl Future<Output = Result<Vec<VistaRecurso>, ErrorAlmacen>> + Send;

    fn recurso(
        &self,
        empresa: EmpresaId,
        recurso: RecursoId,
    ) -> impl Future<Output = Result<Option<VistaRecurso>, ErrorAlmacen>> + Send;

    /// Resuelve el Pixel explícito o predeterminado y su marca antes de encolar, sin pedir credenciales.
    fn pixel_de_registro(
        &self,
        empresa: EmpresaId,
        cuenta: CuentaAnunciosId,
        seleccion: Option<RecursoId>,
    ) -> impl Future<Output = Result<Option<(RecursoId, Option<MarcaId>)>, ErrorAlmacen>> + Send;

    /// El recurso si es un Pixel.
    fn pixel(
        &self,
        empresa: EmpresaId,
        recurso: RecursoId,
    ) -> impl Future<Output = Result<Option<PixelLeido>, ErrorAlmacen>> + Send;
}
