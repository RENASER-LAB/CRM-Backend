//! Los comandos de invitaciones: validan con el dominio, guardan por el puerto de escritura y, fuera de toda transacción,
//! preparan la cuenta de Keycloak y encolan el correo (ARCH-06: nunca se espera a un servicio externo con una transacción
//! abierta). Toda escritura exige que la empresa exista y esté activa y el permiso `invitaciones:manejar`.

use super::error::ErrorInvitaciones;
use crate::ports::inbound::{ComandosInvitaciones, InvitarPersona};
use crate::ports::outbound::{
    AltaInvitacion, BuscarInvitacion, ConsultaEmpresa, CuentasDeAcceso, DatosDelCorreo, EnviarInvitacion,
    ErrorCuentas, EstadoEmpresa, GeneradorDeTokens, GuardarInvitacion, InvitacionGuardada, Reenvio, Reloj,
};
use crate::vista::{AceptadaVista, InvitacionVista, MiembroVista, RolVista};
use kernel::{Acceso, Actor, Autor, EmpresaId, Permiso};
use usuarios_domain::{
    AccesoInvitado, Facultad, Invitacion, InvitacionId, NuevaInvitacion, VIGENCIA_INVITACION,
};

/// El largo máximo de un token que se acepta mirar: el que genera el sistema mide 64; uno más largo no puede ser de nadie.
const TOPE_TOKEN: usize = 128;

/// Los comandos, genéricos sobre sus seis dependencias (DIP): el almacén, la búsqueda por token, la consulta a empresas, la
/// hora, el generador de tokens y las dos cosas de afuera (la cuenta de Keycloak y el correo).
pub struct ServicioComandosInvitaciones<A, B, E, R, G, C, N> {
    almacen: A,
    busqueda: B,
    empresas: E,
    reloj: R,
    tokens: G,
    cuentas: C,
    correo: N,
}

impl<A, B, E, R, G, C, N> ServicioComandosInvitaciones<A, B, E, R, G, C, N> {
    /// Arma el servicio con sus siete dependencias, en el orden de los parámetros del tipo; las compone `apps/api` con los
    /// adaptadores de `usuarios-outbound` (en las pruebas, con dobles) y las usan [`ComandosInvitaciones`] y sus casos de uso.
    pub fn nuevo(almacen: A, busqueda: B, empresas: E, reloj: R, tokens: G, cuentas: C, correo: N) -> Self {
        Self {
            almacen,
            busqueda,
            empresas,
            reloj,
            tokens,
            cuentas,
            correo,
        }
    }
}

/// La vista de una invitación guardada, con el estado visible a esa hora.
fn vista(g: &InvitacionGuardada, ahora: time::OffsetDateTime) -> InvitacionVista {
    let i = &g.invitacion;
    InvitacionVista {
        id: i.id,
        correo: i.correo.como_texto().to_owned(),
        nombre: i.nombre.como_texto().to_owned(),
        rol: RolVista {
            id: i.rol,
            nombre: g.rol_nombre.clone(),
            es_sistema: g.rol_es_sistema,
        },
        acceso: i.acceso.como_texto(),
        estado: i.estado_en(ahora).como_texto(),
        envios: i.envios,
        invitado_por: i.invitado_por,
        expira_en: i.expira_en,
        creado_en: i.creado_en,
    }
}

