//! Adaptadores de salida de contactos: PostgreSQL con seguridad por fila (esquema `contactos`), uno por lado (`escritura`
//! para los comandos y `lectura` para las consultas, sobre el mismo `PgPool`) y la consulta al módulo de empresas por su
//! API pública.

/// Las identidades de un contacto como una columna de arreglo (`$col` es `tipo`, `valor` o `es_principal`), en un orden
/// fijo y estable: los tres arreglos de identidades se corresponden posición por posición. Son macros para armar el SQL con
/// `concat!` y que quede fijo al compilar (sqlx 0.9 solo acepta `&'static str`).
macro_rules! identidades_sql {
    ($col:literal) => {
        concat!(
            "ARRAY(SELECT i.",
            $col,
            " FROM contactos.contacto_identidades i
                    WHERE i.empresa_id = c.empresa_id AND i.contacto_id = c.id
                    ORDER BY i.tipo, i.es_principal DESC, i.creado_en, i.id)"
        )
    };
}

/// El consentimiento vigente de cada par (finalidad, canal) como una columna de arreglo: el último registrado (`DISTINCT
/// ON` con el más nuevo primero). Los cinco arreglos se corresponden posición por posición.
macro_rules! vigentes_sql {
    ($col:literal) => {
        concat!(
            "ARRAY(SELECT v.",
            $col,
            " FROM (SELECT DISTINCT ON (k.finalidad, k.canal)
                           k.finalidad, k.canal, k.otorgado, k.fuente, k.registrado_en
                    FROM contactos.consentimientos k
                    WHERE k.empresa_id = c.empresa_id AND k.contacto_id = c.id
                    ORDER BY k.finalidad, k.canal, k.registrado_en DESC, k.id DESC) v
                    ORDER BY v.finalidad, v.canal)"
        )
    };
}

/// Lo que se lee de un contacto en UNA sentencia: sus datos, sus identidades y su consentimiento vigente, desde `$origen` (la
/// tabla o una escritura con `RETURNING`), más las columnas `$extra` si se piden (los valores de antes de una escritura).
/// Termina en `WHERE c.empresa_id = $1 `: quien la usa agrega lo demás.
macro_rules! contacto_sql {
    ($origen:literal $(, $extra:literal)?) => {
        concat!(
            "SELECT c.id, c.nombre, c.tipo_documento, c.numero_documento, c.version, c.creado_en, ",
            identidades_sql!("id"),
            " AS identidad_ids, ",
            identidades_sql!("tipo"),
            " AS identidad_tipos, ",
            identidades_sql!("valor"),
            " AS identidad_valores, ",
            identidades_sql!("es_principal"),
            " AS identidad_principales, ",
            vigentes_sql!("finalidad"),
            " AS consent_finalidades, ",
            vigentes_sql!("canal"),
            " AS consent_canales, ",
            vigentes_sql!("otorgado"),
            " AS consent_otorgados, ",
            vigentes_sql!("fuente"),
            " AS consent_fuentes, ",
            vigentes_sql!("registrado_en"),
            " AS consent_registrados",
            $($extra,)?
            " FROM ",
            $origen,
            " c WHERE c.empresa_id = $1 "
        )
    };
}

mod auditoria;
mod empresas;
mod escritura;
mod filas;
mod lectura;

pub use empresas::EmpresasPorApi;
pub use escritura::EscrituraContactosPg;
pub use lectura::LecturaContactosPg;

use sqlx::migrate::Migrator;

/// Las migraciones del módulo. Corren después de las de empresas, porque sus tablas apuntan a `empresas.empresas`.
pub fn migraciones() -> Migrator {
    sqlx::migrate!("./migrations")
}

/// Esquema propio del módulo (ARCH-04).
pub const ESQUEMA: &str = "contactos";
