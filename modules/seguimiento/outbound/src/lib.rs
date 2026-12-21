//! Adaptadores de salida de seguimiento: PostgreSQL con seguridad por fila (esquema `seguimiento`), uno por lado (`escritura`
//! para los comandos y `lectura` para las consultas, sobre el mismo `PgPool`), el reloj del sistema y las consultas a los
//! módulos de empresas y contactos por sus API públicas.

/// El predicado del alcance de quien pregunta sobre la columna `$col` (018-R6): ve todo si la persona `$persona` es nula, lo suyo
/// si coincide y, con `$libres` verdadero, también lo que no tiene asesor. Es la única copia: la usan lectura, escritura y la
/// sentencia de `espera_sql!`; cada una pasa sus propios parámetros (`"$2"`, `"$6"`…), que se enlazan con
/// `Alcance::persona` y `Alcance::incluye_libres`.
macro_rules! alcance_sql {
    ($col:literal, $persona:literal, $libres:literal) => {
        concat!(
            "(",
            $persona,
            "::uuid IS NULL OR ",
            $col,
            " = ",
            $persona,
            " OR (",
            $libres,
            "::boolean AND ",
            $col,
            " IS NULL))"
        )
    };
}

/// El predicado de marcas (spec 028) sobre la columna `$marca` con el arreglo de marcas visibles `$param`: nulo es que ve todas; si
/// no, la marca tiene que estar en la lista. Es la única copia: la usan la lectura y la escritura, cada una con su propio
/// parámetro (`"$7"`, `"$8"`…), que se enlaza con `MarcasVisibles::como_filtro`. Se suma al alcance (`alcance_sql!`): hacen falta
/// las dos para ver una oportunidad.
macro_rules! marcas_sql {
    ($marca:literal, $param:literal) => {
        concat!(
            "(",
            $param,
            "::uuid[] IS NULL OR ",
            $marca,
            " = ANY(",
            $param,
            "))"
        )
    };
}

/// El día de hoy como un intervalo `[desde, hasta)` en la zona de la empresa, a partir de la hora `$3` y de la zona `$5` (la de
/// la empresa, de `empresas-api`). Es el primer trozo de toda sentencia que cuenta «hoy».
macro_rules! hoy_sql {
    () => {
        concat!(
            "hoy AS (
                SELECT (d.dia AT TIME ZONE $5::text) AS desde, ((d.dia + interval '1 day') AT TIME ZONE $5::text) AS hasta
                FROM (SELECT date_trunc('day', $3::timestamptz AT TIME ZONE $5::text) AS dia) d)"
        )
    };
}

/// Las oportunidades visibles con su próxima tarea pendiente, su estado de atención y su espera, calculados en la base. Repite
/// la regla de `seguimiento_domain::calcular_atencion` (una prueba de integración cruza las dos). Parámetros: `$1` la empresa,
/// `$2` la persona a la que se limita (o nulo si ve todo), `$3` la hora, `$4` la marca (o nulo), `$5` la zona de la empresa, `$6` si
/// además ve las que no tienen asesor, `$7` si solo quiere esas y `$8` las marcas que ve quien pregunta (o nulo si ve todas). Define los trozos `hoy` y
/// `espera`; la sentencia que la usa sigue con `, …` o con el `SELECT`.
macro_rules! espera_sql {
    () => {
        concat!(
            "WITH ",
            hoy_sql!(),
            ",
             base AS (
                SELECT o.id, o.contacto_id, o.marca_id, o.asesor_id, o.etapa, o.version, o.creado_en, o.atendido_en,
                       l.origen, p.id AS tarea_id, p.canal AS tarea_canal, p.texto AS tarea_texto,
                       p.vence_en AS tarea_vence,
                       CASE
                         WHEN o.etapa IN ('cliente', 'perdido') THEN 'al-dia'
                         WHEN o.atendido_en IS NULL THEN 'sin-atender'
                         WHEN p.vence_en < $3 THEN 'vencida'
                         WHEN p.vence_en >= hoy.desde AND p.vence_en < hoy.hasta THEN 'hoy'
                         ELSE 'al-dia'
                       END AS estado
                FROM seguimiento.oportunidades o
                CROSS JOIN hoy
                LEFT JOIN seguimiento.leads l ON l.empresa_id = o.empresa_id AND l.id = o.lead_id
                LEFT JOIN LATERAL (
                    SELECT t.id, t.canal, t.texto, t.vence_en FROM seguimiento.tareas t
                    WHERE t.empresa_id = o.empresa_id AND t.oportunidad_id = o.id AND t.hecha_en IS NULL
                      AND t.cancelada_en IS NULL
                    ORDER BY t.vence_en, t.id LIMIT 1) p ON true
                WHERE o.empresa_id = $1
                  AND ", alcance_sql!("o.asesor_id", "$2", "$6"), "
                  AND ($4::uuid IS NULL OR o.marca_id = $4) AND (NOT $7::boolean OR o.asesor_id IS NULL)
                  AND ", marcas_sql!("o.marca_id", "$8"), "),
             espera AS (
                SELECT b.*,
                       CASE b.estado
                         WHEN 'sin-atender' THEN trunc(extract(epoch FROM ($3::timestamptz - b.creado_en)) / 60)::bigint
                         WHEN 'vencida' THEN trunc(extract(epoch FROM ($3::timestamptz - b.tarea_vence)) / 60)::bigint
                         ELSE 0
                       END AS minutos_espera
                FROM base b)"
        )
    };
}

/// Las columnas de una oportunidad con su atención, como las lee [`filas::FilaLead`].
macro_rules! columnas_de_lead {
    () => {
        "id, contacto_id, marca_id, asesor_id, etapa, version, creado_en, origen, tarea_id, tarea_canal, tarea_texto,
         tarea_vence, estado, minutos_espera"
    };
}

mod asesores;
mod auditoria;
mod contactos;
mod empresas;
mod escritura;
mod filas;
mod lectura;
mod marcas;
mod registro;
mod reloj;

pub use asesores::AsesoresPorApi;
pub use contactos::ContactosPorApi;
pub use empresas::{EmpresasPorApi, EmpresasYMarcasPorApi};
pub use escritura::EscrituraSeguimientoPg;
pub use lectura::LecturaSeguimientoPg;
pub use marcas::MarcasVisiblesPorApi;
pub use reloj::RelojDelSistema;

use sqlx::migrate::Migrator;

/// Las migraciones del módulo. Corren después de las de empresas, usuarios y contactos, porque sus tablas apuntan a
/// `empresas.empresas`, `usuarios.membresias` y `contactos.contactos`.
pub fn migraciones() -> Migrator {
    sqlx::migrate!("./migrations")
}

/// Esquema propio del módulo (ARCH-04).
pub const ESQUEMA: &str = "seguimiento";

/// Última versión que puede aplicarse antes de crear las campañas (spec 024).
pub const ANTES_DE_CAMPANAS: i64 = 8;
