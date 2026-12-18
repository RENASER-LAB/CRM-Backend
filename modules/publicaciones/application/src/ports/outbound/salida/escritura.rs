//! El lado de los comandos de aprobar y publicar (spec 023): cargar lo que hace falta para decidir, decidir en una sola
//! transacción corta (ARCH-06), fijar, cancelar y reintentar destinos, cambiar las reglas y saber si un comando ya se hizo en el
//! mismo pedido (023-R15). Cada operación que cambia algo recibe su [`EventoAuditoria`] y lo guarda en la MISMA transacción
//! (023-R9). Lo implementa `publicaciones-outbound`; lo usan los casos de uso de `use_cases::salida`.

use crate::ports::outbound::{DestinoId, PublicacionId};
use kernel::{CanalId, EmpresaId, ErrorAlmacen, EventoAuditoria, MarcaId, UsuarioId};
use publicaciones_domain::{Estado, EstadoDestino, Nota, ReglasAprobacion, Ubicacion};
use std::future::Future;
use time::OffsetDateTime;

/// Un destino tal como está guardado.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DestinoGuardado {
    pub id: DestinoId,
    pub canal: CanalId,
    pub ubicacion: Ubicacion,
    pub estado: EstadoDestino,
    pub programada_para: Option<OffsetDateTime>,
}

/// Lo que hace falta para decidir sobre una publicación: su estado, su marca, lo que se valida para salir y sus destinos.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PiezaParaDecidir {
    pub estado: Estado,
    pub autor: UsuarioId,
    pub marca: MarcaId,
    /// Uno de los cinco de la base (`carrusel`, `imagen`, `flyer`, `leads`, `reel`).
    pub formato: String,
    pub titulo: String,
    pub texto: String,
    pub hashtags: usize,
    /// Por lámina, en orden, si ya tiene imagen.
    pub laminas_con_imagen: Vec<bool>,
    /// Cuándo quedó por aprobar (la `enviada_en` de la revisión).
    pub enviada_a_aprobar_en: Option<OffsetDateTime>,
    pub destinos: Vec<DestinoGuardado>,
}

/// Cargar lo que hace falta para decidir.
pub trait CargarSalida: Send + Sync {
    /// La pieza con sus destinos; `None` si no existe en la empresa.
    fn pieza(
        &self,
        empresa: EmpresaId,
        publicacion: PublicacionId,
    ) -> impl Future<Output = Result<Option<PiezaParaDecidir>, ErrorAlmacen>> + Send;

    /// Las reglas de aprobación de la empresa (sin filas, las iniciales).
    fn reglas(
        &self,
        empresa: EmpresaId,
    ) -> impl Future<Output = Result<ReglasAprobacion, ErrorAlmacen>> + Send;
}

/// La revisión que deja Coordinación: quién, cuándo se envió y cuándo decidió.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RevisionNueva {
    pub revisor: UsuarioId,
    pub enviada_en: OffsetDateTime,
    pub decidida_en: OffsetDateTime,
}

/// Aprobar: `por_aprobar → aprobada`, la revisión (vacía si sale directo sin Coordinación, P1-A), los destinos que se quitan y la
/// hora a la que salen los que quedan.
#[derive(Debug, Clone)]
pub struct Aprobacion {
    pub empresa: EmpresaId,
    pub publicacion: PublicacionId,
    pub revision: Option<RevisionNueva>,
    pub quitar: Vec<DestinoId>,
    /// Los destinos que pasaron la validación para esta decisión, en el orden en que se cargaron.
    pub validados: Vec<DestinoId>,
    pub programada_para: OffsetDateTime,
    pub auditoria: EventoAuditoria,
}

impl Aprobacion {
    /// Confirma que nadie cambió los destinos entre validar la pieza y tomar el bloqueo de la publicación.
    pub fn destinos_coinciden(&self, actuales: &[DestinoGuardado]) -> bool {
        !self.validados.is_empty()
            && actuales
                .iter()
                .filter(|d| d.estado == EstadoDestino::Programada)
                .map(|d| d.id)
                .eq(self.validados.iter().copied())
    }
}

/// Devolver: `por_aprobar → con_cambios`, la revisión con su nota, y los destinos que aún no salieron pasan a cancelada.
#[derive(Debug, Clone)]
pub struct Devolucion {
    pub empresa: EmpresaId,
    pub publicacion: PublicacionId,
    pub revision: RevisionNueva,
    pub nota: Nota,
    pub auditoria: EventoAuditoria,
}

/// Por qué no se pudo decidir.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ErrorDecidir {
    /// Otra decisión llegó antes (la publicación ya no estaba por aprobar, o ya había una revisión de ese envío): gana una.
    #[error("la publicación ya fue decidida")]
    YaDecidida,
    #[error("los destinos cambiaron durante la aprobación")]
    DestinosCambiados,
    #[error(transparent)]
    Almacen(#[from] ErrorAlmacen),
}

