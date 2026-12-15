//! Lado de los comandos del adaptador de usuarios: escribe membresías en PostgreSQL con seguridad por fila. Toda
//! operación corre en una transacción fijada a su empresa ([`transaccion_de`]): las políticas solo dejan ver y
//! escribir esa empresa. Implementa [`GuardarMiembro`], [`GuardarRolesBase`] y [`RegistrarAuditoria`]; cada cambio de
//! membresía anota su fila de `usuarios.auditoria` en esa MISMA transacción (013-R9). Lo que solo lee está en
//! `lectura.rs`.

use crate::auditoria::{self, FilaCambio};
use crate::filas::leer_fila;
use kernel::{
    Autor, EmpresaId, ErrorAlmacen, EventoAuditoria, RegistrarAuditoria, RolId, UsuarioId, Version,
};
use plataforma::bd::{error_almacen, transaccion_de, viola_foranea, viola_unica};
use sqlx::PgPool;
use usuarios_application::ports::outbound::{ErrorGuardar, GuardarMiembro, GuardarRolesBase};
use usuarios_domain::{EstadoMembresia, Miembro, NuevoMiembro, ROLES_BASE};
use uuid::Uuid;

/// Escribe una membresía (`INSERT` o `UPDATE` sin `RETURNING`) y devuelve cómo quedó, en una sola sentencia: la
/// escritura va en un `WITH` y el `SELECT` lee su `RETURNING` con la persona y el rol. Trae también el rol y el estado de
/// ANTES (`old.`, PostgreSQL 18; en un `INSERT` vienen vacíos): es lo que necesita [`FilaCambio`] para anotar qué cambió.
macro_rules! miembro_escrito_sql {
    ($escritura:literal) => {
        concat!(
            "WITH escrita AS (",
            $escritura,
            " RETURNING empresa_id, usuario_id, rol_id, nombre, estado, version, creado_en,
                         old.rol_id AS rol_antes, old.estado AS estado_antes) ",
            miembro_sql!("escrita", ", m.rol_antes, m.estado_antes")
        )
    };
}

/// Escritura de membresías en PostgreSQL.
#[derive(Clone)]
pub struct EscrituraUsuariosPg {
    pool: PgPool,
}

impl EscrituraUsuariosPg {
    pub fn nuevo(pool: PgPool) -> Self {
        Self { pool }
    }
}

/// Traduce el error de escribir una membresía por el nombre de su restricción.
fn error_al_guardar(e: sqlx::Error) -> ErrorGuardar {
    if viola_unica(&e, "membresias_unica") {
        ErrorGuardar::YaEsMiembro
    } else if viola_foranea(&e, "membresias_rol") {
        ErrorGuardar::RolNoExiste
    } else {
        ErrorGuardar::Almacen(error_almacen(e))
    }
}

