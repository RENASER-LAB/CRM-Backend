//! Lado de los comandos del adaptador de empresas: escribe en PostgreSQL con SQLx (esquema `empresas`) y carga la
//! entidad para decidir sobre ella. Implementa [`GuardarEmpresa`], [`CargarEmpresa`] y [`RegistrarAuditoria`] y traduce
//! los errores de la base a los del puerto. Cada cambio corre en UNA transacción con su fila de `empresas.auditoria`
//! (013-R9): si falla el cambio no se anota nada y si falla la fila se deshace el cambio. Lo que solo lee está en
//! `lectura.rs`.

use crate::auditoria::{self, Cambio};
use crate::filas::{Fila, leer_fila};
use empresas_application::ports::outbound::{CargarEmpresa, ErrorGuardar, GuardarEmpresa};
use empresas_domain::{CambiosEmpresa, Empresa, EstadoEmpresa, Nombre, NuevaEmpresa, Ruc, ZonaHoraria};
use kernel::{Autor, EmpresaId, ErrorAlmacen, EventoAuditoria, RegistrarAuditoria, Version};
use plataforma::bd::{error_almacen, fijar_empresa, transaccion, transaccion_de, viola_unica};
use sqlx::PgPool;

/// Escritura de empresas en PostgreSQL.
#[derive(Clone)]
pub struct EscrituraEmpresasPg {
    pool: PgPool,
}

impl EscrituraEmpresasPg {
    pub fn nuevo(pool: PgPool) -> Self {
        Self { pool }
    }

    /// ¿PostgreSQL conoce esa zona horaria? Solo se pregunta cuando una edición no tocó nada y hay que decir por qué.
    async fn zona_existe(&self, zona: &ZonaHoraria) -> Result<bool, ErrorAlmacen> {
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM pg_timezone_names WHERE name = $1)")
            .bind(zona.como_texto())
            .fetch_one(&self.pool)
            .await
            .map_err(error_almacen)
    }

    /// Distingue por qué un `UPDATE … WHERE version = $n` no tocó nada, en este orden: la empresa no existe, la zona
    /// horaria que se pidió no existe, o la versión cambió.
    async fn por_que_no_se_edito(
        &self,
        id: EmpresaId,
        zona: Option<&ZonaHoraria>,
    ) -> Result<ErrorGuardar, ErrorAlmacen> {
        if self.por_id(id).await?.is_none() {
            return Ok(ErrorGuardar::NoExiste);
        }
        match zona {
            Some(z) if !self.zona_existe(z).await? => Ok(ErrorGuardar::ZonaHorariaDesconocida),
            _ => Ok(ErrorGuardar::ConflictoVersion),
        }
    }
}

/// Traduce el error de escribir: slug o RUC repetidos por su restricción única; lo demás, con [`error_almacen`].
fn error_al_guardar(e: sqlx::Error) -> ErrorGuardar {
    if viola_unica(&e, "empresas_slug_unico") {
        ErrorGuardar::SlugRepetido
    } else if viola_unica(&e, "empresas_ruc_unico") {
        ErrorGuardar::RucRepetido
    } else {
        ErrorGuardar::Almacen(error_almacen(e))
    }
}

impl GuardarEmpresa for EscrituraEmpresasPg {
    /// En una transacción: un solo `INSERT … SELECT … WHERE EXISTS` que solo inserta si PostgreSQL conoce la zona
    /// horaria (así no se guarda una zona que después no sirve para mostrar horas); la base pone id, estado, versión y
    /// fecha. Si no inserta ninguna fila, es porque la zona no existe. Con el id nuevo fija la empresa de la
    /// transacción (la auditoría tiene seguridad por fila) y anota `crear` con [`auditoria::al_crear`].
    async fn crear(&self, autor: &Autor, n: &NuevaEmpresa) -> Result<Empresa, ErrorGuardar> {
        let sql = concat!(
            "INSERT INTO empresas.empresas (nombre, slug, ruc, zona_horaria)
             SELECT $1::text, $2::text, $3::text, $4::text
             WHERE EXISTS (SELECT 1 FROM pg_timezone_names WHERE name = $4::text)
             RETURNING ",
            columnas!(),
            ""
        );
        let mut tx = transaccion(&self.pool).await?;
        let fila: Option<Fila> = sqlx::query_as(sql)
            .bind(n.nombre.como_texto())
            .bind(n.slug.como_texto())
            .bind(n.ruc.as_ref().map(Ruc::como_texto))
            .bind(n.zona_horaria.como_texto())
            .fetch_optional(&mut *tx)
            .await
            .map_err(error_al_guardar)?;
        let fila = fila.ok_or(ErrorGuardar::ZonaHorariaDesconocida)?;
        fijar_empresa(&mut tx, EmpresaId::desde(fila.id)).await?;
        auditoria::anotar(&mut tx, &auditoria::al_crear(autor, &fila)?).await?;
        tx.commit().await.map_err(error_almacen)?;
        Ok(fila.a_empresa()?)
    }

