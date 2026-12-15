//! Lo único del módulo de notificaciones que otros módulos pueden usar: pedir que se avise por correo de un hecho del
//! CRM. Quien pide solo entrega los datos del hecho ([`Aviso`]); el texto del correo, la cola y el envío son de
//! notificaciones.

use kernel::{EmpresaId, ErrorAlmacen, UsuarioId};
use std::future::Future;

/// Un hecho del CRM del que hay que avisar por correo, con los datos que hacen falta para redactarlo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Aviso {
    /// Alguien con permiso agregó a una persona a una empresa. Se le avisa a esa persona, una sola vez por empresa.
    PersonaAgregadaAEmpresa {
        empresa: EmpresaId,
        empresa_nombre: String,
        usuario: UsuarioId,
        correo: String,
        nombre: String,
        rol: String,
    },
}

/// Si el aviso quedó en la cola o ya estaba de antes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Encolado {
    /// Se guardó un envío nuevo.
    Nuevo,
    /// Ese mismo hecho ya se había encolado: no se duplicó nada (idempotente).
    YaEstaba,
}

/// Por qué no se pudo encolar un aviso.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ErrorEncolar {
    /// Un dato del aviso no sirve (por ejemplo, un correo mal escrito): reintentar no lo arregla.
    #[error("el aviso no es válido: {0}")]
    Invalido(String),
    /// La cola no respondió: se puede reintentar.
    #[error(transparent)]
    Almacen(#[from] ErrorAlmacen),
}

/// Encola avisos por correo. La implementa el caso de uso de notificaciones y la conecta `apps/api`; encolar nunca espera
/// al servidor de correo.
pub trait EncolarAviso: Send + Sync {
    /// Guarda el aviso en la cola con su propia transacción. Es idempotente: el mismo hecho dos veces deja un solo envío.
    fn encolar(&self, aviso: Aviso) -> impl Future<Output = Result<Encolado, ErrorEncolar>> + Send;
}
