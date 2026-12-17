//! Lado de las consultas del adaptador de contactos: SQL directo que arma las vistas, sin pasar por las entidades del
//! dominio. Cada lectura corre en una transacción fijada a su empresa ([`transaccion_de`]), con la misma seguridad por fila
//! que la escritura. Implementa [`LeerContactos`], [`LeerResumenContacto`] y [`ConsultaAuditoria`]. No escribe nada (lo
//! vigila `architecture-tests`); lo que cambia datos está en `escritura.rs`.

use crate::auditoria::SQL_LEER;
use crate::filas::{FilaContacto, leer_fila};
use contactos_api::{ContactoResumen, DocumentoContacto};
use contactos_application::busqueda::{CON_TILDE, SIN_TILDE};
use contactos_application::ports::outbound::{LeerContactos, LeerResumenContacto};
use contactos_application::{BusquedaContactos, BusquedaPorPersona, ContactoItem, ContactoVista};
use kernel::{
    ConsultaAuditoria, ContactoId, CursorAuditoria, EmpresaId, ErrorAlmacen, Limite, RegistroAuditoria,
};
use plataforma::bd::{error_almacen, transaccion_de};
use sqlx::{FromRow, PgPool};
use time::OffsetDateTime;
use uuid::Uuid;

/// Lectura de contactos en PostgreSQL.
#[derive(Clone)]
pub struct LecturaContactosPg {
    pool: PgPool,
}

impl LecturaContactosPg {
    /// Arma el adaptador de lectura sobre el pool de `apps/api`; lo usa `ServicioConsultasContactos` como su almacén.
    pub fn nuevo(pool: PgPool) -> Self {
        Self { pool }
    }

    /// El contacto con `leer_fila`, en una transacción fijada a su empresa, ya como fila. Lo comparten `contacto` y `resumen`.
    async fn fila(
        &self,
        empresa: EmpresaId,
        contacto: ContactoId,
    ) -> Result<Option<FilaContacto>, ErrorAlmacen> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let fila = leer_fila(&mut tx, empresa, contacto).await?;
        tx.commit().await.map_err(error_almacen)?;
        Ok(fila)
    }
}

/// Un renglón de la lista, tal como lo devuelve la consulta de listar.
#[derive(FromRow)]
struct FilaItem {
    id: Uuid,
    nombre: Option<String>,
    telefono: Option<String>,
    correo: Option<String>,
    creado_en: OffsetDateTime,
}

impl From<FilaItem> for ContactoItem {
    fn from(f: FilaItem) -> Self {
        Self {
            id: ContactoId::desde(f.id),
            nombre: f.nombre,
            telefono: f.telefono,
            correo: f.correo,
            creado_en: f.creado_en,
        }
    }
}

impl LeerContactos for LecturaContactosPg {
    /// Un contacto con todo lo suyo en una sola sentencia ([`leer_fila`]).
    async fn contacto(
        &self,
        empresa: EmpresaId,
        contacto: ContactoId,
    ) -> Result<Option<ContactoVista>, ErrorAlmacen> {
        self.fila(empresa, contacto)
            .await?
            .map(FilaContacto::a_vista)
            .transpose()
    }

