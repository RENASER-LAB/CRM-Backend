//! Módulo de integraciones (spec 023, P13): la autorización de cada empresa en Meta o TikTok con la que se publicará y se leerán
//! métricas. En esta fase solo existe su tabla (`integraciones.integraciones`, la del diseño) con seguridad por fila: nadie la escribe
//! ni lee `secreto_ref` todavía, porque publicar es simulado (regla «nunca probar en producción»). La conectará la spec de las
//! cuentas reales, con su API, su dominio y sus casos de uso. `apps/api` corre sus migraciones con [`migraciones`].

use sqlx::migrate::Migrator;

/// Las migraciones del módulo. Corren después de las de empresas y usuarios, a las que apunta su tabla.
pub fn migraciones() -> Migrator {
    sqlx::migrate!("./migrations")
}

/// Esquema propio del módulo (ARCH-04).
pub const ESQUEMA: &str = "integraciones";
