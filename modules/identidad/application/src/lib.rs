//! Casos de uso de identidad: de un token de acceso a un [`kernel::Actor`]. Lo usa el middleware de
//! `identidad-inbound`; empresas y usuarios solo reciben el actor.

pub mod ports;

use identidad_domain::{ErrorSesion, Sesion, revisar_token};
use kernel::{Actor, ErrorAlmacen, UsuarioId};
use ports::{ErrorIntrospeccion, Identidades, IntrospeccionTokens, PersonasDelCrm};

/// Por qué no se pudo saber quién hace el pedido.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ErrorAcceso {
    /// Token vencido, revocado o sin cuenta: 401.
    #[error("sesión no válida: {0}")]
    NoAutenticado(#[from] ErrorSesion),
    /// Keycloak no respondió: 503, nunca se deja pasar.
    #[error(transparent)]
    ProveedorNoDisponible(#[from] ErrorIntrospeccion),
    /// La base falló al leer o guardar el enlace.
    #[error(transparent)]
    Almacen(#[from] ErrorAlmacen),
}

/// Resuelve el actor de un pedido. Lo implementa [`ServicioIdentidad`]; el middleware depende solo de este trait.
pub trait ResolverActor: Send + Sync {
    fn resolver(&self, token: &str) -> impl Future<Output = Result<Actor, ErrorAcceso>> + Send;

    /// Lo mismo que [`Self::resolver`] y, además, el correo VERIFICADO de la sesión (en minúsculas), que aceptar una invitación
    /// compara con el de la invitación. Por defecto no lo trae (`None`); [`ServicioIdentidad`] lo da de verdad.
    fn resolver_con_correo(
        &self,
        token: &str,
    ) -> impl Future<Output = Result<(Actor, Option<String>), ErrorAcceso>> + Send {
        async move { Ok((self.resolver(token).await?, None)) }
    }
}

/// Une los tres puertos: valida el token, enlaza la cuenta la primera vez y junta las membresías.
pub struct ServicioIdentidad<T, I, P> {
    tokens: T,
    identidades: I,
    personas: P,
}

impl<T, I, P> ServicioIdentidad<T, I, P> {
    pub fn nuevo(tokens: T, identidades: I, personas: P) -> Self {
        Self {
            tokens,
            identidades,
            personas,
        }
    }
}

impl<T: IntrospeccionTokens, I: Identidades, P: PersonasDelCrm> ServicioIdentidad<T, I, P> {
    /// La persona de la sesión: la ya enlazada o, la primera vez, la del correo verificado, que se enlaza con
    /// [`Identidades::enlazar`] (FR-007 y FR-010). `None` si no hay persona: el actor no tendrá membresías. Si la persona
    /// ya es de otra cuenta, la sesión no sirve (401).
    async fn persona(&self, s: &Sesion) -> Result<Option<UsuarioId>, ErrorAcceso> {
        if let Some(p) = self.identidades.persona_de(s.emisor(), s.sujeto()).await? {
            return Ok(Some(p));
        }
        let Some(correo) = s.correo_para_enlazar() else {
            return Ok(None);
        };
        let Some(p) = self.personas.por_correo(correo).await? else {
            return Ok(None);
        };
        match self.identidades.enlazar(s.emisor(), s.sujeto(), p).await? {
            Some(enlazada) => Ok(Some(enlazada)),
            None => Err(ErrorSesion::PersonaDeOtraCuenta.into()),
        }
    }
}

impl<T: IntrospeccionTokens, I: Identidades, P: PersonasDelCrm> ResolverActor for ServicioIdentidad<T, I, P> {
    /// Es [`Self::resolver_con_correo`] sin el correo.
    async fn resolver(&self, token: &str) -> Result<Actor, ErrorAcceso> {
        Ok(self.resolver_con_correo(token).await?.0)
    }

    /// Tamaño con [`revisar_token`], introspección con [`IntrospeccionTokens`], sesión con [`Sesion::desde`], persona con `persona` y membresías
    /// con [`PersonasDelCrm::membresias`]. Los permisos los decide después cada caso de uso con el actor.
    async fn resolver_con_correo(&self, token: &str) -> Result<(Actor, Option<String>), ErrorAcceso> {
        revisar_token(token)?;
        let sesion = Sesion::desde(self.tokens.introspectar(token).await?)?;
        let usuario = self.persona(&sesion).await?;
        let membresias = match usuario {
            Some(p) => self.personas.membresias(p).await?,
            None => Vec::new(),
        };
        let correo = sesion.correo_para_enlazar().map(str::to_owned);
        let actor = Actor {
            usuario,
            admin_plataforma: sesion.admin_plataforma(),
            membresias,
        };
        Ok((actor, correo))
    }
}
