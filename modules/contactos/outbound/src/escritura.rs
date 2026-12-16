//! Lado de los comandos del adaptador de contactos: escribe en PostgreSQL con seguridad por fila. Toda operación corre en
//! una transacción fijada a su empresa ([`transaccion_de`]): las políticas solo dejan ver y escribir esa empresa. Implementa
//! [`GuardarContacto`], [`GuardarConsentimiento`] y [`RegistrarAuditoria`]; cada cambio anota su fila de
//! `contactos.auditoria` en esa MISMA transacción (015-R12). Lo que solo lee está en `lectura.rs`.

use crate::auditoria::{self, FilaCambio};
use crate::filas::leer_fila;
use contactos_application::ports::outbound::{ErrorGuardar, GuardarConsentimiento, GuardarContacto};
use contactos_domain::{
    CambiosContacto, Consentimiento, Contacto, NuevoConsentimiento, NuevoContacto, Telefono,
};
use kernel::{Autor, ContactoId, EmpresaId, ErrorAlmacen, EventoAuditoria, RegistrarAuditoria, Version};
use plataforma::bd::{error_almacen, transaccion_de, viola_foranea, viola_unica};
use sqlx::PgPool;
use time::OffsetDateTime;
use uuid::Uuid;

/// Cuántas veces se intenta buscar o crear por teléfono cuando otro pedido a la vez creó el mismo: la segunda ya lo
/// encuentra. El tercero es solo margen; si se agotan, el error es «no disponible» (se puede reintentar).
const INTENTOS_DE_BUSCAR_O_CREAR: usize = 3;

/// Escribe un contacto (`UPDATE` con `RETURNING`) y devuelve cómo quedó, con los valores de antes, en una sola sentencia: la
/// escritura va en un `WITH` y el `SELECT` lee su `RETURNING` con las identidades y el consentimiento.
macro_rules! contacto_escrito_sql {
    ($escritura:literal) => {
        concat!(
            "WITH escrita AS (",
            $escritura,
            " RETURNING c.empresa_id, c.id, c.nombre, c.tipo_documento, c.numero_documento, c.version, c.creado_en,
                        v.nombre AS nombre_antes, v.tipo_documento AS tipo_documento_antes,
                        v.numero_documento AS numero_documento_antes) ",
            contacto_sql!(
                "escrita",
                ", c.nombre_antes, c.tipo_documento_antes, c.numero_documento_antes"
            )
        )
    };
}

/// Escritura de contactos en PostgreSQL.
#[derive(Clone)]
pub struct EscrituraContactosPg {
    pool: PgPool,
}

impl EscrituraContactosPg {
    /// Arma el adaptador de escritura sobre el pool de `apps/api`; lo usa `ServicioComandosContactos` como su almacén.
    pub fn nuevo(pool: PgPool) -> Self {
        Self { pool }
    }
}

/// Traduce el error de escribir por el nombre de su restricción.
fn error_al_guardar(e: sqlx::Error) -> ErrorGuardar {
    if viola_unica(&e, "identidades_unicas") {
        ErrorGuardar::IdentidadRepetida
    } else if viola_unica(&e, "contactos_documento_unico") {
        ErrorGuardar::DocumentoRepetido
    } else if viola_foranea(&e, "consentimientos_contacto") {
        ErrorGuardar::NoExiste
    } else {
        ErrorGuardar::Almacen(error_almacen(e))
    }
}

/// El contacto recién escrito no aparece al leerlo: no puede pasar dentro de la misma transacción.
fn no_aparece() -> ErrorGuardar {
    ErrorGuardar::Almacen(ErrorAlmacen::Interno("contacto recién escrito no aparece".into()))
}

