//! Adaptadores de salida de usuarios: PostgreSQL con seguridad por fila (esquema `usuarios`), uno por lado
//! (`escritura` para los comandos y `lectura` para las consultas, sobre el mismo `PgPool`) y la consulta al módulo de
//! empresas por su API pública.

/// Lo que se lee de una membresía: la persona, su rol y su estado, desde `$origen` (la tabla o una escritura con
/// `RETURNING`), más las columnas `$extra` si se piden (los valores de antes de una escritura). Son macros para armar el
/// SQL con `concat!` y que quede fijo al compilar (sqlx 0.9 solo acepta `&'static str`).
macro_rules! miembro_sql {
    ($origen:literal $(, $extra:literal)?) => {
        concat!(
            "SELECT u.id AS usuario_id, u.email, m.nombre, r.id AS rol_id, r.nombre AS rol_nombre, r.es_sistema,
                    m.estado, m.version, m.creado_en",
            $($extra,)?
            "
             FROM ",
            $origen,
            " m
             JOIN usuarios.usuarios u ON u.id = m.usuario_id
             JOIN usuarios.roles r ON r.empresa_id = m.empresa_id AND r.id = m.rol_id
             WHERE m.empresa_id = $1 "
        )
    };
}

mod administradores;
mod auditoria;
mod empresas;
#[macro_use]
mod escritura;
mod filas;
mod invitaciones;
mod lectura;
mod marcas_persona;
mod membresia;

pub use empresas::{EmpresasPorApi, MarcasPorApi};
pub use escritura::EscrituraUsuariosPg;
pub use invitaciones::{
    ConfigCuentas, CuentasKeycloak, ErrorConfigCuentas, EscrituraInvitacionesPg, InvitacionesPorCorreo,
    LecturaInvitacionesPg, RelojDeInvitaciones, TokensAleatorios,
};
pub use lectura::LecturaUsuariosPg;
pub use membresia::membresia_activa_en;

use sqlx::migrate::Migrator;

/// Las migraciones del módulo. Corren después de las de empresas, porque sus tablas apuntan a `empresas.empresas`.
pub fn migraciones() -> Migrator {
    sqlx::migrate!("./migrations")
}

/// Esquema propio del módulo (ARCH-04).
pub const ESQUEMA: &str = "usuarios";