impl<A, B, E, R, G, C, N> ServicioComandosInvitaciones<A, B, E, R, G, C, N>
where
    E: ConsultaEmpresa,
    R: Reloj,
    G: GeneradorDeTokens,
    C: CuentasDeAcceso,
    N: EnviarInvitacion,
{
    /// Para cambiar algo: el actor tiene `invitaciones:manejar` ([`Actor::puede`]) y la empresa está activa. Otro miembro
    /// recibe «sin permiso»; quien no la ve, «no existe»; una empresa suspendida no admite cambios. Cada negación queda en
    /// las trazas con [`Acceso::registrar`].
    async fn exigir(&self, actor: &Actor, empresa: EmpresaId) -> Result<(), ErrorInvitaciones> {
        let estado = self
            .empresas
            .estado(empresa)
            .await?
            .ok_or(ErrorInvitaciones::EmpresaNoExiste)?;
        match actor
            .puede(
                empresa,
                Permiso::InvitacionesManejar,
                estado == EstadoEmpresa::Activa,
            )
            .registrar(actor, Some(empresa))
        {
            Acceso::Oculto => Err(ErrorInvitaciones::EmpresaNoExiste),
            Acceso::SinPermiso => Err(ErrorInvitaciones::SinPermiso),
            Acceso::Permitido if estado == EstadoEmpresa::Suspendida => {
                Err(ErrorInvitaciones::EmpresaSuspendida)
            }
            Acceso::Permitido => Ok(()),
        }
    }

    /// Lo que sale después de guardar, fuera de toda transacción: la cuenta de Keycloak si entra con contraseña
    /// ([`CuentasDeAcceso::preparar_cuenta`], idempotente) y el correo con el enlace ([`EnviarInvitacion::enviar`]). Si algo
    /// falla, la invitación ya está guardada y pendiente: se devuelve [`ErrorInvitaciones::EnvioFallido`] (o
    /// `CuentasNoConfiguradas`) y «reenviar» lo repite sin duplicar nada.
    async fn mandar(&self, g: &InvitacionGuardada, token: &str) -> Result<(), ErrorInvitaciones> {
        let i = &g.invitacion;
        if i.acceso == AccesoInvitado::Contrasena {
            self.cuentas
                .preparar_cuenta(i.correo.como_texto(), i.nombre.como_texto(), VIGENCIA_INVITACION)
                .await
                .map_err(|e| match e {
                    ErrorCuentas::NoConfigurada => ErrorInvitaciones::CuentasNoConfiguradas,
                    ErrorCuentas::NoDisponible => ErrorInvitaciones::EnvioFallido,
                })?;
        }
        self.correo
            .enviar(&DatosDelCorreo {
                empresa: i.empresa,
                invitacion: i.id,
                envios: i.envios,
                correo: i.correo.como_texto(),
                nombre: i.nombre.como_texto(),
                rol: &g.rol_nombre,
                token,
                expira_en: i.expira_en,
            })
            .await
            .map_err(|_| ErrorInvitaciones::EnvioFallido)
    }
}

