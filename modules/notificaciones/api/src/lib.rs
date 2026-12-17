//! Lo único del módulo de notificaciones que otros módulos pueden usar: pedir que se avise por correo de un hecho del
//! CRM. Quien pide solo entrega los datos del hecho ([`Aviso`]); el texto del correo, la cola y el envío son de
//! notificaciones.

use kernel::{EmpresaId, ErrorAlmacen, UsuarioId};
use std::future::Future;
use time::OffsetDateTime;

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
    /// La IA de la empresa se detuvo: se acabó el cupo de su suscripción o venció su sesión (spec 014). Se le avisa a una
    /// persona de Coordinación de marketing; quien orquesta encola uno por persona. `desde` identifica el corte: el mismo
    /// corte no se avisa dos veces.
    IaSinCupo {
        empresa: EmpresaId,
        empresa_nombre: String,
        usuario: UsuarioId,
        correo: String,
        nombre: String,
        motivo: MotivoIaSinCupo,
        desde: OffsetDateTime,
        vuelve_en: Option<OffsetDateTime>,
    },
    /// Alguien con permiso invitó a una persona a una empresa (spec 013, pieza B). El correo lleva el enlace con el token de
    /// un solo uso. `envio` cuenta las veces que se mandó (1 al invitar, +1 por cada reenvío): el mismo envío de la misma
    /// invitación no se encola dos veces, y un reenvío sí (lleva un token nuevo).
    InvitacionAEmpresa {
        empresa: EmpresaId,
        empresa_nombre: String,
        /// El id de la invitación, como texto: solo sirve para armar la clave idempotente.
        invitacion: String,
        envio: u32,
        correo: String,
        nombre: String,
        rol: String,
        /// La dirección completa que la persona abre para aceptar, con el token.
        enlace: String,
        vence_en: OffsetDateTime,
    },
}

/// Por qué se detuvo la IA de una empresa. Lo usa [`Aviso::IaSinCupo`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MotivoIaSinCupo {
    /// Se acabó el cupo de la suscripción; vuelve cuando se renueva.
    SinCupo,
    /// Venció la sesión de la cuenta: hay que volver a conectarla.
    SesionVencida,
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
