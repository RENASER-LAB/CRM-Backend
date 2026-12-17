//! Puertos de salida de las invitaciones (lado de los comandos): guardarlas, buscar la de un token, y las tres cosas de
//! afuera que hacen falta para mandarlas: la hora, el token y la cuenta de Keycloak y el correo. Los implementa
//! `usuarios-outbound`; en las pruebas, dobles en memoria con el mismo contrato (LSP).

use kernel::{Autor, EmpresaId, ErrorAlmacen, RolId, UsuarioId};
use std::future::Future;
use time::{Duration, OffsetDateTime};
use usuarios_domain::{Facultad, Invitacion, InvitacionId, Miembro, NuevaInvitacion, TopeDeCorreo};

/// Por qué no se pudo guardar un cambio de invitaciones.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ErrorGuardarInvitacion {
    #[error("la persona ya está en la empresa")]
    YaEsMiembro,
    #[error("ya hay una invitación pendiente para ese correo")]
    YaHayPendiente,
    #[error("el rol no existe en la empresa")]
    RolNoExiste,
    #[error("la invitación no existe en la empresa")]
    NoExiste,
    #[error("la invitación ya no está pendiente")]
    NoPendiente,
    /// Dar el rol de Administrador sin ser Administrador de la empresa ni admin-plataforma (issue #45).
    #[error("solo un Administrador da el rol de Administrador")]
    SoloAdministrador,
    /// Se pasó un tope contra el abuso del correo: no se guardó nada y no hay que mandar nada.
    #[error(transparent)]
    Tope(#[from] TopeDeCorreo),
    #[error(transparent)]
    Almacen(#[from] ErrorAlmacen),
}

/// Lo que hace falta para guardar una invitación nueva. El token va en claro solo hasta el almacén, que guarda su hash.
#[derive(Debug)]
pub struct AltaInvitacion<'a> {
    pub nueva: &'a NuevaInvitacion,
    pub rol: RolId,
    pub invitado_por: Option<UsuarioId>,
    pub token: &'a str,
    pub expira_en: OffsetDateTime,
    /// La hora del [`Reloj`] del caso de uso: la de creación y el extremo de la ventana de los topes de correo.
    pub ahora: OffsetDateTime,
    /// Lo que puede hacer quien invita con el rol de Administrador ([`Facultad::de`]).
    pub facultad: Facultad,
}

/// Lo que hace falta para reenviar una invitación. El token va en claro solo hasta el almacén, que guarda su hash.
#[derive(Debug)]
pub struct Reenvio<'a> {
    pub token: &'a str,
    pub expira_en: OffsetDateTime,
    /// La hora del [`Reloj`] del caso de uso: la del envío y el extremo de la espera mínima.
    pub ahora: OffsetDateTime,
    /// Lo que puede hacer quien reenvía con el rol de Administrador ([`Facultad::de`]).
    pub facultad: Facultad,
}

/// Una invitación guardada, con el nombre del rol y si es del sistema (lo necesita el correo y la vista).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InvitacionGuardada {
    pub invitacion: Invitacion,
    pub rol_nombre: String,
    pub rol_es_sistema: bool,
}

