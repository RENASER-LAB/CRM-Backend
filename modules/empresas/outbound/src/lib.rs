//! Adaptadores de salida de empresas en PostgreSQL con SQLx (esquema `empresas`), uno por lado: `escritura` para los
//! comandos (pasa por las entidades del dominio) y `lectura` para las consultas (SQL directo a vistas). Las marcas
//! tienen los suyos (`escritura_marcas` y `lectura_marcas`). Todos usan el mismo `PgPool`; las marcas, además, la
//! seguridad por fila.

/// Columnas que se leen siempre. Es un macro para armar el SQL con `concat!` y que quede fijo al compilar: sqlx 0.9
/// solo acepta SQL `&'static str`, así no se cuela texto del usuario en una consulta. Lo usan los dos lados.
macro_rules! columnas {
    () => {
        "id, nombre, slug, ruc, zona_horaria, estado, version, creado_en"
    };
}

mod escritura;
mod escritura_marcas;
mod filas;
mod filas_marca;
mod lectura;
mod lectura_marcas;

pub use escritura::EscrituraEmpresasPg;
pub use escritura_marcas::EscrituraMarcasPg;
pub use lectura::LecturaEmpresasPg;
pub use lectura_marcas::LecturaMarcasPg;

use sqlx::migrate::Migrator;

/// Las migraciones del módulo. `apps/api` las corre al arrancar con [`plataforma::bd::migrar`].
pub fn migraciones() -> Migrator {
    sqlx::migrate!("./migrations")
}

/// Esquema propio del módulo (ARCH-04).
pub const ESQUEMA: &str = "empresas";
