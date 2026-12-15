//! Adaptadores de salida de usuarios: PostgreSQL con seguridad por fila (esquema `usuarios`), uno por lado
//! (`escritura` para los comandos y `lectura` para las consultas, sobre el mismo `PgPool`) y la consulta al módulo de
//! empresas por su API pública.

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

mod empresas;
mod escritura;
mod filas;
mod lectura;

pub use empresas::EmpresasPorApi;
pub use escritura::EscrituraUsuariosPg;
pub use lectura::LecturaUsuariosPg;

use sqlx::PgPool;
use sqlx::migrate::Migrator;

/// Las migraciones del módulo. Corren después de las de empresas, porque sus tablas apuntan a `empresas.empresas`.
pub fn migraciones() -> Migrator {
    sqlx::migrate!("./migrations")
}

/// Esquema propio del módulo (ARCH-04).
pub const ESQUEMA: &str = "usuarios";

/// Da sus roles base a las empresas que no los tengan, con la función `usuarios.completar_roles_base()` (migraciones 0005
/// y 0006), y devuelve cuántos creó. Es idempotente. Se puede correr con el pool de la app (`crm_app`): la función es
/// `SECURITY DEFINER`, no recibe argumentos y solo completa los 5 roles base, así que no abre ningún otro permiso. La
/// corre `apps/api` al migrar y cada cierto tiempo en segundo plano.
pub async fn completar_roles_base(pool: &PgPool) -> Result<i32, sqlx::Error> {
    sqlx::query_scalar("SELECT usuarios.completar_roles_base()")
        .fetch_one(pool)
        .await
}