    /// Una página por cursor (id mayor que `despues`). La búsqueda va como parámetros: el texto se compara con `strpos` sobre
    /// el nombre en minúsculas y los dígitos sobre los teléfonos, así que `%`, `_` y las comillas no tienen ningún efecto.
    async fn listar(
        &self,
        empresa: EmpresaId,
        busqueda: &BusquedaContactos,
        despues: Option<ContactoId>,
        limite: Limite,
    ) -> Result<Vec<ContactoItem>, ErrorAlmacen> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let filas: Vec<FilaItem> = sqlx::query_as(
            "SELECT c.id, c.nombre, c.creado_en,
                    (SELECT i.valor FROM contactos.contacto_identidades i
                     WHERE i.empresa_id = c.empresa_id AND i.contacto_id = c.id AND i.tipo = 'telefono' AND i.es_principal) AS telefono,
                    (SELECT i.valor FROM contactos.contacto_identidades i
                     WHERE i.empresa_id = c.empresa_id AND i.contacto_id = c.id AND i.tipo = 'email' AND i.es_principal) AS correo
             FROM contactos.contactos c
             WHERE c.empresa_id = $1
               AND ($2::uuid IS NULL OR c.id > $2)
               AND ($3::text IS NULL
                    OR strpos(lower(c.nombre), lower($3)) > 0
                    OR ($4::text IS NOT NULL AND EXISTS (
                        SELECT 1 FROM contactos.contacto_identidades t
                        WHERE t.empresa_id = c.empresa_id AND t.contacto_id = c.id AND t.tipo = 'telefono'
                          AND strpos(t.valor, $4) > 0)))
             ORDER BY c.id
             LIMIT $5",
        )
        .bind(empresa.valor())
        .bind(despues.map(ContactoId::valor))
        .bind(busqueda.texto.as_deref())
        .bind(busqueda.digitos.as_deref())
        .bind(i64::from(limite.valor()) + 1)
        .fetch_all(&mut *tx)
        .await
        .map_err(error_almacen)?;
        tx.commit().await.map_err(error_almacen)?;
        Ok(filas.into_iter().map(ContactoItem::from).collect())
    }
}

impl LeerResumenContacto for LecturaContactosPg {
    /// El resumen para otros módulos con la misma lectura de un contacto ([`Self::fila`]): nombre y identidades principales.
    async fn resumen(
        &self,
        empresa: EmpresaId,
        contacto: ContactoId,
    ) -> Result<Option<ContactoResumen>, ErrorAlmacen> {
        let vista = self
            .fila(empresa, contacto)
            .await?
            .map(FilaContacto::a_vista)
            .transpose()?;
        Ok(vista.map(|v| {
            let principal = |tipo: &str| {
                v.identidades
                    .iter()
                    .find(|i| i.tipo == tipo && i.es_principal)
                    .map(|i| i.valor.clone())
            };
            ContactoResumen {
                id: v.id,
                telefono: principal("telefono"),
                correo: principal("email"),
                whatsapp_id: principal("whatsapp_id"),
                nombre: v.nombre,
                documento: documento(v.tipo_documento.map(str::to_owned), v.numero_documento),
            }
        }))
    }

    /// Todos los resúmenes en UNA sentencia en una transacción fijada a la empresa: `ANY($2)` con los ids, y el nombre y las
    /// identidades principales de cada uno como subconsultas. Los ids de otra empresa no salen (la seguridad por fila y el
    /// filtro por empresa) y los repetidos salen una sola vez.
    async fn resumenes(
        &self,
        empresa: EmpresaId,
        contactos: &[ContactoId],
    ) -> Result<Vec<ContactoResumen>, ErrorAlmacen> {
        let ids: Vec<Uuid> = contactos.iter().map(|c| c.valor()).collect();
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let filas: Vec<FilaResumen> = sqlx::query_as(concat!(
            "SELECT ",
            columnas_resumen!(),
            "
             FROM contactos.contactos c
             WHERE c.empresa_id = $1 AND c.id = ANY($2::uuid[])
             ORDER BY c.id"
        ))
        .bind(empresa.valor())
        .bind(ids)
        .fetch_all(&mut *tx)
        .await
        .map_err(error_almacen)?;
        tx.commit().await.map_err(error_almacen)?;
        Ok(filas.into_iter().map(ContactoResumen::from).collect())
    }

