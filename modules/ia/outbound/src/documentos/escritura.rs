//! Los comandos de documentos en PostgreSQL: subir (documento, fragmentos, roles y auditoría en una transacción), cambiar el
//! estado y reemplazar los roles, cada uno con su fila en `ia.auditoria` en la misma transacción. Implementa
//! `GuardarDocumento` y `GuardarRolesDocumento`; los usa `ServicioComandosDocumentos`. El SQL va siempre con parámetros.

use super::DocumentosPg;
use ia_application::{EstadoActual, GuardarDocumento, GuardarRolesDocumento, ResultadoSubida};
use ia_domain::{DocumentoId, EstadoDocumento, MAX_DOCUMENTOS_EMPRESA, NuevoDocumento, RolesDocumento};
use kernel::{Autor, Cambios, EmpresaId, ErrorAlmacen, EventoAuditoria, MarcaId, RolId, UsuarioId};
use plataforma::bd::{error_almacen, transaccion_de};
use serde_json::{Value, json};
use sqlx::PgConnection;
use uuid::Uuid;

/// El `INSERT` en `ia.auditoria`, con la forma común de todos los módulos.
const SQL_AUDITAR: &str = plataforma::sql_insertar_auditoria!("ia");
/// Lo que cambia es el documento: su `entidad_id` es el id del documento, como lo nombra la API.
const ENTIDAD: &str = "documento";

/// Un candado por empresa mientras dura la transacción: dos subidas a la vez no pasan juntas el tope de documentos.
const SQL_CANDADO: &str = "SELECT pg_advisory_xact_lock(hashtextextended('ia.documentos:' || $1::text, 0))";
const SQL_POR_ORIGEN: &str = "SELECT id FROM ia.documentos WHERE empresa_id = $1 AND origen = $2";
const SQL_CONTAR: &str = "SELECT count(*) FROM ia.documentos WHERE empresa_id = $1";
const SQL_CREAR: &str = "INSERT INTO ia.documentos (empresa_id, marca_id, titulo, origen, tema, creado_por)
    VALUES ($1, $2, $3, $4, $5, $6) RETURNING id";
/// Los fragmentos en orden desde 0, en una sola sentencia.
const SQL_FRAGMENTOS: &str = "INSERT INTO ia.documento_fragmentos (empresa_id, documento_id, orden, texto)
    SELECT $1, $2, (x.n - 1)::integer, x.texto FROM unnest($3::text[]) WITH ORDINALITY AS x(texto, n)";
const SQL_ROLES_AGREGAR: &str = "INSERT INTO ia.documento_roles (empresa_id, documento_id, rol_id)
    SELECT $1, $2, unnest($3::uuid[]) ON CONFLICT DO NOTHING";
const SQL_ROLES_QUITAR: &str = "DELETE FROM ia.documento_roles
    WHERE empresa_id = $1 AND documento_id = $2 AND NOT (rol_id = ANY($3::uuid[]))";
const SQL_ROLES_DE: &str =
    "SELECT rol_id FROM ia.documento_roles WHERE empresa_id = $1 AND documento_id = $2 ORDER BY rol_id";
/// El documento existe y queda bloqueado hasta el fin de la transacción (dos cambios de roles a la vez se ordenan).
const SQL_BLOQUEAR: &str = "SELECT id FROM ia.documentos WHERE empresa_id = $1 AND id = $2 FOR UPDATE";
const SQL_ESTADO: &str = "SELECT d.estado, EXISTS (SELECT 1 FROM ia.documento_fragmentos f
        WHERE f.empresa_id = d.empresa_id AND f.documento_id = d.id AND f.embedding IS NULL) AS quedan
    FROM ia.documentos d WHERE d.empresa_id = $1 AND d.id = $2";
/// Cambia el estado solo si sigue en `$3`. Al volver a `procesando` empieza de cero: sin intentos, sin motivo y sin espera.
const SQL_CAMBIAR_ESTADO: &str = "UPDATE ia.documentos SET estado = $4,
        intentos = CASE WHEN $4 = 'procesando' THEN 0 ELSE intentos END,
        motivo_fallo = CASE WHEN $4 = 'procesando' THEN NULL ELSE motivo_fallo END,
        siguiente_intento_en = CASE WHEN $4 = 'procesando' THEN NULL ELSE siguiente_intento_en END
    WHERE empresa_id = $1 AND id = $2 AND estado = $3";

