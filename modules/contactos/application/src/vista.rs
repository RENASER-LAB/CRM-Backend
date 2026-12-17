//! Lo que el módulo devuelve hacia afuera: datos simples, independientes del dominio (ARCH-03). Las consultas las arman
//! directo desde la base; los comandos, desde la entidad (los `From` viven en `use_cases/comandos.rs`).

use contactos_api::{ContactoResumen, DocumentoContacto};
use contactos_domain::{Contacto, IdentidadId, TipoIdentidad};
use kernel::{ContactoId, Version};
use time::OffsetDateTime;

/// Una forma de encontrar al contacto, lista para mostrar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IdentidadVista {
    pub id: IdentidadId,
    pub tipo: &'static str,
    pub valor: String,
    pub es_principal: bool,
}

/// El consentimiento vigente (o el recién registrado) de un par (finalidad, canal), listo para mostrar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConsentimientoVista {
    pub finalidad: &'static str,
    pub canal: &'static str,
    pub otorgado: bool,
    pub fuente: String,
    pub registrado_en: OffsetDateTime,
}

/// Un contacto con todo lo suyo, listo para mostrar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContactoVista {
    pub id: ContactoId,
    pub nombre: Option<String>,
    pub tipo_documento: Option<&'static str>,
    pub numero_documento: Option<String>,
    pub identidades: Vec<IdentidadVista>,
    /// El vigente de cada par (finalidad, canal): el último registrado.
    pub consentimientos: Vec<ConsentimientoVista>,
    pub version: Version,
    pub creado_en: OffsetDateTime,
}

/// Un renglón de la lista de contactos.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContactoItem {
    pub id: ContactoId,
    pub nombre: Option<String>,
    pub telefono: Option<String>,
    pub correo: Option<String>,
    pub creado_en: OffsetDateTime,
}

/// Lo que los demás módulos saben de un contacto: su nombre y sus identidades principales. Lo usan los comandos al buscar o
/// crear (que parten de la entidad); la consulta SQL arma el mismo resumen directo desde la base.
pub fn resumen_de(c: &Contacto) -> ContactoResumen {
    let principal = |t| c.principal(t).map(str::to_owned);
    ContactoResumen {
        id: c.id,
        nombre: c.nombre.as_ref().map(|n| n.como_texto().to_owned()),
        telefono: principal(TipoIdentidad::Telefono),
        correo: principal(TipoIdentidad::Email),
        whatsapp_id: principal(TipoIdentidad::WhatsappId),
        documento: c.documento.as_ref().map(|d| DocumentoContacto {
            tipo: d.tipo.como_texto().to_owned(),
            numero: d.numero.como_texto().to_owned(),
        }),
    }
}
