//! Adaptadores de salida de chats: PostgreSQL con seguridad por fila (esquema `conversaciones`), uno por lado (`escritura`
//! y `lectura`, sobre el mismo `PgPool`), la cola de salida, y los puentes a los otros módulos por su API pública (empresas,
//! usuarios y contactos), nunca por sus tablas (ARCH-04).

/// Lo que se lee de un número: su nombre, su teléfono, su responsable, su marca, su cuenta de servicio, sus usos y cuántos chats
/// esperan en él, de la empresa `$1`, más el `$filtro` que se diga (`AND l.canal_id = $2`, un `ORDER BY`…). Es una macro para
/// armar el SQL con `concat!` y que quede fijo al compilar (sqlx 0.9 solo acepta `&'static str`); la usan la lectura (la lista)
/// y la escritura (para devolver cómo quedó el número que acaba de cambiar).
macro_rules! linea_sql {
    ($($filtro:expr),+) => {
        concat!(
            "SELECT l.canal_id, c.nombre, l.telefono_e164, l.responsable_id, l.marca_id, l.client_id, l.version,
                    ARRAY(SELECT u.uso FROM conversaciones.linea_usos u
                          WHERE u.empresa_id = l.empresa_id AND u.canal_id = l.canal_id ORDER BY u.uso) AS usos,
                    (SELECT count(*) FROM conversaciones.conversaciones v
                     WHERE v.empresa_id = l.empresa_id AND v.canal_id = l.canal_id AND v.estado = 'esperando') AS esperando
             FROM conversaciones.lineas_whatsapp l
             JOIN conversaciones.canales c ON c.empresa_id = l.empresa_id AND c.id = l.canal_id
             WHERE l.empresa_id = $1 ",
            $($filtro),+
        )
    };
}

/// El predicado de marcas (spec 027) sobre la columna `$marca` (la de `canales.marca_id`, que es la del número y la de cualquier otro canal) con el arreglo de marcas visibles `$param`: nulo es que
/// ve todas; si no, deja pasar lo que no tiene marca (un canal sin marca lo ve todo el que ve chats) y lo que está en la lista.
/// Es la única copia: la usan las cuatro lecturas y `marcar_leido`, cada una con su propio parámetro (`"$2"`, `"$8"`…), que se
/// enlaza con `MarcasVisibles::como_filtro`.
macro_rules! marcas_sql {
    ($marca:literal, $param:literal) => {
        concat!(
            "(",
            $param,
            "::uuid[] IS NULL OR ",
            $marca,
            " IS NULL OR ",
            $marca,
            " = ANY(",
            $param,
            "))"
        )
    };
}

/// Las columnas de un canal que leen la lista, la API pública y el `RETURNING` de escribir (spec 026). Es una macro para poder
/// juntarlas con `concat!` y que el SQL quede fijo al compilar, igual que [`linea_sql`].
macro_rules! columnas_canal {
    () => {
        "id, marca_id, plataforma, nombre, id_externo, estado, requiere_autorizacion, integracion_id, cuenta_anuncios_id, version"
    };
}

mod administracion;
mod asesores;
mod auditoria;
mod canales;
mod contactos;
mod duplicados;
mod empresas;
mod encolado;
mod entrantes;
mod escritura;
mod filas;
mod lectura;
mod marcas;
mod reloj;
mod salida;

pub use asesores::AsesoresPorApi;
pub use contactos::ContactosPorApi;
pub use empresas::EmpresasPorApi;
pub use escritura::EscrituraChatsPg;
pub use lectura::LecturaChatsPg;
pub use marcas::MarcasVisiblesPorApi;
pub use reloj::RelojDelSistema;

use sqlx::migrate::Migrator;

/// Las migraciones del módulo. Corren después de las de empresas, usuarios y contactos, porque sus tablas apuntan a ellas.
pub fn migraciones() -> Migrator {
    sqlx::migrate!("./migrations")
}

/// Esquema propio del módulo (ARCH-04).
pub const ESQUEMA: &str = "conversaciones";