/// Escribir invitaciones. Cada método deja su fila de `usuarios.auditoria` en la MISMA transacción (013-R9). Ninguno
/// guarda el token: solo su hash.
pub trait GuardarInvitacion: Send + Sync {
    /// Crea la invitación pendiente y anota `invitar`. [`ErrorGuardarInvitacion::YaEsMiembro`] si ya es miembro,
    /// [`ErrorGuardarInvitacion::YaHayPendiente`] si ya hay una pendiente para ese correo en la empresa y
    /// [`ErrorGuardarInvitacion::RolNoExiste`] si el rol no es de la empresa. Dentro de la misma transacción: la regla del
    /// Administrador ([`Facultad::puede_cambiar_rol`], [`ErrorGuardarInvitacion::SoloAdministrador`]) y el tope de
    /// [`usuarios_domain::MAX_INVITACIONES_POR_VENTANA`] por empresa en [`usuarios_domain::VENTANA_DE_INVITACIONES`]
    /// ([`TopeDeCorreo::DemasiadasInvitaciones`]), que aguanta pedidos simultáneos.
    fn crear(
        &self,
        autor: &Autor,
        empresa: EmpresaId,
        alta: &AltaInvitacion<'_>,
    ) -> impl Future<Output = Result<InvitacionGuardada, ErrorGuardarInvitacion>> + Send;
    /// Cambia el token de una pendiente (vencida o no), le suma un envío y le renueva el plazo; el token anterior deja de
    /// servir. Anota `reenviar`. Solo si ya pasó [`usuarios_domain::ESPERA_ENTRE_ENVIOS`] desde el último envío
    /// ([`TopeDeCorreo::EnvioMuyReciente`]) y no se llegó a [`usuarios_domain::MAX_ENVIOS_POR_INVITACION`]
    /// ([`TopeDeCorreo::DemasiadosEnvios`]), contados a la hora `ahora` del [`Reloj`]; dos reenvíos a la vez no pasan los dos.
    /// Si el rol de la invitación es el de Administrador y la facultad no lo permite ([`Facultad::puede_cambiar_rol`]), con el
    /// rol que devuelve el mismo `UPDATE`: [`ErrorGuardarInvitacion::SoloAdministrador`] y no cambia nada.
    fn reenviar(
        &self,
        autor: &Autor,
        empresa: EmpresaId,
        id: InvitacionId,
        reenvio: &Reenvio<'_>,
    ) -> impl Future<Output = Result<InvitacionGuardada, ErrorGuardarInvitacion>> + Send;
    /// Deja la pendiente anulada, sin borrarla. Anota `anular`.
    fn anular(
        &self,
        autor: &Autor,
        empresa: EmpresaId,
        id: InvitacionId,
    ) -> impl Future<Output = Result<InvitacionGuardada, ErrorGuardarInvitacion>> + Send;
    /// En una transacción: pasa la invitación a aceptada solo si SIGUE pendiente y vigente en `ahora` (si dos pedidos
    /// compiten gana uno), crea la persona si es nueva (o reutiliza la existente) y su membresía con el rol de la
    /// invitación, y anota `aceptar` y `agregar`. El mismo `UPDATE` exige además que el hash guardado sea el del `token` con el
    /// que se acepta: si un reenvío cambió el token mientras tanto, el anterior ya no sirve de verdad.
    /// [`ErrorGuardarInvitacion::NoPendiente`] si ya no lo está.
    fn aceptar(
        &self,
        invitacion: &Invitacion,
        token: &str,
        ahora: OffsetDateTime,
    ) -> impl Future<Output = Result<Miembro, ErrorGuardarInvitacion>> + Send;
}

/// Buscar la invitación de un token, para aceptarla. La empresa todavía no se conoce: el adaptador la encuentra por el hash
/// del token (política de solo lectura `por_token`).
pub trait BuscarInvitacion: Send + Sync {
    /// La invitación cuyo token es ese, en cualquier estado; `None` si ningún hash coincide.
    fn por_token(&self, token: &str)
    -> impl Future<Output = Result<Option<Invitacion>, ErrorAlmacen>> + Send;
}

/// La hora, de afuera: el dominio y los casos de uso no la leen por su cuenta (ARCH-05).
pub trait Reloj: Send + Sync {
    fn ahora(&self) -> OffsetDateTime;
}

/// Genera tokens de un solo uso: 64 caracteres hexadecimales con 256 bits al azar. Quien lo implementa usa el generador del
/// sistema operativo.
pub trait GeneradorDeTokens: Send + Sync {
    fn nuevo(&self) -> String;
}

/// Por qué no se pudo preparar la cuenta de acceso.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ErrorCuentas {
    /// No hay cuenta de servicio configurada: con acceso por contraseña no se puede invitar.
    #[error("no hay cuenta de servicio de Keycloak configurada")]
    NoConfigurada,
    /// Keycloak no respondió, rechazó el pedido o respondió algo que no se entiende. El detalle va a las trazas.
    #[error("Keycloak no pudo preparar la cuenta")]
    NoDisponible,
}

/// La cuenta con contraseña de una persona invitada (D2): la crea en el proveedor de identidad y le hace llegar el correo
/// para que ponga contraseña y segundo factor.
pub trait CuentasDeAcceso: Send + Sync {
    /// Crea la cuenta (si ya existe con ese correo, la reutiliza) obligada a poner contraseña y segundo factor, y manda su
    /// correo, cuyo enlace vale `vigencia`. Repetirlo no duplica la cuenta: sirve para reenviar.
    fn preparar_cuenta(
        &self,
        correo: &str,
        nombre: &str,
        vigencia: Duration,
    ) -> impl Future<Output = Result<(), ErrorCuentas>> + Send;
}

/// Lo que lleva el correo de una invitación. El `token` va en claro porque es lo que la persona usa para aceptar.
#[derive(Debug)]
pub struct DatosDelCorreo<'a> {
    pub empresa: EmpresaId,
    pub invitacion: InvitacionId,
    pub envios: i32,
    pub correo: &'a str,
    pub nombre: &'a str,
    pub rol: &'a str,
    pub token: &'a str,
    pub expira_en: OffsetDateTime,
}

/// Por qué no se pudo encolar el correo.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("no se pudo encolar el correo de la invitación")]
pub struct ErrorCorreoInvitacion;

/// Mandar el correo de la invitación por el módulo de notificaciones (su cola no espera al servidor de correo).
pub trait EnviarInvitacion: Send + Sync {
    /// Encola el correo; es idempotente por invitación y número de envío.
    fn enviar(
        &self,
        datos: &DatosDelCorreo<'_>,
    ) -> impl Future<Output = Result<(), ErrorCorreoInvitacion>> + Send;
}
