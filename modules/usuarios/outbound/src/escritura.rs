//! Lado de los comandos del adaptador de usuarios: escribe membresías en PostgreSQL con seguridad por fila. Toda
//! operación corre en una transacción fijada a su empresa ([`transaccion_de`]): las políticas solo dejan ver y
//! escribir esa empresa. Implementa [`GuardarMiembro`], [`GuardarPermisosRol`] (reemplaza los permisos de un rol)
//! y [`GuardarRolesBase`] (roles base y sus permisos iniciales); lo que solo lee está en `lectura.rs`.

use crate::filas::{FilaMiembro, leer_fila};
use kernel::{EmpresaId, ErrorAlmacen, Permiso, RolId, UsuarioId, Version};
use plataforma::bd::{error_almacen, transaccion_de, viola_foranea, viola_unica};
use sqlx::PgPool;
use usuarios_application::ports::outbound::{
    ErrorGuardar, GuardarMiembro, GuardarPermisosRol, GuardarRolesBase,
};
use usuarios_domain::{
    EstadoMembresia, Miembro, NuevoMiembro, ROL_PROTEGIDO, ROLES_BASE, Rol, RolConPermisos, es_rol_protegido,
    permisos_iniciales,
};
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

impl GuardarPermisosRol for EscrituraUsuariosPg {
    /// Una sola sentencia en una transacción fijada a la empresa: un `UPDATE` de la versión del rol, solo si coincide y si
    /// no es el rol protegido, y, con lo que ese `UPDATE` devuelve, borra los permisos del catálogo que ya no van (no los
    /// códigos que este binario no conoce) y agrega los nuevos
    /// (`ON CONFLICT DO NOTHING` deja los que ya estaban). El `UPDATE` bloquea la fila del rol: dos cambios a la vez se
    /// ordenan y el segundo ve la versión vieja. Si no toca ninguna fila, una segunda lectura dice por qué: no existe, es
    /// el protegido o la versión cambió.
    async fn reemplazar_permisos(
        &self,
        empresa: EmpresaId,
        rol: RolId,
        permisos: &[Permiso],
        version: Version,
    ) -> Result<RolConPermisos, ErrorGuardar> {
        let puestos: Vec<&str> = permisos.iter().map(|p| p.codigo()).collect();
        // Solo se quitan los permisos que este binario conoce y no se piden: un código de una fase más nueva, que
        // este binario no ve, no se borra por un PUT de un binario viejo.
        let quitados: Vec<&str> = Permiso::TODOS
            .iter()
            .filter(|p| !permisos.contains(p))
            .map(|p| p.codigo())
            .collect();
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let cambiado: Option<(String, bool, i32)> = sqlx::query_as(
            "WITH rol AS (
                 UPDATE usuarios.roles SET version = version + 1
                 WHERE empresa_id = $1 AND id = $2 AND version = $3 AND nombre <> $4
                 RETURNING id, nombre, es_sistema, version),
             quitados AS (
                 DELETE FROM usuarios.rol_permisos rp USING rol
                 WHERE rp.empresa_id = $1 AND rp.rol_id = rol.id AND rp.permiso_codigo = ANY($6::text[])),
             puestos AS (
                 INSERT INTO usuarios.rol_permisos (empresa_id, rol_id, permiso_codigo)
                 SELECT $1, rol.id, codigo FROM rol, unnest($5::text[]) AS codigo
                 ON CONFLICT DO NOTHING)
             SELECT nombre, es_sistema, version FROM rol",
        )
        .bind(empresa.valor())
        .bind(rol.valor())
        .bind(version.0)
        .bind(ROL_PROTEGIDO)
        .bind(puestos)
        .bind(quitados)
        .fetch_optional(&mut *tx)
        .await
        .map_err(error_almacen)?;
        let resultado = match cambiado {
            Some((nombre, es_sistema, nueva)) => Ok(RolConPermisos {
                rol: Rol {
                    id: rol,
                    nombre,
                    es_sistema,
                },
                version: Version(nueva),
                permisos: permisos.to_vec(),
            }),
            None => {
                let nombre: Option<String> =
                    sqlx::query_scalar("SELECT nombre FROM usuarios.roles WHERE empresa_id = $1 AND id = $2")
                        .bind(empresa.valor())
                        .bind(rol.valor())
                        .fetch_optional(&mut *tx)
                        .await
                        .map_err(error_almacen)?;
                Err(match nombre {
                    None => ErrorGuardar::RolNoEncontrado,
                    Some(n) if es_rol_protegido(&n) => ErrorGuardar::RolProtegido,
                    Some(_) => ErrorGuardar::ConflictoVersion,
                })
            }
        };
        tx.commit().await.map_err(error_almacen)?;
        resultado
    }
}

impl GuardarRolesBase for EscrituraUsuariosPg {
    /// Una sola sentencia en una transacción fijada a la empresa. Crea los [`ROLES_BASE`] que falten y, solo a los que
    /// acaba de crear, les da sus [`permisos_iniciales`] (un `WITH` lee lo que insertó con `RETURNING`). `ON CONFLICT DO
    /// NOTHING` deja los roles que ya existen sin tocar y no los devuelve, así que repetirlo no duplica nada ni
    /// devuelve un permiso que el Administrador ya le quitó a un rol. Dos pedidos a la vez: el que pierde la carrera no
    /// recibe filas del rol y no agrega permisos.
    ///
    /// Además repara una sola cosa: si el rol protegido ([`ROL_PROTEGIDO`], el Administrador) existe con cero permisos
    /// (lo creó un binario anterior a la 0005), se le dan todos los del catálogo. Es seguro porque nadie puede cambiar sus
    /// permisos, así que cero solo puede ser un rol a medio crear; a ningún otro rol se le devuelve nada, porque un rol
    /// vacío puede ser lo que el Administrador quiso.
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
                 RETURNING id, nombre),
             iniciales AS (
                 INSERT INTO usuarios.rol_permisos (empresa_id, rol_id, permiso_codigo)
                 SELECT $1, n.id, p.permiso
                 FROM nuevos n
                 JOIN unnest($3::text[], $4::text[]) AS p(rol, permiso) ON p.rol = n.nombre)
             INSERT INTO usuarios.rol_permisos (empresa_id, rol_id, permiso_codigo)
             SELECT $1, r.id, p.codigo
             FROM usuarios.roles r CROSS JOIN usuarios.permisos p
             WHERE r.empresa_id = $1 AND r.nombre = $5
               AND NOT EXISTS (SELECT 1 FROM usuarios.rol_permisos rp
                               WHERE rp.empresa_id = r.empresa_id AND rp.rol_id = r.id)
             ON CONFLICT DO NOTHING",
        )
        .bind(empresa.valor())
        .bind(ROLES_BASE.as_slice())
        .bind(roles)
        .bind(permisos)
        .bind(ROL_PROTEGIDO)
        .execute(&mut *tx)
        .await
        .map_err(error_almacen)?;
        tx.commit().await.map_err(error_almacen)
    }
}
