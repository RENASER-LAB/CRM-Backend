//! Lado de los comandos del adaptador de usuarios: escribe membresías en PostgreSQL con seguridad por fila. Toda
//! operación corre en una transacción fijada a su empresa ([`transaccion_de`]): las políticas solo dejan ver y
//! escribir esa empresa. Implementa [`GuardarMiembro`] y [`GuardarRolesBase`]; lo que solo lee está en `lectura.rs`.

use crate::filas::{FilaMiembro, leer_fila};
use kernel::{EmpresaId, ErrorAlmacen, RolId, UsuarioId, Version};
use plataforma::bd::{error_almacen, transaccion_de, viola_foranea, viola_unica};
use sqlx::PgPool;
use usuarios_application::ports::outbound::{ErrorGuardar, GuardarMiembro, GuardarRolesBase};
use usuarios_domain::{EstadoMembresia, Miembro, NuevoMiembro, ROLES_BASE, permisos_iniciales};
use uuid::Uuid;

/// Escribe una membresía (`INSERT` o `UPDATE` sin `RETURNING`) y devuelve cómo quedó, en una sola sentencia: la
/// escritura va en un `WITH` y el `SELECT` lee su `RETURNING` con la persona y el rol.
macro_rules! miembro_escrito_sql {
    ($escritura:literal) => {
        concat!(
            "WITH escrita AS (",
            $escritura,
            " RETURNING empresa_id, usuario_id, rol_id, nombre, estado, version, creado_en) ",
            miembro_sql!("escrita")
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
    /// que ya devuelve la membresía armada. La base rechaza una segunda membresía y un rol de otra empresa.
    async fn agregar(
        &self,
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
        let fila: Option<FilaMiembro> = sqlx::query_as(miembro_escrito_sql!(
            "INSERT INTO usuarios.membresias (empresa_id, usuario_id, rol_id, nombre) VALUES ($1, $2, $3, $4)"
        ))
        .bind(empresa.valor())
        .bind(usuario)
        .bind(rol.valor())
        .bind(n.nombre.como_texto())
        .fetch_optional(&mut *tx)
        .await
        .map_err(error_al_guardar)?;
        tx.commit().await.map_err(error_almacen)?;
        fila.map(FilaMiembro::a_miembro).transpose()?.ok_or_else(|| {
            ErrorGuardar::Almacen(ErrorAlmacen::Interno("membresía recién creada no aparece".into()))
        })
    }

    /// Un solo `UPDATE … RETURNING` que exige la versión y ya devuelve la membresía armada. Si no toca filas, lee con
    /// [`leer_fila`] para decir si no existe o si la versión cambió (solo en ese camino hay una segunda sentencia).
    async fn cambiar_rol(
        &self,
        empresa: EmpresaId,
        usuario: UsuarioId,
        rol: RolId,
        version: Version,
    ) -> Result<Miembro, ErrorGuardar> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let cambiada: Option<FilaMiembro> = sqlx::query_as(miembro_escrito_sql!(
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
            Some(f) => Ok(f.a_miembro()?),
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
    /// fila, la persona no está en la empresa.
    async fn cambiar_estado(
        &self,
        empresa: EmpresaId,
        usuario: UsuarioId,
        estado: EstadoMembresia,
    ) -> Result<Miembro, ErrorGuardar> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let actual: Option<FilaMiembro> = sqlx::query_as(miembro_escrito_sql!(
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
        tx.commit().await.map_err(error_almacen)?;
        actual
            .map(FilaMiembro::a_miembro)
            .transpose()?
            .ok_or(ErrorGuardar::NoExiste)
    }
}

impl GuardarRolesBase for EscrituraUsuariosPg {
    /// Un solo `INSERT` en una transacción fijada a la empresa: crea los [`ROLES_BASE`] que falten y, solo a los que
    /// acaba de crear, les da sus [`permisos_iniciales`] (un `WITH` lee lo que insertó con `RETURNING`). `ON CONFLICT DO
    /// NOTHING` deja los roles que ya existen sin tocar y no los devuelve, así que repetirlo no duplica nada ni
    /// devuelve un permiso que el Administrador ya le quitó a un rol. Dos pedidos a la vez: el que pierde la carrera no
    /// recibe filas del rol y no agrega permisos.
    async fn asegurar_roles_base(&self, empresa: EmpresaId) -> Result<(), ErrorAlmacen> {
        let (roles, permisos): (Vec<&str>, Vec<&str>) = ROLES_BASE
            .into_iter()
            .flat_map(|rol| {
                permisos_iniciales(rol)
                    .into_iter()
                    .map(move |p| (rol, p.codigo()))
            })
            .unzip();
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        sqlx::query(
            "WITH nuevos AS (
                 INSERT INTO usuarios.roles (empresa_id, nombre, es_sistema)
                 SELECT $1, nombre, true FROM unnest($2::text[]) AS nombre
                 ON CONFLICT ON CONSTRAINT roles_nombre_unico DO NOTHING
                 RETURNING id, nombre)
             INSERT INTO usuarios.rol_permisos (empresa_id, rol_id, permiso_codigo)
             SELECT $1, n.id, p.permiso
             FROM nuevos n
             JOIN unnest($3::text[], $4::text[]) AS p(rol, permiso) ON p.rol = n.nombre",
        )
        .bind(empresa.valor())
        .bind(ROLES_BASE.as_slice())
        .bind(roles)
        .bind(permisos)
        .execute(&mut *tx)
        .await
        .map_err(error_almacen)?;
        tx.commit().await.map_err(error_almacen)
    }
}