    /// La búsqueda en UNA sentencia de una transacción fijada a la empresa. Todo va como parámetros (sin `LIKE`): el nombre con
    /// `translate` y `lower` contra el texto ya plegado, el documento por igualdad y el teléfono por sus últimos dígitos sobre
    /// el valor sin el `+`. Primero los que tienen nombre, por nombre y luego por id.
    async fn buscar(
        &self,
        empresa: EmpresaId,
        b: &BusquedaPorPersona,
        limite: u16,
    ) -> Result<Vec<ContactoResumen>, ErrorAlmacen> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let filas: Vec<FilaResumen> = sqlx::query_as(concat!(
            "SELECT ",
            columnas_resumen!(),
            "
             FROM contactos.contactos c
             WHERE c.empresa_id = $1
               AND (strpos(translate(lower(c.nombre), $5, $6), $2) > 0
                    OR ($3::text IS NOT NULL AND c.numero_documento = $3)
                    OR ($4::text IS NOT NULL AND EXISTS (
                        SELECT 1 FROM contactos.contacto_identidades t
                        WHERE t.empresa_id = c.empresa_id AND t.contacto_id = c.id AND t.tipo = 'telefono'
                          AND right(t.valor, char_length($4)) = $4)))
             ORDER BY c.nombre NULLS LAST, c.id
             LIMIT $7"
        ))
        .bind(empresa.valor())
        .bind(&b.nombre)
        .bind(b.documento.as_deref())
        .bind(b.digitos.as_deref())
        .bind(CON_TILDE)
        .bind(SIN_TILDE)
        .bind(i64::from(limite))
        .fetch_all(&mut *tx)
        .await
        .map_err(error_almacen)?;
        tx.commit().await.map_err(error_almacen)?;
        Ok(filas.into_iter().map(ContactoResumen::from).collect())
    }
}

/// El documento del resumen, solo si están el tipo y el número (la base exige los dos o ninguno).
fn documento(tipo: Option<String>, numero: Option<String>) -> Option<DocumentoContacto> {
    Some(DocumentoContacto {
        tipo: tipo?,
        numero: numero?,
    })
}

/// Las columnas de un [`FilaResumen`] sobre `contactos.contactos c`: el nombre, el documento y las identidades principales. Las
/// comparten [`LeerResumenContacto::resumenes`] y [`LeerResumenContacto::buscar`].
macro_rules! columnas_resumen {
    () => {
        "c.id, c.nombre, c.tipo_documento, c.numero_documento,
                    (SELECT i.valor FROM contactos.contacto_identidades i
                     WHERE i.empresa_id = c.empresa_id AND i.contacto_id = c.id AND i.tipo = 'telefono' AND i.es_principal) AS telefono,
                    (SELECT i.valor FROM contactos.contacto_identidades i
                     WHERE i.empresa_id = c.empresa_id AND i.contacto_id = c.id AND i.tipo = 'email' AND i.es_principal) AS correo,
                    (SELECT i.valor FROM contactos.contacto_identidades i
                     WHERE i.empresa_id = c.empresa_id AND i.contacto_id = c.id AND i.tipo = 'whatsapp_id' AND i.es_principal) AS whatsapp_id"
    };
}
use columnas_resumen;

/// Un resumen tal como lo devuelve la consulta por lotes.
#[derive(FromRow)]
struct FilaResumen {
    id: Uuid,
    nombre: Option<String>,
    telefono: Option<String>,
    correo: Option<String>,
    whatsapp_id: Option<String>,
    tipo_documento: Option<String>,
    numero_documento: Option<String>,
}

impl From<FilaResumen> for ContactoResumen {
    /// Copia la fila al resumen que ven los demás módulos.
    fn from(f: FilaResumen) -> Self {
        Self {
            id: ContactoId::desde(f.id),
            nombre: f.nombre,
            telefono: f.telefono,
            correo: f.correo,
            whatsapp_id: f.whatsapp_id,
            documento: documento(f.tipo_documento, f.numero_documento),
        }
    }
}

impl ConsultaAuditoria for LecturaContactosPg {
    /// La auditoría de la empresa en `contactos.auditoria`, con [`plataforma::auditoria::leer`]: una página por cursor
    /// `(creado_en, id)` dentro de una transacción fijada a la empresa. Solo lee.
    async fn auditoria(
        &self,
        empresa: EmpresaId,
        despues: Option<CursorAuditoria>,
        limite: Limite,
    ) -> Result<Vec<RegistroAuditoria>, ErrorAlmacen> {
        plataforma::auditoria::leer(&self.pool, SQL_LEER, empresa, despues, limite).await
    }
}
