//! Le dice a Cargo que recompile este módulo cuando cambia `migrations/`: `sqlx::migrate!` las guarda en el binario y, sin esto, una
//! migración nueva no entra (https://docs.rs/sqlx/0.9.1/sqlx/macro.migrate.html).

/// Indica a Cargo cuándo volver a incorporar las migraciones de SQLx.
fn main() {
    println!("cargo:rerun-if-changed=migrations");
}
