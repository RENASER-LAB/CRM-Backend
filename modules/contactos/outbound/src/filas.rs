//! La fila de un contacto con sus identidades y su consentimiento vigente, que comparten los dos lados: los comandos la
//! vuelven entidad y las consultas, vista. Una sola forma de leerla ([`leer_fila`]) y una sola estructura.

use contactos_application::{ConsentimientoVista, ContactoVista, IdentidadVista};
use contactos_domain::{
    Consentimiento, Contacto, Documento, ErrorDato, Identidad, IdentidadId, NombreContacto, TipoDocumento,
    TipoIdentidad, canal_desde_texto, finalidad_desde_texto,
};
use kernel::{ContactoId, EmpresaId, ErrorAlmacen, Version};
use plataforma::bd::error_almacen;
use sqlx::{FromRow, PgConnection};
use time::OffsetDateTime;
use uuid::Uuid;

/// Un contacto tal como lo devuelve `contacto_sql!`: sus datos y, en arreglos que se corresponden posición por posición,
/// sus identidades y su consentimiento vigente.
#[derive(FromRow)]
pub(crate) struct FilaContacto {
    id: Uuid,
    nombre: Option<String>,
    tipo_documento: Option<String>,
    numero_documento: Option<String>,
    version: i32,
    creado_en: OffsetDateTime,
    identidad_ids: Vec<Uuid>,
    identidad_tipos: Vec<String>,
    identidad_valores: Vec<String>,
    identidad_principales: Vec<bool>,
    consent_finalidades: Vec<String>,
    consent_canales: Vec<String>,
    consent_otorgados: Vec<bool>,
    consent_fuentes: Vec<String>,
    consent_registrados: Vec<OffsetDateTime>,
}

/// Error de una fila que no cumple las reglas del dominio: interno, no un dato válido.
fn corrupto(e: ErrorDato) -> ErrorAlmacen {
    ErrorAlmacen::Interno(format!("fila de contacto inválida: {e}"))
}

/// Error de arreglos que no se corresponden: no puede pasar con `contacto_sql!`.
fn desparejos() -> ErrorAlmacen {
    ErrorAlmacen::Interno("fila de contacto con arreglos de distinto largo".into())
}

impl FilaContacto {
    /// Las identidades como entidades, comprobando que los cuatro arreglos casen y que cada tipo sea conocido.
    fn identidades(&self) -> Result<Vec<Identidad>, ErrorAlmacen> {
        let n = self.identidad_ids.len();
        if [
            self.identidad_tipos.len(),
            self.identidad_valores.len(),
            self.identidad_principales.len(),
        ]
        .iter()
        .any(|l| *l != n)
        {
            return Err(desparejos());
        }
        (0..n)
            .map(|i| {
                Ok(Identidad {
                    id: IdentidadId::desde(self.identidad_ids[i]),
                    tipo: TipoIdentidad::desde_texto(&self.identidad_tipos[i]).map_err(corrupto)?,
                    valor: self.identidad_valores[i].clone(),
                    es_principal: self.identidad_principales[i],
                })
            })
            .collect()
    }

    /// El consentimiento vigente como entidades, comprobando que los cinco arreglos casen y que cada texto sea conocido.
    fn consentimientos(&self) -> Result<Vec<Consentimiento>, ErrorAlmacen> {
        let n = self.consent_finalidades.len();
        if [
            self.consent_canales.len(),
            self.consent_otorgados.len(),
            self.consent_fuentes.len(),
            self.consent_registrados.len(),
        ]
        .iter()
        .any(|l| *l != n)
        {
            return Err(desparejos());
        }
        (0..n)
            .map(|i| {
                Ok(Consentimiento {
                    finalidad: finalidad_desde_texto(&self.consent_finalidades[i]).map_err(corrupto)?,
                    canal: canal_desde_texto(&self.consent_canales[i]).map_err(corrupto)?,
                    otorgado: self.consent_otorgados[i],
                    fuente: self.consent_fuentes[i].clone(),
                    registrado_en: self.consent_registrados[i],
                })
            })
            .collect()
    }

    /// Para los comandos: vuelve a validar lo que viene de la base y arma la entidad.
    pub(crate) fn a_contacto(self) -> Result<Contacto, ErrorAlmacen> {
        let documento = match (&self.tipo_documento, &self.numero_documento) {
            (Some(t), Some(n)) => Some(Documento::nuevo(t, n).map_err(corrupto)?),
            _ => None,
        };
        Ok(Contacto {
            id: ContactoId::desde(self.id),
            nombre: self
                .nombre
                .as_deref()
                .map(NombreContacto::nuevo)
                .transpose()
                .map_err(corrupto)?,
            documento,
            identidades: self.identidades()?,
            consentimientos: self.consentimientos()?,
            version: Version(self.version),
            creado_en: self.creado_en,
        })
    }

    /// Para las consultas: copia los textos de la base. Solo los tipos se comprueban.
    pub(crate) fn a_vista(self) -> Result<ContactoVista, ErrorAlmacen> {
        let identidades = self
            .identidades()?
            .into_iter()
            .map(|i| IdentidadVista {
                id: i.id,
                tipo: i.tipo.como_texto(),
                valor: i.valor,
                es_principal: i.es_principal,
            })
            .collect();
        let consentimientos = self
            .consentimientos()?
            .into_iter()
            .map(|k| ConsentimientoVista {
                finalidad: k.finalidad.como_texto(),
                canal: k.canal.como_texto(),
                otorgado: k.otorgado,
                fuente: k.fuente,
                registrado_en: k.registrado_en,
            })
            .collect();
        let tipo_documento = self
            .tipo_documento
            .as_deref()
            .map(TipoDocumento::desde_texto)
            .transpose()
            .map_err(corrupto)?
            .map(TipoDocumento::como_texto);
        Ok(ContactoVista {
            id: ContactoId::desde(self.id),
            nombre: self.nombre,
            tipo_documento,
            numero_documento: self.numero_documento,
            identidades,
            consentimientos,
            version: Version(self.version),
            creado_en: self.creado_en,
        })
    }
}

/// Lee la fila de un contacto dentro de la transacción ya abierta, en una sola sentencia. La usan `contacto` y `resumen`
/// (consultas) y, para devolver cómo quedó, los comandos.
pub(crate) async fn leer_fila(
    con: &mut PgConnection,
    empresa: EmpresaId,
    contacto: ContactoId,
) -> Result<Option<FilaContacto>, ErrorAlmacen> {
    sqlx::query_as(concat!(contacto_sql!("contactos.contactos"), "AND c.id = $2"))
        .bind(empresa.valor())
        .bind(contacto.valor())
        .fetch_optional(con)
        .await
        .map_err(error_almacen)
}