/// Un error al armar la fila de auditoría es una falla nuestra: interno.
fn interno(e: kernel::ErrorAuditoria) -> ErrorAlmacen {
    ErrorAlmacen::Interno(format!("auditoría de documento inválida: {e}"))
}

/// Inserta el evento `accion` sobre el documento con `antes` y `despues`, en la transacción del cambio. Nunca lleva el
/// texto del documento.
async fn auditar(
    con: &mut PgConnection,
    empresa: EmpresaId,
    autor: &Autor,
    accion: &'static str,
    documento: Uuid,
    antes: Value,
    despues: Value,
) -> Result<(), ErrorAlmacen> {
    let evento = EventoAuditoria::nuevo(empresa, autor.clone(), accion, ENTIDAD)
        .sobre(documento)
        .con_cambios(Cambios::nuevo(antes, despues).map_err(interno)?);
    plataforma::auditoria::insertar(con, SQL_AUDITAR, &evento).await
}

/// Convierte los roles para las consultas con arreglos de UUID y la auditoría.
fn uuids(roles: &[RolId]) -> Vec<Uuid> {
    roles.iter().map(|r| r.valor()).collect()
}

impl GuardarDocumento for DocumentosPg {
    /// En una transacción de la empresa: candado ([`SQL_CANDADO`]), el mismo `origen` devuelve el que existe, el tope de
    /// [`MAX_DOCUMENTOS_EMPRESA`], y luego el documento, sus fragmentos, sus roles y la auditoría. O queda todo o nada.
    async fn subir(
        &self,
        empresa: EmpresaId,
        documento: &NuevoDocumento,
        roles: &RolesDocumento,
        autor: &Autor,
    ) -> Result<ResultadoSubida, ErrorAlmacen> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        sqlx::query(SQL_CANDADO)
            .bind(empresa.valor())
            .execute(&mut *tx)
            .await
            .map_err(error_almacen)?;
        let existente: Option<Uuid> = sqlx::query_scalar(SQL_POR_ORIGEN)
            .bind(empresa.valor())
            .bind(documento.origen())
            .fetch_optional(&mut *tx)
            .await
            .map_err(error_almacen)?;
        if let Some(id) = existente {
            tx.commit().await.map_err(error_almacen)?;
            return Ok(ResultadoSubida::YaExistia(DocumentoId::desde(id)));
        }
        let cuantos: i64 = sqlx::query_scalar(SQL_CONTAR)
            .bind(empresa.valor())
            .fetch_one(&mut *tx)
            .await
            .map_err(error_almacen)?;
        if cuantos >= MAX_DOCUMENTOS_EMPRESA {
            tx.commit().await.map_err(error_almacen)?;
            return Ok(ResultadoSubida::TopeAlcanzado);
        }
        let id: Uuid = sqlx::query_scalar(SQL_CREAR)
            .bind(empresa.valor())
            .bind(documento.marca().map(MarcaId::valor))
            .bind(documento.titulo())
            .bind(documento.origen())
            .bind(documento.tema())
            .bind(autor.usuario().map(UsuarioId::valor))
            .fetch_one(&mut *tx)
            .await
            .map_err(error_almacen)?;
        sqlx::query(SQL_FRAGMENTOS)
            .bind(empresa.valor())
            .bind(id)
            .bind(documento.fragmentos())
            .execute(&mut *tx)
            .await
            .map_err(error_almacen)?;
        sqlx::query(SQL_ROLES_AGREGAR)
            .bind(empresa.valor())
            .bind(id)
            .bind(uuids(roles.como_lista()))
            .execute(&mut *tx)
            .await
            .map_err(error_almacen)?;
        let despues = json!({
            "estado": EstadoDocumento::Procesando.como_texto(),
            "fragmentos": documento.fragmentos().len(),
            "roles": uuids(roles.como_lista()),
            "marca_id": documento.marca().map(MarcaId::valor),
        });
        auditar(&mut tx, empresa, autor, "subir", id, Value::Null, despues).await?;
        tx.commit().await.map_err(error_almacen)?;
        Ok(ResultadoSubida::Creado(DocumentoId::desde(id)))
    }

    /// [`SQL_ESTADO`] en una transacción corta de la empresa.
    async fn estado_actual(
        &self,
        empresa: EmpresaId,
        documento: DocumentoId,
    ) -> Result<Option<EstadoActual>, ErrorAlmacen> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let fila: Option<(String, bool)> = sqlx::query_as(SQL_ESTADO)
            .bind(empresa.valor())
            .bind(documento.valor())
            .fetch_optional(&mut *tx)
            .await
            .map_err(error_almacen)?;
        tx.commit().await.map_err(error_almacen)?;
        fila.map(|(estado, quedan)| {
            let estado = EstadoDocumento::desde_texto(&estado)
                .ok_or_else(|| ErrorAlmacen::Interno(format!("estado de documento desconocido: {estado}")))?;
            Ok(EstadoActual {
                estado,
                quedan_pendientes: quedan,
            })
        })
        .transpose()
    }

    /// [`SQL_CAMBIAR_ESTADO`] y, si cambió, la auditoría `accion` con el estado de antes y el de después.
    async fn cambiar_estado(
        &self,
        empresa: EmpresaId,
        documento: DocumentoId,
        antes: EstadoDocumento,
        despues: EstadoDocumento,
        accion: &'static str,
        autor: &Autor,
    ) -> Result<bool, ErrorAlmacen> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let cambiadas = sqlx::query(SQL_CAMBIAR_ESTADO)
            .bind(empresa.valor())
            .bind(documento.valor())
            .bind(antes.como_texto())
            .bind(despues.como_texto())
            .execute(&mut *tx)
            .await
            .map_err(error_almacen)?
            .rows_affected();
        if cambiadas == 0 {
            tx.rollback().await.map_err(error_almacen)?;
            return Ok(false);
        }
        auditar(
            &mut tx,
            empresa,
            autor,
            accion,
            documento.valor(),
            json!({"estado": antes.como_texto()}),
            json!({"estado": despues.como_texto()}),
        )
        .await?;
        tx.commit().await.map_err(error_almacen)?;
        Ok(true)
    }
}