/// Decidir sobre una publicación, cada decisión en una sola transacción corta.
pub trait DecidirPublicacion: Send + Sync {
    /// Aprueba solo si en la base seguía por aprobar; devuelve los destinos como quedaron.
    fn aprobar(
        &self,
        aprobacion: Aprobacion,
    ) -> impl Future<Output = Result<Vec<DestinoGuardado>, ErrorDecidir>> + Send;

    /// Devuelve solo si en la base seguía por aprobar; devuelve los destinos como quedaron.
    fn devolver(
        &self,
        devolucion: Devolucion,
    ) -> impl Future<Output = Result<Vec<DestinoGuardado>, ErrorDecidir>> + Send;
}

/// Un destino pedido: canal y ubicación.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DestinoPedido {
    pub canal: CanalId,
    pub ubicacion: Ubicacion,
}

/// Fijar los destinos de una publicación que aún no se aprueba: los pedidos quedan programados a `programada_para` y los
/// programados que no se piden, cancelados (P2-A).
#[derive(Debug, Clone)]
pub struct FijarDestinos {
    pub empresa: EmpresaId,
    pub publicacion: PublicacionId,
    pub destinos: Vec<DestinoPedido>,
    pub programada_para: OffsetDateTime,
    pub auditoria: EventoAuditoria,
}

/// Por qué no se pudo cambiar un destino.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ErrorDestinos {
    /// La publicación ya no está en un estado que lo admite (alguien la decidió a la vez).
    #[error("la publicación está en «{0}»")]
    EstadoDePublicacion(&'static str),
    /// El destino ya no está en el estado del que partía (otro cambio llegó antes).
    #[error("el destino cambió mientras tanto")]
    Cambiado,
    #[error(transparent)]
    Almacen(#[from] ErrorAlmacen),
}

/// Mover un destino de `desde` a `hacia` (y a `programada_para`, si se da). Lo usan cancelar y reintentar a mano.
#[derive(Debug, Clone)]
pub struct Movimiento {
    pub empresa: EmpresaId,
    pub publicacion: PublicacionId,
    pub destino: DestinoId,
    pub desde: EstadoDestino,
    pub hacia: EstadoDestino,
    pub programada_para: Option<OffsetDateTime>,
    pub auditoria: EventoAuditoria,
}

/// Cambiar destinos, cada operación en su transacción corta y con su auditoría.
pub trait GuardarDestinos: Send + Sync {
    /// Fija los destinos solo si la publicación sigue por aprobar o con cambios; devuelve todos sus destinos.
    fn fijar(
        &self,
        f: FijarDestinos,
    ) -> impl Future<Output = Result<Vec<DestinoGuardado>, ErrorDestinos>> + Send;

    /// Aplica el [`Movimiento`] solo si el destino seguía en `desde`. Volver a `programada` (reintentar a mano) además pone en
    /// cero los intentos y borra el error.
    fn mover(&self, m: Movimiento) -> impl Future<Output = Result<DestinoGuardado, ErrorDestinos>> + Send;
}

/// Cambiar las reglas de aprobación de la empresa. Repetir el mismo valor no modifica la regla.
pub trait GuardarReglasAprobacion: Send + Sync {
    /// Si el cliente identificó el pedido, recuerda la operación sin escribir la regla que ya tenía ese valor.
    fn registrar_sin_cambio(
        &self,
        evento: EventoAuditoria,
    ) -> impl Future<Output = Result<(), ErrorAlmacen>> + Send;

    /// Si el formato pasa siempre por Coordinación.
    fn fijar_formato(
        &self,
        empresa: EmpresaId,
        formato: &'static str,
        requiere: bool,
        auditoria: EventoAuditoria,
    ) -> impl Future<Output = Result<(), ErrorAlmacen>> + Send;

    /// El interruptor «Revisar todo» (P16-A).
    fn fijar_revisar_todo(
        &self,
        empresa: EmpresaId,
        activo: bool,
        auditoria: EventoAuditoria,
    ) -> impl Future<Output = Result<(), ErrorAlmacen>> + Send;
}

/// Saber si un comando ya se hizo en el pedido en curso (mismo `x-request-id`): repetirlo no repite su efecto (023-R15).
pub trait ComandoRepetido: Send + Sync {
    /// Verdadero si la auditoría ya tiene `accion` sobre `entidad` con el id del pedido en curso.
    fn ya_hecho(
        &self,
        empresa: EmpresaId,
        accion: &'static str,
        entidad: uuid::Uuid,
    ) -> impl Future<Output = Result<bool, ErrorAlmacen>> + Send;
}