impl GuardarContacto for EscrituraContactosPg {
    /// En una transacción fijada a la empresa: un solo `WITH` inserta el contacto y todas sus identidades (principales), lo
    /// lee con [`leer_fila`] y anota `crear`. Si una identidad o el documento ya existen, la base rechaza la sentencia
    /// entera por su restricción única y no queda ni el contacto.
    async fn crear(
        &self,
        autor: &Autor,
        empresa: EmpresaId,
        nuevo: &NuevoContacto,
    ) -> Result<Contacto, ErrorGuardar> {
        let (tipos, valores): (Vec<&str>, Vec<&str>) = nuevo
            .identidades()
            .into_iter()
            .map(|(t, v)| (t.como_texto(), v))
            .unzip();
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let id: Uuid = sqlx::query_scalar(
            "WITH nuevo AS (
                 INSERT INTO contactos.contactos (empresa_id, nombre, tipo_documento, numero_documento)
                 VALUES ($1, $2, $3, $4)
                 RETURNING id),
             identidades AS (
                 INSERT INTO contactos.contacto_identidades (empresa_id, contacto_id, tipo, valor, es_principal)
                 SELECT $1, nuevo.id, i.tipo, i.valor, true
                 FROM nuevo, unnest($5::text[], $6::text[]) AS i(tipo, valor))
             SELECT id FROM nuevo",
        )
        .bind(empresa.valor())
        .bind(nuevo.nombre.as_ref().map(|n| n.como_texto()))
        .bind(nuevo.documento.as_ref().map(|d| d.tipo.como_texto()))
        .bind(nuevo.documento.as_ref().map(|d| d.numero.como_texto()))
        .bind(tipos)
        .bind(valores)
        .fetch_one(&mut *tx)
        .await
        .map_err(error_al_guardar)?;
        let fila = leer_fila(&mut tx, empresa, ContactoId::desde(id))
            .await?
            .ok_or_else(no_aparece)?;
        let contacto = fila.a_contacto()?;
        auditoria::anotar(&mut tx, &auditoria::al_crear(autor, empresa, &contacto)?).await?;
        tx.commit().await.map_err(error_almacen)?;
        Ok(contacto)
    }

    /// Un solo `UPDATE … RETURNING` que exige la versión, ya con las identidades, el consentimiento y los valores de antes
    /// (se lee la fila de antes con `FROM` sobre la misma tabla: ve la fila sin cambiar). Anota `editar` con lo que cambió.
    /// Si no toca filas, lee con [`leer_fila`] para decir si no existe o si la versión cambió (solo en ese camino hay una
    /// segunda sentencia).
    async fn editar(
        &self,
        autor: &Autor,
        empresa: EmpresaId,
        contacto: ContactoId,
        cambios: &CambiosContacto,
        version: Version,
    ) -> Result<Contacto, ErrorGuardar> {
        let nombre = cambios
            .nombre
            .as_ref()
            .and_then(|n| n.as_ref().map(|n| n.como_texto()));
        let tipo = cambios
            .documento
            .as_ref()
            .and_then(|d| d.as_ref().map(|d| d.tipo.como_texto()));
        let numero = cambios
            .documento
            .as_ref()
            .and_then(|d| d.as_ref().map(|d| d.numero.como_texto()));
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let cambiada: Option<FilaCambio> = sqlx::query_as(contacto_escrito_sql!(
            "UPDATE contactos.contactos c SET
                nombre = CASE WHEN $3 THEN $4 ELSE c.nombre END,
                tipo_documento = CASE WHEN $5 THEN $6 ELSE c.tipo_documento END,
                numero_documento = CASE WHEN $5 THEN $7 ELSE c.numero_documento END,
                version = c.version + 1,
                actualizado_en = now()
             FROM contactos.contactos v
             WHERE c.empresa_id = $1 AND c.id = $2 AND c.version = $8
               AND v.empresa_id = c.empresa_id AND v.id = c.id"
        ))
        .bind(empresa.valor())
        .bind(contacto.valor())
        .bind(cambios.nombre.is_some())
        .bind(nombre)
        .bind(cambios.documento.is_some())
        .bind(tipo)
        .bind(numero)
        .bind(version.0)
        .fetch_optional(&mut *tx)
        .await
        .map_err(error_al_guardar)?;
        let Some(cambio) = cambiada else {
            let existe = leer_fila(&mut tx, empresa, contacto).await?.is_some();
            tx.commit().await.map_err(error_almacen)?;
            return Err(if existe {
                ErrorGuardar::ConflictoVersion
            } else {
                ErrorGuardar::NoExiste
            });
        };
        let documento_antes = cambio
            .tipo_documento_antes
            .as_deref()
            .zip(cambio.numero_documento_antes.as_deref());
        let nuevo = cambio.fila.a_contacto()?;
        if let Some(evento) = auditoria::al_editar(
            autor,
            empresa,
            &nuevo,
            cambio.nombre_antes.as_deref(),
            documento_antes,
        )? {
            auditoria::anotar(&mut tx, &evento).await?;
        }
        tx.commit().await.map_err(error_almacen)?;
        Ok(nuevo)
    }

    /// Un solo `WITH` en una transacción: devuelve el contacto que ya tiene ese teléfono o lo crea con él como identidad
    /// principal. Si otro pedido a la vez creó el mismo teléfono, la base rechaza el `INSERT` de la identidad por
    /// `identidades_unicas`, esta transacción se deshace entera (no queda un contacto huérfano) y se vuelve a buscar:
    /// ahora el contacto del otro ya está confirmado. Anota `crear` solo cuando crea.
    async fn buscar_o_crear_por_telefono(
        &self,
        autor: &Autor,
        empresa: EmpresaId,
        telefono: &Telefono,
    ) -> Result<(Contacto, bool), ErrorGuardar> {
        for _ in 0..INTENTOS_DE_BUSCAR_O_CREAR {
            let mut tx = transaccion_de(&self.pool, empresa).await?;
            let resultado: Result<(Uuid, bool), sqlx::Error> = sqlx::query_as(
                "WITH existente AS (
                     SELECT contacto_id AS id FROM contactos.contacto_identidades
                     WHERE empresa_id = $1 AND tipo = 'telefono' AND valor = $2),
                 nuevo AS (
                     INSERT INTO contactos.contactos (empresa_id)
                     SELECT $1 WHERE NOT EXISTS (SELECT 1 FROM existente)
                     RETURNING id),
                 identidad AS (
                     INSERT INTO contactos.contacto_identidades (empresa_id, contacto_id, tipo, valor, es_principal)
                     SELECT $1, id, 'telefono', $2, true FROM nuevo)
                 SELECT id, true FROM nuevo UNION ALL SELECT id, false FROM existente",
            )
            .bind(empresa.valor())
            .bind(telefono.como_texto())
            .fetch_one(&mut *tx)
            .await;
            let (id, creado) = match resultado {
                Ok(r) => r,
                // Perdió la carrera: la transacción se deshace al soltarla y el siguiente intento encuentra al ganador.
                Err(e) if viola_unica(&e, "identidades_unicas") => continue,
                Err(e) => return Err(error_al_guardar(e)),
            };
            let fila = leer_fila(&mut tx, empresa, ContactoId::desde(id))
                .await?
                .ok_or_else(no_aparece)?;
            let contacto = fila.a_contacto()?;
            if creado {
                auditoria::anotar(&mut tx, &auditoria::al_crear(autor, empresa, &contacto)?).await?;
            }
            tx.commit().await.map_err(error_almacen)?;
            return Ok((contacto, creado));
        }
        // Perder la carrera tres veces seguidas no es una falla interna: el contacto del que ganó existe, pero no se pudo
        // leer a tiempo. Se responde «no disponible» (503) y quien llama puede reintentar.
        Err(ErrorGuardar::Almacen(ErrorAlmacen::NoDisponible))
    }
}

