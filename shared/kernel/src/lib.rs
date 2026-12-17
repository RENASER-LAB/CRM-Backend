//! Tipos de negocio que comparten todos los módulos: ids, páginas y el error del almacén.
//! No depende de ningún módulo ni de infraestructura (`arquitectura.md`, sección 3).

mod actor;
mod auditoria;
mod consentimiento;
mod enlace;
mod marcas_visibles;
mod permiso;

pub use actor::{Acceso, Actor, CuentaBot, Membresia, ROL_ADMINISTRADOR};
pub use auditoria::{
    ActorTipo, Autor, Cambios, ConsultaAuditoria, CursorAuditoria, ErrorAuditoria, EventoAuditoria,
    RegistrarAuditoria, RegistroAuditoria, Resultado,
};
pub use consentimiento::{CanalConsentimiento, CoberturaConsentimiento, FinalidadConsentimiento};
pub use enlace::{MAX_ENLACE, es_enlace_web};
pub use marcas_visibles::MarcasVisibles;
pub use permiso::Permiso;
use serde::{Deserialize, Serialize};
use std::fmt;
use uuid::Uuid;

/// Declara un id con tipo propio sobre un `Uuid`, para que el compilador no deje confundir un id con otro.
macro_rules! id {
    ($nombre:ident, $que:literal) => {
        #[doc = concat!("Id de ", $que, ". Lo genera la base con `uuidv7()`.")]
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
        #[serde(transparent)]
        pub struct $nombre(Uuid);

        impl $nombre {
            /// Envuelve un `Uuid` que ya existe (de la base o de la ruta HTTP).
            pub const fn desde(uuid: Uuid) -> Self {
                Self(uuid)
            }

            /// Devuelve el `Uuid` de adentro, para guardarlo o enviarlo.
            pub const fn valor(self) -> Uuid {
                self.0
            }
        }

        impl fmt::Display for $nombre {
            /// Muestra el id como texto, igual que el `Uuid`.
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                self.0.fmt(f)
            }
        }
    };
}

id!(EmpresaId, "una empresa");
id!(UsuarioId, "una persona");
id!(RolId, "un rol de una empresa");
id!(
    ContactoId,
    "un contacto: la persona interesada, una sola vez por empresa"
);
id!(
    ConversacionId,
    "una conversación (un chat con un contacto en un canal)"
);
id!(MensajeId, "un mensaje de una conversación");
id!(CanalId, "un canal (un número de WhatsApp u otra red conectada)");
id!(PlantillaId, "una plantilla de WhatsApp aprobada por Meta");
id!(MarcaId, "una marca de una empresa");
id!(
    OportunidadId,
    "una oportunidad: el interés de un contacto en una marca"
);
id!(TareaId, "una tarea de seguimiento de una oportunidad");
id!(CampanaId, "una campaña de anuncios de una marca");
id!(
    LeadId,
    "un lead: un registro de interés llegado por una landing o un formulario de Meta"
);
id!(
    PreguntaId,
    "una pregunta de un formulario o cuestionario de captación"
);

/// Versión de un registro para que dos ediciones simultáneas no se pisen: se edita solo si coincide.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Version(pub i32);

/// Cuántos elementos trae una página. Se acota entre 1 y [`Limite::MAXIMO`] para no saturar la base.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limite(u16);

impl Limite {
    pub const POR_DEFECTO: u16 = 50;
    pub const MAXIMO: u16 = 100;

    /// Toma el límite pedido; sin valor usa [`Limite::POR_DEFECTO`] y fuera de rango lo lleva al borde.
    pub fn desde(pedido: Option<u16>) -> Self {
        Self(pedido.unwrap_or(Self::POR_DEFECTO).clamp(1, Self::MAXIMO))
    }

    /// El número para la consulta.
    pub const fn valor(self) -> u16 {
        self.0
    }
}

/// Una página de resultados y el cursor para pedir la siguiente (`None` si no hay más).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Pagina<T, C> {
    pub datos: Vec<T>,
    pub siguiente: Option<C>,
}

impl<T, C> Pagina<T, C> {
    /// Arma la página a partir de `limite + 1` filas: si sobra una, hay siguiente y su cursor sale de la última
    /// que se devuelve, con `cursor`.
    pub fn desde_filas(mut filas: Vec<T>, limite: Limite, cursor: impl Fn(&T) -> C) -> Self {
        let hay_mas = filas.len() > usize::from(limite.valor());
        filas.truncate(usize::from(limite.valor()));
        let siguiente = if hay_mas { filas.last().map(cursor) } else { None };
        Self {
            datos: filas,
            siguiente,
        }
    }
}

/// Lo que puede fallar al hablar con el almacén, sin detalles de la tecnología que hay detrás.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ErrorAlmacen {
    /// La base no responde o no hay conexiones libres: se puede reintentar más tarde.
    #[error("el almacén no está disponible")]
    NoDisponible,
    /// Cualquier otra falla. El detalle va a las trazas, nunca a quien llamó a la API.
    #[error("falla interna del almacén: {0}")]
    Interno(String),
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn limite_se_acota_entre_1_y_el_maximo() {
        assert_eq!(Limite::desde(None).valor(), Limite::POR_DEFECTO);
        assert_eq!(Limite::desde(Some(0)).valor(), 1);
        assert_eq!(Limite::desde(Some(500)).valor(), Limite::MAXIMO);
    }

    #[test]
    fn pagina_con_una_fila_de_mas_trae_cursor_de_la_ultima_que_devuelve() {
        let p = Pagina::desde_filas(vec![1, 2, 3], Limite::desde(Some(2)), |x| *x);
        assert_eq!(p.datos, vec![1, 2]);
        assert_eq!(p.siguiente, Some(2));
    }

    #[test]
    fn pagina_sin_filas_de_mas_no_tiene_siguiente() {
        let p = Pagina::desde_filas(vec![1, 2], Limite::desde(Some(2)), |x| *x);
        assert_eq!(p.siguiente, None);
    }
}