impl<A, B, E, R, G, C, N> ComandosInvitaciones for ServicioComandosInvitaciones<A, B, E, R, G, C, N>
where
    A: GuardarInvitacion,
    B: BuscarInvitacion,
    E: ConsultaEmpresa,
    R: Reloj,
    G: GeneradorDeTokens,
    C: CuentasDeAcceso,
    N: EnviarInvitacion,
{
    /// Primero el permiso ([`Self::exigir`]), después los datos ([`NuevaInvitacion::validar`]): a quien no tiene permiso no
    /// se le dice nada de los datos. Guarda con [`GuardarInvitacion::crear`] (con su auditoría), que además aplica la
    /// [`Facultad`] del actor (el rol de Administrador, issue #45) y los topes de correo, y recién entonces manda con
    /// [`Self::mandar`]: si el almacén negó algo, no sale ni correo ni cuenta de Keycloak.
    async fn invitar(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        d: InvitarPersona,
    ) -> Result<InvitacionVista, ErrorInvitaciones> {
        self.exigir(actor, empresa).await?;
        let nueva = NuevaInvitacion::validar(&d.correo, &d.nombre, &d.acceso)?;
        let ahora = self.reloj.ahora();
        let token = self.tokens.nuevo();
        let guardada = self
            .almacen
            .crear(
                &Autor::equipo(actor),
                empresa,
                &AltaInvitacion {
                    nueva: &nueva,
                    rol: d.rol_id,
                    invitado_por: actor.usuario,
                    token: &token,
                    expira_en: Invitacion::vence_desde(ahora),
                    ahora,
                    facultad: Facultad::de(actor, empresa),
                },
            )
            .await?;
        self.mandar(&guardada, &token).await?;
        Ok(vista(&guardada, ahora))
    }

    /// Con [`GuardarInvitacion::reenviar`] cambia el token (el anterior deja de servir) y renueva el plazo, si no se pasó el
    /// tope de envíos ni la espera mínima (con la hora de [`Reloj`]) y si, siendo de Administrador, la [`Facultad`] del actor
    /// lo permite; después lo manda otra vez con [`Self::mandar`], que repite la cuenta (idempotente) y el correo con el nuevo
    /// número de envío.
    async fn reenviar(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        id: InvitacionId,
    ) -> Result<InvitacionVista, ErrorInvitaciones> {
        self.exigir(actor, empresa).await?;
        let ahora = self.reloj.ahora();
        let token = self.tokens.nuevo();
        let guardada = self
            .almacen
            .reenviar(
                &Autor::equipo(actor),
                empresa,
                id,
                &Reenvio {
                    token: &token,
                    expira_en: Invitacion::vence_desde(ahora),
                    ahora,
                    facultad: Facultad::de(actor, empresa),
                },
            )
            .await?;
        self.mandar(&guardada, &token).await?;
        Ok(vista(&guardada, ahora))
    }

    /// Deja la invitación anulada con [`GuardarInvitacion::anular`]; no borra nada ni toca la cuenta de Keycloak.
    async fn anular(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        id: InvitacionId,
    ) -> Result<InvitacionVista, ErrorInvitaciones> {
        self.exigir(actor, empresa).await?;
        let g = self.almacen.anular(&Autor::equipo(actor), empresa, id).await?;
        Ok(vista(&g, self.reloj.ahora()))
    }

    /// Busca la invitación del token ([`BuscarInvitacion::por_token`]), comprueba con el dominio que siga pendiente, vigente y
    /// del MISMO correo ([`Invitacion::comprobar_aceptacion`]) y que su empresa esté activa, y acepta con
    /// [`GuardarInvitacion::aceptar`], que lo vuelve a exigir dentro de la transacción (si dos pedidos compiten, uno gana).
    /// Todo rechazo es el MISMO [`ErrorInvitaciones::NoValida`]; el motivo real solo va a las trazas.
    async fn aceptar(
        &self,
        correo_verificado: Option<&str>,
        token: &str,
    ) -> Result<AceptadaVista, ErrorInvitaciones> {
        let rechazo = |motivo: &str| {
            tracing::info!(motivo, "invitación rechazada");
            ErrorInvitaciones::NoValida
        };
        if token.is_empty() || token.len() > TOPE_TOKEN {
            return Err(rechazo("token de largo imposible"));
        }
        let Some(correo) = correo_verificado else {
            return Err(rechazo("sesión sin correo verificado"));
        };
        let Some(invitacion) = self.busqueda.por_token(token).await? else {
            return Err(rechazo("token desconocido"));
        };
        let ahora = self.reloj.ahora();
        if let Err(m) = invitacion.comprobar_aceptacion(correo, ahora) {
            return Err(rechazo(&m.to_string()));
        }
        if self.empresas.estado(invitacion.empresa).await? != Some(EstadoEmpresa::Activa) {
            return Err(rechazo("la empresa no está activa"));
        }
        let miembro = self
            .almacen
            .aceptar(&invitacion, token, ahora)
            .await
            .map_err(|e| match e {
                crate::ports::outbound::ErrorGuardarInvitacion::NoPendiente => {
                    rechazo("ya no estaba pendiente")
                }
                otro => otro.into(),
            })?;
        Ok(AceptadaVista {
            empresa_id: invitacion.empresa,
            miembro: MiembroVista::from(&miembro),
        })
    }
}
