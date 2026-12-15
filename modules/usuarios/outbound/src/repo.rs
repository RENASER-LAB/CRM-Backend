//! Repositorio de usuarios en PostgreSQL. Toda operación corre en una transacción fijada a su empresa
//! ([`transaccion_de`]): las políticas de seguridad por fila solo dejan ver y escribir esa empresa.

use kernel::{EmpresaId, ErrorAlmacen, Limite, Membresia, RolId, UsuarioId, Version};
use plataforma::bd::{error_almacen, transaccion_de, viola_foranea, viola_unica};
use sqlx::{FromRow, PgConnection, PgPool};
use time::OffsetDateTime;
use usuarios_application::ports::outbound::{
    BuscarMiembros, ErrorGuardar, GuardarMiembro, PersonasGlobales, RolesEmpresa,
};
use usuarios_domain::{
    Correo, EstadoMembresia, Miembro, NombrePersona, NuevoMiembro, Rol, roles_base_que_faltan,
};
use uuid::Uuid;

/// Lo que se lee de una membresía: la persona, su rol y su estado, desde `$origen` (la tabla o una escritura con
/// `RETURNING`). Son macros para armar el SQL con `concat!` y que quede fijo al compilar (sqlx 0.9 solo acepta
/// `&'static str`).
macro_rules! miembro_sql {
    ($origen:literal) => {
        concat!(
            "SELECT u.id AS usuario_id, u.email, m.nombre, r.id AS rol_id, r.nombre AS rol_nombre, r.es_sistema,
                    m.estado, m.version, m.creado_en
             FROM ",
            $origen,
            " m
             JOIN usuarios.usuarios u ON u.id = m.usuario_id
             JOIN usuarios.roles r ON r.empresa_id = m.empresa_id AND r.id = m.rol_id
             WHERE m.empresa_id = $1 "
        )
    };
}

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

/// Repositorio de personas, roles y membresías.
#[derive(Clone)]
pub struct RepoUsuariosPg {
    pool: PgPool,
}

impl RepoUsuariosPg {
    pub fn nuevo(pool: PgPool) -> Self {
        Self { pool }
    }
}

#[derive(FromRow)]
struct FilaMiembro {
    usuario_id: Uuid,
    email: String,
    nombre: String,
    rol_id: Uuid,
    rol_nombre: String,
    es_sistema: bool,
    estado: String,
    version: i32,
    creado_en: OffsetDateTime,
}

impl FilaMiembro {
    /// Vuelve a validar lo que viene de la base: si no cumple las reglas, es un error interno.
    fn a_miembro(self) -> Result<Miembro, ErrorAlmacen> {
        let corrupto =
            |e: usuarios_domain::ErrorDato| ErrorAlmacen::Interno(format!("fila de miembro inválida: {e}"));
        Ok(Miembro {
            usuario_id: UsuarioId::desde(self.usuario_id),
            correo: Correo::nuevo(&self.email).map_err(corrupto)?,
            nombre: NombrePersona::nuevo(&self.nombre).map_err(corrupto)?,
            rol: Rol {
                id: RolId::desde(self.rol_id),
                nombre: self.rol_nombre,
                es_sistema: self.es_sistema,
            },
            estado: EstadoMembresia::desde_texto(&self.estado).map_err(corrupto)?,
            version: Version(self.version),
            creado_en: self.creado_en,
        })
    }
}

#[derive(FromRow)]
struct FilaRol {
    id: Uuid,
    nombre: String,
    es_sistema: bool,
}

impl From<FilaRol> for Rol {
    fn from(f: FilaRol) -> Self {
        Self {
            id: RolId::desde(f.id),
            nombre: f.nombre,
            es_sistema: f.es_sistema,
        }
    }
}

/// Lee los roles de la empresa, por nombre, dentro de la transacción ya abierta.
async fn leer_roles(con: &mut PgConnection, empresa: EmpresaId) -> Result<Vec<Rol>, ErrorAlmacen> {
    let filas: Vec<FilaRol> = sqlx::query_as(
        "SELECT id, nombre, es_sistema FROM usuarios.roles WHERE empresa_id = $1 ORDER BY nombre",
    )
    .bind(empresa.valor())
    .fetch_all(con)
    .await
    .map_err(error_almacen)?;
    Ok(filas.into_iter().map(Rol::from).collect())
}

/// Crea los roles base dados, del sistema. Los que ya existen se dejan como están.
async fn crear_roles_base(
    con: &mut PgConnection,
    empresa: EmpresaId,
    nombres: &[&str],
) -> Result<(), ErrorAlmacen> {
    sqlx::query(
        "INSERT INTO usuarios.roles (empresa_id, nombre, es_sistema)
         SELECT $1, nombre, true FROM unnest($2::text[]) AS nombre
         ON CONFLICT ON CONSTRAINT roles_nombre_unico DO NOTHING",
    )
    .bind(empresa.valor())
    .bind(nombres)
    .execute(con)
    .await
    .map_err(error_almacen)?;
    Ok(())
}