impl GuardarMiembro for EscrituraUsuariosPg {
    /// En una transacción: crea la persona si su correo es nuevo (si ya existe, la reutiliza sin tocar su fila, que es
    /// compartida entre empresas) y la suma a la empresa con el nombre que esta le da (issue #3), con un solo `INSERT`
    /// que ya devuelve la membresía armada, y anota `agregar` con [`FilaCambio::al_agregar`]. La base rechaza una segunda
    /// membresía y un rol de otra empresa.
    async fn agregar(
        &self,
        autor: &Autor,
        empresa: EmpresaId,
        n: &NuevoMiembro,
        rol: RolId,
    ) -> Result<Miembro, ErrorGuardar> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let nuevo: Option<Uuid> = sqlx::query_scalar(
            "INSERT INTO usuarios.usuarios (email, nombre) VALUES ($1, $2)
             ON CONFLICT ON CONSTRAINT usuarios_email_unico DO NOTHING
             RETURNING id",
        )
        .bind(n.correo.como_texto())
        .bind(n.nombre.como_texto())
        .fetch_optional(&mut *tx)
        .await
        .map_err(error_almacen)?;
        let usuario: Uuid = match nuevo {
            Some(id) => id,
            None => sqlx::query_scalar("SELECT id FROM usuarios.usuarios WHERE email = $1")
                .bind(n.correo.como_texto())
                .fetch_one(&mut *tx)
                .await
                .map_err(error_almacen)?,
        };
        let fila: Option<FilaCambio> = sqlx::query_as(miembro_escrito_sql!(
            "INSERT INTO usuarios.membresias (empresa_id, usuario_id, rol_id, nombre) VALUES ($1, $2, $3, $4)"
        ))
        .bind(empresa.valor())
        .bind(usuario)
        .bind(rol.valor())
        .bind(n.nombre.como_texto())
        .fetch_optional(&mut *tx)
        .await
        .map_err(error_al_guardar)?;
        let cambio = fila.ok_or_else(|| {
            ErrorGuardar::Almacen(ErrorAlmacen::Interno("membresía recién creada no aparece".into()))
        })?;
        auditoria::anotar(&mut tx, &cambio.al_agregar(autor, empresa)?).await?;
        tx.commit().await.map_err(error_almacen)?;
        Ok(cambio.fila.a_miembro()?)
    }

    /// Un solo `UPDATE … RETURNING` que exige la versión y ya devuelve la membresía armada. Si no toca filas, lee con
    /// [`leer_fila`] para decir si no existe o si la versión cambió (solo en ese camino hay una segunda sentencia y no se
    /// anota nada). Si cambió el rol, anota `cambiar_rol` con [`FilaCambio::al_cambiar_rol`]; si se pidió el mismo, sube la versión y no anota.
    async fn cambiar_rol(
        &self,
        autor: &Autor,
        empresa: EmpresaId,
        usuario: UsuarioId,
        rol: RolId,
        version: Version,
    ) -> Result<Miembro, ErrorGuardar> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let cambiada: Option<FilaCambio> = sqlx::query_as(miembro_escrito_sql!(
            "UPDATE usuarios.membresias SET rol_id = $3, version = version + 1, actualizado_en = now()
             WHERE empresa_id = $1 AND usuario_id = $2 AND version = $4"
        ))
        .bind(empresa.valor())
        .bind(usuario.valor())
        .bind(rol.valor())
        .bind(version.0)
        .fetch_optional(&mut *tx)
        .await
        .map_err(error_al_guardar)?;
        let resultado = match cambiada {
            Some(c) => {
                if let Some(evento) = c.al_cambiar_rol(autor, empresa)? {
                    auditoria::anotar(&mut tx, &evento).await?;
                }
                Ok(c.fila.a_miembro()?)
            }
            None => match leer_fila(&mut tx, empresa, usuario).await? {
                Some(_) => Err(ErrorGuardar::ConflictoVersion),
                None => Err(ErrorGuardar::NoExiste),
            },
        };
        tx.commit().await.map_err(error_almacen)?;
        resultado
    }

    /// Lleva la membresía al estado dado con un solo `UPDATE … RETURNING`, siempre (cambie o no). La versión y la fecha
    /// solo se tocan si el estado de verdad cambia (`CASE WHEN estado <> $3`; en un `UPDATE`, el lado derecho ve la fila
    /// de antes): dos suspensiones a la vez suben la versión una sola vez y repetirla devuelve lo mismo. Si no hay
    /// fila, la persona no está en la empresa. Solo si cambió anota `suspender` o `activar`
    /// ([`FilaCambio::al_cambiar_estado`]).
    async fn cambiar_estado(
        &self,
        autor: &Autor,
        empresa: EmpresaId,
        usuario: UsuarioId,
        estado: EstadoMembresia,
    ) -> Result<Miembro, ErrorGuardar> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let actual: Option<FilaCambio> = sqlx::query_as(miembro_escrito_sql!(
            "UPDATE usuarios.membresias SET
                version = CASE WHEN estado <> $3 THEN version + 1 ELSE version END,
                actualizado_en = CASE WHEN estado <> $3 THEN now() ELSE actualizado_en END,
                estado = $3
             WHERE empresa_id = $1 AND usuario_id = $2"
        ))
        .bind(empresa.valor())
        .bind(usuario.valor())
        .bind(estado.como_texto())
        .fetch_optional(&mut *tx)
        .await
        .map_err(error_al_guardar)?;
        let cambio = actual.ok_or(ErrorGuardar::NoExiste)?;
        if let Some(evento) = cambio.al_cambiar_estado(autor, empresa)? {
            auditoria::anotar(&mut tx, &evento).await?;
        }
        tx.commit().await.map_err(error_almacen)?;
        Ok(cambio.fila.a_miembro()?)
    }
}

impl GuardarRolesBase for EscrituraUsuariosPg {
    /// Un solo `INSERT` de los [`ROLES_BASE`] en una transacción fijada a la empresa. `ON CONFLICT DO NOTHING` deja los
    /// que ya existen y hace que dos pedidos a la vez no los dupliquen: repetirlo es seguro.
    async fn asegurar_roles_base(&self, empresa: EmpresaId) -> Result<(), ErrorAlmacen> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        sqlx::query(
            "INSERT INTO usuarios.roles (empresa_id, nombre, es_sistema)
             SELECT $1, nombre, true FROM unnest($2::text[]) AS nombre
             ON CONFLICT ON CONSTRAINT roles_nombre_unico DO NOTHING",
        )
        .bind(empresa.valor())
        .bind(ROLES_BASE.as_slice())
        .execute(&mut *tx)
        .await
        .map_err(error_almacen)?;
        tx.commit().await.map_err(error_almacen)
    }
}

impl RegistrarAuditoria for EscrituraUsuariosPg {
    /// Guarda un evento suelto de una empresa en `usuarios.auditoria`, en su propia transacción, con
    /// [`plataforma::auditoria::registrar_suelto`].
    async fn registrar(&self, evento: &EventoAuditoria) -> Result<(), ErrorAlmacen> {
        plataforma::auditoria::registrar_suelto(&self.pool, auditoria::SQL_INSERTAR, evento).await
    }
}