impl GuardarRolesDocumento for DocumentosPg {
    /// Bloquea el documento ([`SQL_BLOQUEAR`]), lee los roles que tenía, quita los que sobran y agrega los nuevos. Si la
    /// lista cambió, anota los roles quitados y los agregados.
    async fn reemplazar_roles(
        &self,
        empresa: EmpresaId,
        documento: DocumentoId,
        roles: &RolesDocumento,
        autor: &Autor,
    ) -> Result<bool, ErrorAlmacen> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let existe: Option<Uuid> = sqlx::query_scalar(SQL_BLOQUEAR)
            .bind(empresa.valor())
            .bind(documento.valor())
            .fetch_optional(&mut *tx)
            .await
            .map_err(error_almacen)?;
        if existe.is_none() {
            tx.rollback().await.map_err(error_almacen)?;
            return Ok(false);
        }
        let antes: Vec<Uuid> = sqlx::query_scalar(SQL_ROLES_DE)
            .bind(empresa.valor())
            .bind(documento.valor())
            .fetch_all(&mut *tx)
            .await
            .map_err(error_almacen)?;
        let nuevos = uuids(roles.como_lista());
        for sql in [SQL_ROLES_QUITAR, SQL_ROLES_AGREGAR] {
            sqlx::query(sql)
                .bind(empresa.valor())
                .bind(documento.valor())
                .bind(&nuevos)
                .execute(&mut *tx)
                .await
                .map_err(error_almacen)?;
        }
        let quitados: Vec<&Uuid> = antes.iter().filter(|r| !nuevos.contains(r)).collect();
        let agregados: Vec<&Uuid> = nuevos.iter().filter(|r| !antes.contains(r)).collect();
        if !quitados.is_empty() || !agregados.is_empty() {
            auditar(
                &mut tx,
                empresa,
                autor,
                "cambiar_roles",
                documento.valor(),
                json!({"roles_quitados": quitados}),
                json!({"roles_agregados": agregados}),
            )
            .await?;
        }
        tx.commit().await.map_err(error_almacen)?;
        Ok(true)
    }
}
