//! Puertos de salida de identidad (ISP: uno por intención). Los implementa `identidad-outbound`.

use identidad_domain::DatosToken;
use kernel::{ErrorAlmacen, Membresia, UsuarioId};
use std::future::Future;

/// La introspección no pudo responder: Keycloak caído, lento o con una respuesta que no se entiende. El pedido se
/// rechaza como «no disponible», nunca se deja pasar (FR-008).
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("no se pudo validar el token con el proveedor de identidad: {0}")]
pub struct ErrorIntrospeccion(pub String);

/// Le pregunta al proveedor de identidad qué sabe de un token (RFC 7662). Un token vencido o revocado no es error:
/// vuelve con `activo = false`.
pub trait IntrospeccionTokens: Send + Sync {
    fn introspectar(
        &self,
        token: &str,
    ) -> impl Future<Output = Result<DatosToken, ErrorIntrospeccion>> + Send;
}

/// Enlaces entre cuentas de Keycloak (emisor y sujeto) y personas del CRM.
pub trait Identidades: Send + Sync {
    /// La persona enlazada a esa cuenta, si ya entró antes.
    fn persona_de(
        &self,
        emisor: &str,
        sujeto: &str,
    ) -> impl Future<Output = Result<Option<UsuarioId>, ErrorAlmacen>> + Send;
    /// Enlaza la cuenta a la persona y devuelve la persona enlazada. Si dos pedidos lo hacen a la vez, ambos ven el
    /// mismo enlace (idempotente). `None` si la persona ya está enlazada a otra cuenta: una persona, una cuenta.
    fn enlazar(
        &self,
        emisor: &str,
        sujeto: &str,
        persona: UsuarioId,
    ) -> impl Future<Output = Result<Option<UsuarioId>, ErrorAlmacen>> + Send;
}

/// Lo que identidad necesita saber de las personas del CRM. Lo implementa un adaptador sobre la API de usuarios.
pub trait PersonasDelCrm: Send + Sync {
    /// La persona activa con ese correo (en minúsculas), si existe.
    fn por_correo(
        &self,
        correo: &str,
    ) -> impl Future<Output = Result<Option<UsuarioId>, ErrorAlmacen>> + Send;
    /// Sus membresías en todas sus empresas; ninguna si la persona está bloqueada.
    fn membresias(
        &self,
        persona: UsuarioId,
    ) -> impl Future<Output = Result<Vec<Membresia>, ErrorAlmacen>> + Send;
}