impl GuardarConsentimiento for EscrituraContactosPg {
    /// En una transacción fijada a la empresa: un `INSERT` en el historial con la hora del servidor (`registrado_en`) y su
    /// fila de auditoría. Nunca toca las filas anteriores. Si el contacto no es de la empresa, la clave foránea
    /// `consentimientos_contacto` lo rechaza.
    async fn registrar(
        &self,
        autor: &Autor,
        empresa: EmpresaId,
        contacto: ContactoId,
        nuevo: &NuevoConsentimiento,
    ) -> Result<Consentimiento, ErrorGuardar> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let registrado_en: OffsetDateTime = sqlx::query_scalar(
            "INSERT INTO contactos.consentimientos (empresa_id, contacto_id, finalidad, canal, otorgado, fuente)
             VALUES ($1, $2, $3, $4, $5, $6)
             RETURNING registrado_en",
        )
        .bind(empresa.valor())
        .bind(contacto.valor())
        .bind(nuevo.finalidad.como_texto())
        .bind(nuevo.canal.como_texto())
        .bind(nuevo.otorgado)
        .bind(&nuevo.fuente)
        .fetch_one(&mut *tx)
        .await
        .map_err(error_al_guardar)?;
        let registrado = Consentimiento {
            finalidad: nuevo.finalidad,
            canal: nuevo.canal,
            otorgado: nuevo.otorgado,
            fuente: nuevo.fuente.clone(),
            registrado_en,
        };
        let evento = auditoria::al_registrar_consentimiento(autor, empresa, contacto.valor(), &registrado)?;
        auditoria::anotar(&mut tx, &evento).await?;
        tx.commit().await.map_err(error_almacen)?;
        Ok(registrado)
    }
}

impl RegistrarAuditoria for EscrituraContactosPg {
    /// Guarda un evento suelto de una empresa en `contactos.auditoria`, en su propia transacción, con
    /// [`plataforma::auditoria::registrar_suelto`].
    async fn registrar(&self, evento: &EventoAuditoria) -> Result<(), ErrorAlmacen> {
        plataforma::auditoria::registrar_suelto(&self.pool, auditoria::SQL_INSERTAR, evento).await
    }
}
