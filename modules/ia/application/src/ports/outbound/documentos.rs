//! Puertos de salida de los documentos de la biblioteca (spec 025), partidos por intención (ISP) y por lado (CQRS ligero,
//! `arquitectura.md` §8): comandos (`GuardarDocumento`, `GuardarRolesDocumento`, `ColaDeEmbeddings`), consultas
//! (`LeerDocumentos`, `BuscarSimilares`) y lo que se pregunta a otros módulos (`EmpresasDeDocumentos`, `RolesDeDocumentos`).
//! Los implementa `ia-outbound`; en las pruebas, dobles con el mismo contrato (LSP).

use ia_api::FragmentoSimilar;
use ia_domain::{
    DocumentoId, Embedding, EstadoDocumento, MotivoFalloDocumento, NuevoDocumento, RolesDocumento,
};
use kernel::{Autor, EmpresaId, ErrorAlmacen, Limite, MarcaId, RolId, UsuarioId};
use std::future::Future;
use time::OffsetDateTime;

/// Lo que pasó al subir un documento.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResultadoSubida {
    /// Se creó con sus fragmentos, sus roles y su auditoría.
    Creado(DocumentoId),
    /// Ya había uno con ese `origen` en la empresa: no se cambió nada (idempotente, 025-R1).
    YaExistia(DocumentoId),
    /// La empresa ya tiene el máximo de documentos (025-R12): no se guardó nada.
    TopeAlcanzado,
}

/// El estado de un documento y si le quedan fragmentos sin vector: lo que necesitan los comandos de estado.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EstadoActual {
    pub estado: EstadoDocumento,
    pub quedan_pendientes: bool,
}

/// Guardar documentos y cambiar su estado.
pub trait GuardarDocumento: Send + Sync {
    /// Crea el documento `procesando` con sus fragmentos en orden, sus roles y su fila de auditoría en **una** transacción.
    /// Si ya existe uno con el mismo `origen` en la empresa devuelve ese y no cambia nada; si la empresa llegó al tope de
    /// documentos, no guarda nada.
    fn subir(
        &self,
        empresa: EmpresaId,
        documento: &NuevoDocumento,
        roles: &RolesDocumento,
        autor: &Autor,
    ) -> impl Future<Output = Result<ResultadoSubida, ErrorAlmacen>> + Send;

    /// El estado del documento en la empresa, o `None` si no existe (o es de otra empresa).
    fn estado_actual(
        &self,
        empresa: EmpresaId,
        documento: DocumentoId,
    ) -> impl Future<Output = Result<Option<EstadoActual>, ErrorAlmacen>> + Send;

    /// Pasa el documento de `antes` a `despues` con su auditoría (`accion`), solo si sigue en `antes`; devuelve si cambió.
    /// Al pasar a `procesando` vuelve los intentos a cero y borra el motivo del fallo.
    fn cambiar_estado(
        &self,
        empresa: EmpresaId,
        documento: DocumentoId,
        antes: EstadoDocumento,
        despues: EstadoDocumento,
        accion: &'static str,
        autor: &Autor,
    ) -> impl Future<Output = Result<bool, ErrorAlmacen>> + Send;
}

/// Reemplazar los roles que reciben un documento.
pub trait GuardarRolesDocumento: Send + Sync {
    /// Deja exactamente `roles` (vacío: nadie) y anota los que se quitaron y agregaron, en una transacción. Devuelve
    /// `false` si el documento no existe en la empresa.
    fn reemplazar_roles(
        &self,
        empresa: EmpresaId,
        documento: DocumentoId,
        roles: &RolesDocumento,
        autor: &Autor,
    ) -> impl Future<Output = Result<bool, ErrorAlmacen>> + Send;
}

/// La versión del documento al tomarlo y el vencimiento que confirmó el almacén.
/// El trabajador los devuelve juntos para descartar respuestas de un lote anterior.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ArriendoVectores {
    pub version: i64,
    pub vence: OffsetDateTime,
}

/// Un documento que espera vectores, ya arrendado por el trabajador, con un lote de sus fragmentos sin vector.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LotePendiente {
    pub arriendo: ArriendoVectores,
    pub empresa: EmpresaId,
    pub documento: DocumentoId,
    pub marca: Option<MarcaId>,
    /// Cuántos intentos fallidos lleva: decide la espera del siguiente.
    pub intentos: i16,
    /// `(orden, texto)` de cada fragmento sin vector, en orden.
    pub fragmentos: Vec<(i32, String)>,
}

/// La cola del trabajador de vectores (comandos). Cada operación es una transacción corta (ARCH-06).
pub trait ColaDeEmbeddings: Send + Sync {
    /// Toma un documento `procesando` de cualquier empresa cuya hora de intento llegó (o sin hora), lo arrienda hasta
    /// `arrendar_hasta` para que otro trabajador no lo tome, y devuelve hasta `max_fragmentos` de sus fragmentos sin vector.
    /// `None` si no hay nada que hacer.
    fn tomar(
        &self,
        ahora: OffsetDateTime,
        arrendar_hasta: OffsetDateTime,
        max_fragmentos: u16,
    ) -> impl Future<Output = Result<Option<LotePendiente>, ErrorAlmacen>> + Send;

