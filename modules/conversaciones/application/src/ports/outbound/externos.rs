//! Puertos de salida hacia afuera del módulo: otros módulos por su API pública (empresas, usuarios y contactos) y el reloj.
//! Los comparten los dos lados.

use kernel::{ContactoId, EmpresaId, ErrorAlmacen, MarcasVisibles, UsuarioId};
use std::future::Future;
use time::OffsetDateTime;

/// Estado de una empresa visto desde chats. Lo trae un adaptador que le pregunta al módulo de empresas por su API.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EstadoEmpresa {
    Activa,
    Suspendida,
}

/// Preguntar por una empresa sin depender de su módulo (DIP). La usan comandos, consultas y la recepción.
pub trait ConsultaEmpresa: Send + Sync {
    fn estado(
        &self,
        empresa: EmpresaId,
    ) -> impl Future<Output = Result<Option<EstadoEmpresa>, ErrorAlmacen>> + Send;
}

/// Preguntar por las personas del equipo sin depender del módulo de usuarios (DIP).
pub trait ConsultaAsesores: Send + Sync {
    /// Las personas del equipo de la empresa que pueden atender chats (activas, con `chats:atender`), por nombre.
    fn asesores(
        &self,
        empresa: EmpresaId,
    ) -> impl Future<Output = Result<Vec<(UsuarioId, String)>, ErrorAlmacen>> + Send;

    /// ¿Es una persona del equipo de la empresa que puede atender chats? Tiene que tener una membresía activa con el
    /// permiso `chats:atender`.
    fn es_asesor(
        &self,
        empresa: EmpresaId,
        persona: UsuarioId,
    ) -> impl Future<Output = Result<bool, ErrorAlmacen>> + Send;
}

/// Saber qué marcas de una empresa ve una persona (spec 019 y 028, ABAC) sin depender del módulo de usuarios (DIP). La usan las
/// consultas y los comandos del equipo para ocultar (404) lo que tiene una marca que la persona no ve.
pub trait LeerMarcasVisibles: Send + Sync {
    /// Las marcas que ve esa persona: todas, o solo las que le asignaron y siguen activas. Quien no es de la empresa no ve ninguna.
    fn marcas_visibles(
        &self,
        empresa: EmpresaId,
        usuario: UsuarioId,
    ) -> impl Future<Output = Result<MarcasVisibles, ErrorAlmacen>> + Send;

    /// Lo mismo de varias personas en UNA sola pregunta (issue #49): una pareja por cada persona pedida. La usa la lista de
    /// asesores de un chat, que antes preguntaba una vez por asesor.
    fn marcas_visibles_de(
        &self,
        empresa: EmpresaId,
        usuarios: &[UsuarioId],
    ) -> impl Future<Output = Result<Vec<(UsuarioId, MarcasVisibles)>, ErrorAlmacen>> + Send;
}

/// El contacto de un chat, como lo ve este módulo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContactoDelChat {
    pub id: ContactoId,
    pub nombre: Option<String>,
    pub telefono: Option<String>,
}

/// Por qué no se pudo buscar o crear el contacto.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ErrorContacto {
    #[error("el teléfono no es un número E.164")]
    TelefonoInvalido,
    #[error("la empresa no existe")]
    EmpresaNoExiste,
    #[error("la empresa está suspendida")]
    EmpresaSuspendida,
    #[error(transparent)]
    Almacen(#[from] ErrorAlmacen),
}

/// Buscar o crear el contacto de un teléfono (lo implementa un adaptador sobre `contactos-api`).
pub trait ContactosDelChat: Send + Sync {
    /// El contacto de la empresa con ese teléfono; si no hay, lo crea. Idempotente.
    fn buscar_o_crear(
        &self,
        empresa: EmpresaId,
        telefono: &str,
    ) -> impl Future<Output = Result<ContactoDelChat, ErrorContacto>> + Send;
}

/// La hora, por un puerto: el dominio y los casos de uso no la toman por su cuenta (ARCH-05) y las pruebas la fijan.
pub trait Reloj: Send + Sync {
    /// La hora de ahora.
    fn ahora(&self) -> OffsetDateTime;
}
