//! Lado de las consultas del adaptador de usuarios: SQL directo que arma las vistas, sin pasar por las entidades del
//! dominio. Cada lectura corre en una transacción fijada a su empresa ([`transaccion_de`]), con la misma seguridad por
//! fila que la escritura. Implementa [`LeerMiembros`], [`LeerRoles`] y [`PersonasGlobales`]. No escribe, salvo una
//! excepción nombrada en `architecture-tests`: los roles base de [`LeerRoles::roles_de`] (decisión 1 de la spec 007).
//! Lo que cambia datos está en `escritura.rs`.

use kernel::{EmpresaId, ErrorAlmacen, Limite, Membresia, RolId, UsuarioId, Version};
use plataforma::bd::{error_almacen, transaccion_de};
use sqlx::{FromRow, PgConnection, PgPool};
use time::OffsetDateTime;
use usuarios_application::ports::outbound::{LeerMiembros, LeerRoles, PersonasGlobales};
use usuarios_application::{MiembroVista, RolVista};
use usuarios_domain::{EstadoMembresia, roles_base_que_faltan};
use uuid::Uuid;

/// Lectura de personas, roles y membresías en PostgreSQL.
#[derive(Clone)]
pub struct LecturaUsuariosPg {
    pool: PgPool,
}

impl LecturaUsuariosPg {
    pub fn nuevo(pool: PgPool) -> Self {
        Self { pool }
    }
}

/// Una membresía con su persona y su rol, tal como la devuelve `miembro_sql!`.
#[derive(FromRow)]
struct FilaVista {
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

impl FilaVista {
    /// Arma la vista con los textos de la base. Solo el estado se comprueba (con [`EstadoMembresia::desde_texto`]) para
    /// que sea uno de los conocidos; si no lo es, es un error interno, no un dato válido.
    fn a_vista(self) -> Result<MiembroVista, ErrorAlmacen> {
        let estado = EstadoMembresia::desde_texto(&self.estado)
            .map_err(|e| ErrorAlmacen::Interno(format!("fila de miembro inválida: {e}")))?;
        Ok(MiembroVista {
            usuario_id: UsuarioId::desde(self.usuario_id),
            correo: self.email,
            nombre: self.nombre,
            rol: RolVista {
                id: RolId::desde(self.rol_id),
                nombre: self.rol_nombre,
                es_sistema: self.es_sistema,
            },
            estado: estado.como_texto(),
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

impl From<FilaRol> for RolVista {
    fn from(f: FilaRol) -> Self {
        Self {
            id: RolId::desde(f.id),
            nombre: f.nombre,
            es_sistema: f.es_sistema,
        }
    }
}

/// Lee los roles de la empresa, por nombre, dentro de la transacción ya abierta.
async fn leer_roles(con: &mut PgConnection, empresa: EmpresaId) -> Result<Vec<RolVista>, ErrorAlmacen> {
    let filas: Vec<FilaRol> = sqlx::query_as(
        "SELECT id, nombre, es_sistema FROM usuarios.roles WHERE empresa_id = $1 ORDER BY nombre",
    )
    .bind(empresa.valor())
    .fetch_all(con)
    .await
    .map_err(error_almacen)?;
    Ok(filas.into_iter().map(RolVista::from).collect())
}

/// Crea los roles base dados, del sistema. Los que ya existen se dejan como están. Es la única escritura de este
/// archivo (excepción de `architecture-tests`).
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

impl LeerRoles for LecturaUsuariosPg {
    /// En una transacción: lee los roles con [`leer_roles`] y, solo si faltan roles base según
    /// [`roles_base_que_faltan`], los crea con [`crear_roles_base`] y vuelve a leer. Una empresa que ya los tiene cuesta
    /// una lectura, sin escribir; `ON CONFLICT DO NOTHING` hace que dos pedidos a la vez no los dupliquen y la
    /// segunda lectura ve lo que cualquiera de los dos haya creado.
    async fn roles_de(&self, empresa: EmpresaId) -> Result<Vec<RolVista>, ErrorAlmacen> {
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

impl LeerMiembros for LecturaUsuariosPg {
    /// Una persona de la empresa con `miembro_sql!`, en una transacción fijada a su empresa.
    async fn miembro(
        &self,
        empresa: EmpresaId,
        usuario: UsuarioId,
    ) -> Result<Option<MiembroVista>, ErrorAlmacen> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let fila: Option<FilaVista> = sqlx::query_as(concat!(
            miembro_sql!("usuarios.membresias"),
            "AND m.usuario_id = $2"
        ))
        .bind(empresa.valor())
        .bind(usuario.valor())
        .fetch_optional(&mut *tx)
        .await
        .map_err(error_almacen)?;
        tx.commit().await.map_err(error_almacen)?;
        fila.map(FilaVista::a_vista).transpose()
    }

    /// Página por cursor (id de la persona mayor que `despues`), con filtros opcionales de estado y rol.
    async fn listar_miembros(
        &self,
        empresa: EmpresaId,
        estado: Option<EstadoMembresia>,
        rol: Option<RolId>,
        despues: Option<UsuarioId>,
        limite: Limite,
    ) -> Result<Vec<MiembroVista>, ErrorAlmacen> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let filas: Vec<FilaVista> = sqlx::query_as(concat!(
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
        filas.into_iter().map(FilaVista::a_vista).collect()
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

impl PersonasGlobales for LecturaUsuariosPg {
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