    /// Guarda los vectores (solo donde todavía no hay) con el modelo con que se calcularon. Si ya no quedan fragmentos sin
    /// vector y el documento sigue `procesando`, lo pasa a `listo`. Devuelve si quedó `listo`, o `None` si perdió el arriendo.
    fn guardar_vectores(
        &self,
        empresa: EmpresaId,
        documento: DocumentoId,
        arriendo: ArriendoVectores,
        modelo: &str,
        vectores: &[(i32, Embedding)],
    ) -> impl Future<Output = Result<Option<bool>, ErrorAlmacen>> + Send;

    /// Anota un intento fallido con su motivo y la hora del siguiente. Al llegar a `max_intentos` el documento queda
    /// `fallido` (025-R4). Devuelve `false` si perdió el arriendo y no cambió nada.
    fn registrar_fallo(
        &self,
        empresa: EmpresaId,
        documento: DocumentoId,
        arriendo: ArriendoVectores,
        motivo: MotivoFalloDocumento,
        siguiente_intento: OffsetDateTime,
        max_intentos: i16,
    ) -> impl Future<Output = Result<bool, ErrorAlmacen>> + Send;
}

/// Un documento tal como se muestra: sin su texto, con cuántos fragmentos tiene y cuántos ya tienen vector.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DocumentoVista {
    pub id: DocumentoId,
    pub titulo: String,
    pub origen: String,
    pub tema: Option<String>,
    pub marca: Option<MarcaId>,
    pub estado: EstadoDocumento,
    pub motivo_fallo: Option<MotivoFalloDocumento>,
    pub intentos: i16,
    pub fragmentos: i64,
    pub con_vector: i64,
    pub roles: Vec<RolId>,
    pub creado_en: OffsetDateTime,
}

/// Leer documentos (consulta).
pub trait LeerDocumentos: Send + Sync {
    /// Hasta `limite + 1` documentos de la empresa ordenados por id, después de `despues`.
    fn listar(
        &self,
        empresa: EmpresaId,
        despues: Option<DocumentoId>,
        limite: Limite,
    ) -> impl Future<Output = Result<Vec<DocumentoVista>, ErrorAlmacen>> + Send;

    /// Un documento de la empresa con sus roles, o `None`.
    fn ver(
        &self,
        empresa: EmpresaId,
        documento: DocumentoId,
    ) -> impl Future<Output = Result<Option<DocumentoVista>, ErrorAlmacen>> + Send;
}

/// Lo que filtra una búsqueda por similitud: todo va en la misma consulta a la base (025-R7).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FiltroSimilitud {
    /// El rol de quien recibe: solo documentos que se entregan a ese rol.
    pub rol: RolId,
    /// Con marca: los comunes y los de esa marca. Sin marca: solo los comunes.
    pub marca: Option<MarcaId>,
    /// El modelo vigente de la ruta: solo fragmentos calculados con él (025-R14).
    pub modelo: String,
    /// Cuántos como máximo (1 a 20).
    pub k: u16,
}

/// Buscar por similitud (consulta).
pub trait BuscarSimilares: Send + Sync {
    /// Los fragmentos más cercanos a `pregunta` (distancia coseno) de documentos `listo` de la empresa que pasan el filtro.
    fn buscar(
        &self,
        empresa: EmpresaId,
        filtro: &FiltroSimilitud,
        pregunta: &Embedding,
    ) -> impl Future<Output = Result<Vec<FragmentoSimilar>, ErrorAlmacen>> + Send;
}

/// Lo que los documentos preguntan al módulo de empresas: si la empresa existe y está activa, y si una marca es suya.
pub trait EmpresasDeDocumentos: Send + Sync {
    /// `Some(true)` si está activa, `Some(false)` si está suspendida, `None` si no existe.
    fn activa(&self, empresa: EmpresaId) -> impl Future<Output = Result<Option<bool>, ErrorAlmacen>> + Send;

    /// ¿La marca es de la empresa?
    fn marca_es_de(
        &self,
        empresa: EmpresaId,
        marca: MarcaId,
    ) -> impl Future<Output = Result<bool, ErrorAlmacen>> + Send;
}

/// Lo que los documentos preguntan al módulo de usuarios: los roles de la empresa y el rol activo de una persona.
pub trait RolesDeDocumentos: Send + Sync {
    /// Los ids de los roles de la empresa.
    fn ids_de_roles(
        &self,
        empresa: EmpresaId,
    ) -> impl Future<Output = Result<Vec<RolId>, ErrorAlmacen>> + Send;

    /// El rol de la persona en la empresa si su membresía está activa.
    fn rol_activo(
        &self,
        empresa: EmpresaId,
        usuario: UsuarioId,
    ) -> impl Future<Output = Result<Option<RolId>, ErrorAlmacen>> + Send;
}
