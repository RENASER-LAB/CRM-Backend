//! Lo que entra y sale por HTTP, separado de los tipos del caso de uso (ARCH-03). Los nombres de los campos JSON son el
//! contrato con el frontend.

use contactos_application::{
    ConsentimientoVista, ContactoItem, ContactoVista, CrearContacto, EditarContacto, FiltroContactos,
    IdentidadVista, RegistrarConsentimiento,
};
use kernel::{ContactoId, Limite, Pagina, Version};
use serde::{Deserialize, Deserializer, Serialize};
use time::OffsetDateTime;
use uuid::Uuid;

/// Cuerpo de `POST …/contactos`. Al menos uno de `telefono`, `correo` y `whatsapp_id`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CrearDto {
    nombre: Option<String>,
    tipo_documento: Option<String>,
    numero_documento: Option<String>,
    telefono: Option<String>,
    correo: Option<String>,
    whatsapp_id: Option<String>,
}

impl From<CrearDto> for CrearContacto {
    fn from(d: CrearDto) -> Self {
        Self {
            nombre: d.nombre,
            tipo_documento: d.tipo_documento,
            numero_documento: d.numero_documento,
            telefono: d.telefono,
            correo: d.correo,
            whatsapp_id: d.whatsapp_id,
        }
    }
}

/// Distingue «vino `null`» (`Some(None)`) de «no vino» (`None`, por `#[serde(default)]`).
fn presente<'de, D: Deserializer<'de>, T: Deserialize<'de>>(d: D) -> Result<Option<Option<T>>, D::Error> {
    Option::<T>::deserialize(d).map(Some)
}

/// Cuerpo de `PATCH …/contactos/{contacto_id}`. `"nombre": null` quita el nombre; no mandarlo lo deja igual. El documento se
/// cambia o se quita entero: `tipo_documento` y `numero_documento` van los dos.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EditarDto {
    version: i32,
    #[serde(default, deserialize_with = "presente")]
    nombre: Option<Option<String>>,
    #[serde(default, deserialize_with = "presente")]
    tipo_documento: Option<Option<String>>,
    #[serde(default, deserialize_with = "presente")]
    numero_documento: Option<Option<String>>,
}

impl From<EditarDto> for EditarContacto {
    fn from(d: EditarDto) -> Self {
        Self {
            version: Version(d.version),
            nombre: d.nombre,
            tipo_documento: d.tipo_documento,
            numero_documento: d.numero_documento,
        }
    }
}

/// Cuerpo de `POST …/contactos/{contacto_id}/consentimiento`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RegistrarConsentimientoDto {
    finalidad: String,
    canal: String,
    otorgado: bool,
    fuente: String,
}

impl From<RegistrarConsentimientoDto> for RegistrarConsentimiento {
    fn from(d: RegistrarConsentimientoDto) -> Self {
        Self {
            finalidad: d.finalidad,
            canal: d.canal,
            otorgado: d.otorgado,
            fuente: d.fuente,
        }
    }
}

/// Parámetros de `GET …/contactos`: `q` busca por nombre o por dígitos del teléfono.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FiltroDto {
    q: Option<String>,
    despues: Option<Uuid>,
    limite: Option<u16>,
}

impl From<FiltroDto> for FiltroContactos {
    fn from(f: FiltroDto) -> Self {
        Self {
            q: f.q,
            despues: f.despues.map(ContactoId::desde),
            limite: Limite::desde(f.limite),
        }
    }
}

/// Una identidad en la respuesta.
#[derive(Serialize)]
pub struct IdentidadDto {
    tipo: &'static str,
    valor: String,
    es_principal: bool,
}

impl From<IdentidadVista> for IdentidadDto {
    fn from(i: IdentidadVista) -> Self {
        Self {
            tipo: i.tipo,
            valor: i.valor,
            es_principal: i.es_principal,
        }
    }
}

/// Un consentimiento en la respuesta.
#[derive(Serialize)]
pub struct ConsentimientoDto {
    finalidad: &'static str,
    canal: &'static str,
    otorgado: bool,
    fuente: String,
    #[serde(with = "time::serde::rfc3339")]
    registrado_en: OffsetDateTime,
}

impl From<ConsentimientoVista> for ConsentimientoDto {
    fn from(k: ConsentimientoVista) -> Self {
        Self {
            finalidad: k.finalidad,
            canal: k.canal,
            otorgado: k.otorgado,
            fuente: k.fuente,
            registrado_en: k.registrado_en,
        }
    }
}

/// Un contacto con todo lo suyo en la respuesta.
#[derive(Serialize)]
pub struct ContactoDto {
    id: Uuid,
    nombre: Option<String>,
    tipo_documento: Option<&'static str>,
    numero_documento: Option<String>,
    identidades: Vec<IdentidadDto>,
    consentimientos: Vec<ConsentimientoDto>,
    version: i32,
    #[serde(with = "time::serde::rfc3339")]
    creado_en: OffsetDateTime,
}

impl From<ContactoVista> for ContactoDto {
    fn from(c: ContactoVista) -> Self {
        Self {
            id: c.id.valor(),
            nombre: c.nombre,
            tipo_documento: c.tipo_documento,
            numero_documento: c.numero_documento,
            identidades: c.identidades.into_iter().map(Into::into).collect(),
            consentimientos: c.consentimientos.into_iter().map(Into::into).collect(),
            version: c.version.0,
            creado_en: c.creado_en,
        }
    }
}

/// Un renglón de la lista en la respuesta.
#[derive(Serialize)]
pub struct ItemDto {
    id: Uuid,
    nombre: Option<String>,
    telefono: Option<String>,
    correo: Option<String>,
    #[serde(with = "time::serde::rfc3339")]
    creado_en: OffsetDateTime,
}

impl From<ContactoItem> for ItemDto {
    fn from(c: ContactoItem) -> Self {
        Self {
            id: c.id.valor(),
            nombre: c.nombre,
            telefono: c.telefono,
            correo: c.correo,
            creado_en: c.creado_en,
        }
    }
}

/// Una página de contactos y el cursor de la siguiente.
#[derive(Serialize)]
pub struct PaginaDto {
    datos: Vec<ItemDto>,
    siguiente: Option<Uuid>,
}

impl From<Pagina<ContactoItem, ContactoId>> for PaginaDto {
    fn from(p: Pagina<ContactoItem, ContactoId>) -> Self {
        Self {
            datos: p.datos.into_iter().map(Into::into).collect(),
            siguiente: p.siguiente.map(ContactoId::valor),
        }
    }
}
