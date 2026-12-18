//! Lo único de webhooks que otros módulos pueden usar (spec 024, T6 parte a): la cola de salida `eventos_salida`. Captación
//! deja ahí la fila `registro_completo` de recuperación y las filas de la Conversions API; quien sabe procesar un tipo
//! (captación, para `registro_completo`) implementa [`ProcesadorDeSalida`] y el trabajador de webhooks se lo pasa. Sin actor:
//! quien llama ya decidió. El `contenido` es JSON opaco que solo entiende quien lo escribió.

use kernel::{EmpresaId, ErrorAlmacen};
use std::future::Future;
use uuid::Uuid;

/// Los tipos de la cola (el `CHECK` de `eventos_salida.tipo`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TipoSalida {
    /// `Lead` para la Conversions API (B3 lo envía).
    MetaLead,
    /// `CompleteRegistration` para la Conversions API (B3 lo envía).
    MetaRegistroCompleto,
    /// La recuperación de un registro completo que quedó a medias (R39).
    RegistroCompleto,
}

impl TipoSalida {
    pub const fn como_texto(self) -> &'static str {
        match self {
            Self::MetaLead => "meta_lead",
            Self::MetaRegistroCompleto => "meta_registro_completo",
            Self::RegistroCompleto => "registro_completo",
        }
    }

    pub fn desde_texto(t: &str) -> Option<Self> {
        match t {
            "meta_lead" => Some(Self::MetaLead),
            "meta_registro_completo" => Some(Self::MetaRegistroCompleto),
            "registro_completo" => Some(Self::RegistroCompleto),
            _ => None,
        }
    }
}

/// Una fila para encolar: única por `(empresa, tipo, entidad)`.
#[derive(Clone, PartialEq, Eq)]
pub struct EventoSalida {
    pub empresa: EmpresaId,
    pub tipo: TipoSalida,
    /// El lead (Conversions API) o el `registro_id` (recuperación).
    pub entidad: Uuid,
    /// JSON. Puede traer datos personales hasta que se cierra: NUNCA va a las trazas.
    pub contenido: String,
    /// Cuántos segundos espera antes de que el trabajador pueda tomarla (el pedido que la dejó la cierra antes en el camino
    /// normal).
    pub espera_segundos: i64,
}

impl std::fmt::Debug for EventoSalida {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("EventoSalida")
            .field("empresa", &self.empresa)
            .field("tipo", &self.tipo)
            .field("entidad", &self.entidad)
            .finish_non_exhaustive()
    }
}

/// Encolar y cerrar filas de `eventos_salida`, con la empresa fijada.
pub trait ColaDeSalida: Send + Sync {
    /// Contenido actual de la recuperación de esta empresa, para contrastar un reintento con el primer envío.
    fn recuperacion(
        &self,
        empresa: EmpresaId,
        registro: Uuid,
    ) -> impl Future<Output = Result<Option<String>, ErrorAlmacen>> + Send;

    /// Devuelve `true` si abrió una fila nueva o recuperó la clave de un envío rechazado con `registro_nuevo`.
    fn encolar(&self, evento: &EventoSalida) -> impl Future<Output = Result<bool, ErrorAlmacen>> + Send;

    /// Cierra el envío original del receptor sin datos personales. Si cambió o ya lo tomó el trabajador, lo deja intacto.
    fn cerrar(
        &self,
        original: &EventoSalida,
        contenido_sin_datos: &str,
        error: Option<&'static str>,
    ) -> impl Future<Output = Result<(), ErrorAlmacen>> + Send;
}

/// Una fila que tomó el trabajador.
#[derive(Clone, PartialEq, Eq)]
pub struct SalidaTomada {
    pub id: Uuid,
    pub empresa: EmpresaId,
    pub tipo: TipoSalida,
    pub entidad: Uuid,
    pub contenido: String,
    pub intentos: i16,
}

impl std::fmt::Debug for SalidaTomada {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SalidaTomada")
            .field("tipo", &self.tipo)
            .field("intentos", &self.intentos)
            .finish_non_exhaustive()
    }
}

/// Cómo terminó procesar una fila.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FinDeSalida {
    /// Hecho: se cierra con este contenido, ya sin datos personales.
    Hecho { contenido_sin_datos: String },
    /// No se puede hacer nunca (un dato que no sirve): se cierra con el motivo y sin datos personales.
    Imposible {
        motivo: &'static str,
        contenido_sin_datos: String,
    },
    /// Falló algo que puede pasar después (la base, otro módulo): se reintenta con espera creciente hasta el tope.
    Reintentar { motivo: &'static str },
}

/// Quien sabe procesar las filas de un tipo. Lo implementa el módulo que las escribe; el trabajador de webhooks lo llama.
pub trait ProcesadorDeSalida: Send + Sync {
    /// Los tipos que procesa: el trabajador solo toma esos.
    fn tipos(&self) -> &'static [TipoSalida];

    /// Procesa una fila. Tiene que ser idempotente: una fila se puede procesar de nuevo si el trabajador se cae.
    fn procesar(&self, fila: &SalidaTomada) -> impl Future<Output = FinDeSalida> + Send;

    /// Reduce el contenido a lo que no es personal: se usa al llegar al tope de intentos.
    fn sin_datos(&self, fila: &SalidaTomada) -> String;
}

/// Aviso de una página resuelta por conversaciones. Nunca se imprime su contenido.
pub struct Aviso {
    pub empresa: EmpresaId,
    pub id_externo: String,
    pub contenido: String,
}

/// Solo motivos internos fijos. Ningún dato del pedido ni del proveedor se guarda como diagnóstico.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum FinDeAviso {
    Hecho,
    SinConsentimiento,
    Suspendida,
    Imposible(&'static str),
    Reintentar(&'static str),
}

/// Procesa avisos ya autenticados y guardados. Puede repetirse tras una caída del trabajador.
pub trait ProcesadorDeAvisos: Send + Sync {
    /// Quien conoce el tipo de aviso entrega sus datos al módulo correspondiente.
    fn procesar(&self, aviso: &Aviso) -> impl Future<Output = FinDeAviso> + Send;
}

/// Permite a campañas recuperar los avisos de su empresa al declarar el consentimiento.
pub trait ReprocesarAvisos: Send + Sync {
    /// Solo reactiva los detenidos por campaña o consentimiento dentro de la retención.
    fn reprocesar(
        &self,
        empresa: EmpresaId,
    ) -> std::pin::Pin<Box<dyn Future<Output = Result<(), ErrorAlmacen>> + Send + '_>>;
}