/// Lee una membresía dentro de la transacción ya abierta.
async fn leer_miembro(
    con: &mut PgConnection,
    empresa: EmpresaId,
    usuario: UsuarioId,
) -> Result<Option<Miembro>, ErrorAlmacen> {
    let fila: Option<FilaMiembro> = sqlx::query_as(concat!(
        miembro_sql!("usuarios.membresias"),
        "AND m.usuario_id = $2"
    ))
    .bind(empresa.valor())
    .bind(usuario.valor())
    .fetch_optional(con)
    .await
    .map_err(error_almacen)?;
    fila.map(FilaMiembro::a_miembro).transpose()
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

impl RolesEmpresa for RepoUsuariosPg {
    /// En una transacción: lee los roles con [`leer_roles`] y, solo si faltan roles base según
    /// [`roles_base_que_faltan`], los crea con [`crear_roles_base`] y vuelve a leer. Una empresa que ya los tiene cuesta
    /// una lectura, sin escribir; `ON CONFLICT DO NOTHING` hace que dos pedidos a la vez no los dupliquen y la
    /// segunda lectura ve lo que cualquiera de los dos haya creado.
    async fn roles_de(&self, empresa: EmpresaId) -> Result<Vec<Rol>, ErrorAlmacen> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let roles = leer_roles(&mut tx, empresa).await?;
        let faltan = roles_base_que_faltan(roles.iter().map(|r| r.nombre.as_str()));
        let roles = if faltan.is_empty() {
            roles
        } else {
            crear_roles_base(&mut tx, empresa, &faltan).await?;
            leer_roles(&mut tx, empresa).await?
        };
        tx.commit().await.map_err(error_almacen)?;
        Ok(roles)
    }
}

impl GuardarMiembro for RepoUsuariosPg {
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
    /// [`leer_miembro`] para decir si no existe o si la versión cambió (solo en ese camino hay una segunda sentencia).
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
            None => match leer_miembro(&mut tx, empresa, usuario).await? {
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

impl BuscarMiembros for RepoUsuariosPg {
    async fn miembro(&self, empresa: EmpresaId, usuario: UsuarioId) -> Result<Option<Miembro>, ErrorAlmacen> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let m = leer_miembro(&mut tx, empresa, usuario).await?;
        tx.commit().await.map_err(error_almacen)?;
        Ok(m)
    }

    /// Página por cursor (id de la persona mayor que `despues`), con filtros opcionales de estado y rol.
    async fn listar_miembros(
        &self,
        empresa: EmpresaId,
        estado: Option<EstadoMembresia>,
        rol: Option<RolId>,
        despues: Option<UsuarioId>,
        limite: Limite,
    ) -> Result<Vec<Miembro>, ErrorAlmacen> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let filas: Vec<FilaMiembro> = sqlx::query_as(concat!(
            miembro_sql!("usuarios.membresias"),
            "AND ($2::text IS NULL OR m.estado = $2) AND ($3::uuid IS NULL OR m.rol_id = $3)
             AND ($4::uuid IS NULL OR u.id > $4) ORDER BY u.id LIMIT $5"
        ))
        .bind(empresa.valor())
        .bind(estado.map(EstadoMembresia::como_texto))
        .bind(rol.map(RolId::valor))
        .bind(despues.map(UsuarioId::valor))
        .bind(i64::from(limite.valor()) + 1)
        .fetch_all(&mut *tx)
        .await
        .map_err(error_almacen)?;
        tx.commit().await.map_err(error_almacen)?;
        filas.into_iter().map(FilaMiembro::a_miembro).collect()
    }
}

#[derive(FromRow)]
struct FilaMembresia {
    empresa_id: Uuid,
    rol: String,
    activa: bool,
}

impl From<FilaMembresia> for Membresia {
    fn from(f: FilaMembresia) -> Self {
        Self {
            empresa: EmpresaId::desde(f.empresa_id),
            rol: f.rol,
            activa: f.activa,
        }
    }
}

impl PersonasGlobales for RepoUsuariosPg {
    /// `usuarios.usuarios` es global (sin seguridad por fila): se busca por su correo único. Una persona bloqueada no
    /// cuenta.
    async fn persona_por_correo(&self, correo: &str) -> Result<Option<UsuarioId>, ErrorAlmacen> {
        let id: Option<Uuid> =
            sqlx::query_scalar("SELECT id FROM usuarios.usuarios WHERE email = $1 AND estado = 'activo'")
                .bind(correo)
                .fetch_optional(&self.pool)
                .await
                .map_err(error_almacen)?;
        Ok(id.map(UsuarioId::desde))
    }

    /// Una sola sentencia: la función `usuarios.membresias_de` (migración 0004) fija `app.usuario_id` y lee. La política
    /// `propias` deja ver solo las membresías de esa persona; si está bloqueada, ninguna.
    async fn membresias_de(&self, usuario: UsuarioId) -> Result<Vec<Membresia>, ErrorAlmacen> {
        let filas: Vec<FilaMembresia> =
            sqlx::query_as("SELECT empresa_id, rol, activa FROM usuarios.membresias_de($1)")
                .bind(usuario.valor())
                .fetch_all(&self.pool)
                .await
                .map_err(error_almacen)?;
        Ok(filas.into_iter().map(Membresia::from).collect())
    }
}