    /// En una transacción fijada a la empresa: un solo `UPDATE` que exige la versión y, si cambia la zona, que
    /// PostgreSQL la conozca; sube la versión y devuelve también los valores de antes (`old.`). Si cambia algún campo
    /// anota `editar` con [`Cambio::al_editar`] (si se pidió lo mismo que ya había, sube la versión y no anota). Si no toca filas, [`Self::por_que_no_se_edito`] dice por qué (solo en ese
    /// camino hay más sentencias) y no se anota nada.
    async fn editar(
        &self,
        autor: &Autor,
        id: EmpresaId,
        c: &CambiosEmpresa,
        version: Version,
    ) -> Result<Empresa, ErrorGuardar> {
        let sql = concat!(
            "UPDATE empresas.empresas SET
                nombre = COALESCE($2, nombre),
                ruc = CASE WHEN $3 THEN $4 ELSE ruc END,
                zona_horaria = COALESCE($5, zona_horaria),
                version = version + 1,
                actualizado_en = now()
             WHERE id = $1 AND version = $6
               AND ($5::text IS NULL OR EXISTS (SELECT 1 FROM pg_timezone_names WHERE name = $5::text))
             RETURNING ",
            con_antes!(),
            ""
        );
        let mut tx = transaccion_de(&self.pool, id).await?;
        let fila: Option<Cambio> = sqlx::query_as(sql)
            .bind(id.valor())
            .bind(c.nombre.as_ref().map(Nombre::como_texto))
            .bind(c.ruc.is_some())
            .bind(c.ruc.as_ref().and_then(|r| r.as_ref().map(Ruc::como_texto)))
            .bind(c.zona_horaria.as_ref().map(ZonaHoraria::como_texto))
            .bind(version.0)
            .fetch_optional(&mut *tx)
            .await
            .map_err(error_al_guardar)?;
        let Some(cambio) = fila else {
            drop(tx);
            return Err(self.por_que_no_se_edito(id, c.zona_horaria.as_ref()).await?);
        };
        if let Some(evento) = cambio.al_editar(autor)? {
            auditoria::anotar(&mut tx, &evento).await?;
        }
        tx.commit().await.map_err(error_almacen)?;
        Ok(cambio.ahora.a_empresa()?)
    }

    /// Lleva la empresa al estado dado con un solo `UPDATE … RETURNING`, siempre (cambie o no), en una transacción
    /// fijada a la empresa. La versión y la fecha solo se tocan si el estado de verdad cambia (`CASE WHEN estado <> $2`;
    /// en un `UPDATE`, el lado derecho ve la fila de antes): dos suspensiones a la vez suben la versión una sola vez y
    /// repetirla devuelve lo mismo. Solo si cambió anota `suspender` o `activar` ([`Cambio::al_cambiar_estado`]). Sin
    /// fila, [`ErrorGuardar::NoExiste`].
    async fn cambiar_estado(
        &self,
        autor: &Autor,
        id: EmpresaId,
        estado: EstadoEmpresa,
    ) -> Result<Empresa, ErrorGuardar> {
        let sql = concat!(
            "UPDATE empresas.empresas SET
                version = CASE WHEN estado <> $2 THEN version + 1 ELSE version END,
                actualizado_en = CASE WHEN estado <> $2 THEN now() ELSE actualizado_en END,
                estado = $2
             WHERE id = $1 RETURNING ",
            con_antes!(),
            ""
        );
        let mut tx = transaccion_de(&self.pool, id).await?;
        let fila: Option<Cambio> = sqlx::query_as(sql)
            .bind(id.valor())
            .bind(estado.como_texto())
            .fetch_optional(&mut *tx)
            .await
            .map_err(error_al_guardar)?;
        let cambio = fila.ok_or(ErrorGuardar::NoExiste)?;
        if let Some(evento) = cambio.al_cambiar_estado(autor)? {
            auditoria::anotar(&mut tx, &evento).await?;
        }
        tx.commit().await.map_err(error_almacen)?;
        Ok(cambio.ahora.a_empresa()?)
    }
}

impl RegistrarAuditoria for EscrituraEmpresasPg {
    /// Guarda un evento suelto de una empresa en su propia transacción con [`plataforma::auditoria::registrar_suelto`].
    async fn registrar(&self, evento: &EventoAuditoria) -> Result<(), ErrorAlmacen> {
        plataforma::auditoria::registrar_suelto(&self.pool, auditoria::SQL_INSERTAR, evento).await
    }
}

impl CargarEmpresa for EscrituraEmpresasPg {
    /// Lee la fila con [`leer_fila`] y la vuelve a validar como entidad con [`Fila::a_empresa`].
    async fn por_id(&self, id: EmpresaId) -> Result<Option<Empresa>, ErrorAlmacen> {
        leer_fila(&self.pool, id).await?.map(Fila::a_empresa).transpose()
    }
}
