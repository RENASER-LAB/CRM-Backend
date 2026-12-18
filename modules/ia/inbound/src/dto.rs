//! Los DTO HTTP de los documentos (spec 025): lo que entra (subir, roles, la página) y lo que sale (un documento y una
//! página). Independientes de las vistas y del dominio (ARCH-03): se traducen aquí. Lo que entra rechaza campos de más.

use ia_application::{DocumentoId, DocumentoVista, SubirDocumento};
use kernel::{Limite, MarcaId, Pagina, RolId};
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use uuid::Uuid;

/// `POST …/documentos`: un documento de texto o markdown y a qué roles se entrega (vacío: a nadie).
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SubirDto {
    titulo: String,
    origen: String,
    #[serde(default)]
    tema: Option<String>,
    #[serde(default)]
    marca_id: Option<Uuid>,
    texto: String,
    #[serde(default)]
    roles: Vec<Uuid>,
}

impl From<SubirDto> for SubirDocumento {
    /// Copia el pedido al caso de uso; validar es del dominio.
    fn from(d: SubirDto) -> Self {
        Self {
            titulo: d.titulo,
            origen: d.origen,
            tema: d.tema,
            marca: d.marca_id.map(MarcaId::desde),
            texto: d.texto,
            roles: d.roles.into_iter().map(RolId::desde).collect(),
        }
    }
}

/// `PUT …/documentos/{documento_id}/roles`: la lista completa de roles (reemplaza la anterior).
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RolesDto {
    roles: Vec<Uuid>,
}

impl RolesDto {
    /// Los roles para el caso de uso.
    pub fn en_roles(self) -> Vec<RolId> {
        self.roles.into_iter().map(RolId::desde).collect()
    }
}

/// `GET …/documentos?despues=…&limite=…`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FiltroDto {
    despues: Option<Uuid>,
    limite: Option<u16>,
}

impl FiltroDto {
    /// El cursor y el límite acotado con [`Limite::desde`].
    pub fn partes(self) -> (Option<DocumentoId>, Limite) {
        (self.despues.map(DocumentoId::desde), Limite::desde(self.limite))
    }
}

/// Un documento en la respuesta: nunca su texto. `motivo_fallo` solo si falló.
#[derive(Serialize)]
pub struct DocumentoDto {
    id: Uuid,
    titulo: String,
    origen: String,
    tema: Option<String>,
    marca_id: Option<Uuid>,
    estado: &'static str,
    motivo_fallo: Option<&'static str>,
    intentos: i16,
    fragmentos: i64,
    con_vector: i64,
    roles: Vec<Uuid>,
    #[serde(with = "time::serde::rfc3339")]
    creado_en: OffsetDateTime,
}

impl From<DocumentoVista> for DocumentoDto {
    /// Copia la vista a su forma HTTP, con los estados como su texto de la base.
    fn from(v: DocumentoVista) -> Self {
        Self {
            id: v.id.valor(),
            titulo: v.titulo,
            origen: v.origen,
            tema: v.tema,
            marca_id: v.marca.map(MarcaId::valor),
            estado: v.estado.como_texto(),
            motivo_fallo: v.motivo_fallo.map(|m| m.como_texto()),
            intentos: v.intentos,
            fragmentos: v.fragmentos,
            con_vector: v.con_vector,
            roles: v.roles.into_iter().map(RolId::valor).collect(),
            creado_en: v.creado_en,
        }
    }
}

/// Una página de documentos y el cursor de la siguiente.
#[derive(Serialize)]
pub struct PaginaDto {
    datos: Vec<DocumentoDto>,
    siguiente: Option<Uuid>,
}

impl From<Pagina<DocumentoVista, DocumentoId>> for PaginaDto {
    /// Arma la página HTTP con el id del último como cursor.
    fn from(p: Pagina<DocumentoVista, DocumentoId>) -> Self {
        Self {
            datos: p.datos.into_iter().map(Into::into).collect(),
            siguiente: p.siguiente.map(DocumentoId::valor),
        }
    }
}
