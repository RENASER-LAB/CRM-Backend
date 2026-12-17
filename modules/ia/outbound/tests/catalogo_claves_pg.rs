//! Que no vuelva a pasar (issue #46): toda clave foránea del diseño aprobado (`docs/bd/bd.sql`) en una tabla de `archivos`,
//! `ia` o `publicaciones`, cuyo destino ya existe en la base, tiene su clave foránea real. Compara el diseño con `pg_constraint`
//! de una base migrada por completo (en el orden de `crm_api::migrar`).
//!
//! Dos reglas de comparación, escritas aquí porque el diseño y las migraciones difieren a propósito:
//! * `empresa_id` no cuenta: las hijas llevan la empresa en una clave compuesta, y quien actúa (`titular_id`, `autor_id`…)
//!   apunta a `usuarios.usuarios (id)` sin ella, porque un admin de plataforma actúa sin ser miembro de la empresa.
//! * El diseño apunta a `membresias` y las migraciones a `usuarios` en esas columnas ([`EQUIVALENTES`]).
//! Lo que el diseño tiene y todavía no se puede poner va en [`EXCEPCIONES`], con su razón: no hay otra forma de saltarse la
//! comparación. Si bd.sql cambia de formato, el análisis falla en vez de dejar de comparar.
//!
//! Necesita `TEST_DATABASE_URL` y `TEST_DATABASE_URL_MIGRACIONES`; sin ellas la prueba con base se salta, salvo con `EXIGIR_BD=1`.
#![allow(clippy::unwrap_used)]

mod comun;

use comun::pool_migrado;
use std::collections::{BTreeSet, HashMap, HashSet};

/// Los esquemas que revisa esta prueba.
const ESQUEMAS: [&str; 3] = ["archivos", "ia", "publicaciones"];
/// (tabla del diseño, destino del diseño, destino real): el diseño dice «membresías» y la base apunta a la persona.
const EQUIVALENTES: [(&str, &str); 1] = [("membresias", "usuarios")];
/// (tabla, columna, razón): claves del diseño que hoy romperían el flujo.
const EXCEPCIONES: [(&str, &str, &str); 1] = [(
    "ia_trabajos",
    "publicacion_id",
    "la publicación se crea después de encolar el trabajo (pedido.rs → entrega.rs): ver 0003_claves_foraneas.sql",
)];

/// Una clave foránea: tabla, columnas (sin `empresa_id`), tabla destino y si la clave incluye `empresa_id`.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
struct Clave {
    tabla: String,
    columnas: BTreeSet<String>,
    destino: String,
    con_empresa: bool,
}

/// Lee de `bd.sql` las líneas `ALTER TABLE t ADD FOREIGN KEY (a, b) REFERENCES d (x, y);`. Falla si alguna línea con
/// `FOREIGN KEY` no tiene esa forma: así un cambio de formato no deja la prueba vacía.
fn claves_del_diseno(sql: &str) -> Vec<Clave> {
    let mut claves = Vec::new();
    for linea in sql.lines().filter(|l| l.contains("FOREIGN KEY")) {
        let forma = || format!("línea de bd.sql con otra forma: {linea}");
        let tabla = linea
            .strip_prefix("ALTER TABLE ")
            .unwrap_or_else(|| panic!("{}", forma()));
        let (tabla, resto) = tabla
            .split_once(" ADD FOREIGN KEY (")
            .unwrap_or_else(|| panic!("{}", forma()));
        let (columnas, resto) = resto
            .split_once(") REFERENCES ")
            .unwrap_or_else(|| panic!("{}", forma()));
        let (destino, _) = resto.split_once(" (").unwrap_or_else(|| panic!("{}", forma()));
        claves.push(Clave {
            tabla: tabla.into(),
            columnas: columnas
                .split(", ")
                .filter(|c| *c != "empresa_id")
                .map(str::to_owned)
                .collect(),
            destino: destino.into(),
            con_empresa: columnas.split(", ").any(|c| c == "empresa_id"),
        });
    }
    assert!(
        claves.len() > 50,
        "bd.sql debería traer decenas de claves foráneas, leí {}",
        claves.len()
    );
    claves
}

/// Las claves del diseño que faltan en la base y cuántas se comprobaron. `reales` son las de la base (tabla, columnas, destino); `columnas_de` las
/// columnas de cada tabla de los tres esquemas (por nombre); `tablas` todas las tablas que existen.
fn faltantes(
    diseno: &[Clave],
    reales: &[Clave],
    columnas_de: &HashMap<String, HashSet<String>>,
    tablas: &HashSet<String>,
) -> (Vec<String>, usize) {
    let (mut faltan, mut comprobadas) = (Vec::new(), 0);
    for c in diseno {
        // Solo las tablas de estos módulos, con todas las columnas de la clave y con el destino ya creado.
        let Some(columnas) = columnas_de.get(&c.tabla) else {
            continue;
        };
        let con_empresa_sola = c.columnas.is_empty();
        if !c.columnas.iter().all(|x| columnas.contains(x)) || !tablas.contains(&c.destino) {
            continue;
        }
        if EXCEPCIONES
            .iter()
            .any(|(t, col, _)| *t == c.tabla && c.columnas.len() == 1 && c.columnas.contains(*col))
        {
            continue;
        }
        // La empresa sola (`empresa_id → empresas`) la cubre cualquier clave compuesta que la incluya, sea cual sea su destino.
        comprobadas += 1;
        let destinos: Vec<&str> = std::iter::once(c.destino.as_str())
            .chain(
                EQUIVALENTES
                    .iter()
                    .filter(|(d, _)| *d == c.destino)
                    .map(|(_, real)| *real),
            )
            .collect();
        let cubierta = reales.iter().any(|r| {
            r.tabla == c.tabla
                && (con_empresa_sola || destinos.contains(&r.destino.as_str()))
                && if con_empresa_sola {
                    r.con_empresa
                } else {
                    c.columnas.is_subset(&r.columnas)
                }
        });
        if !cubierta {
            let con = if c.con_empresa { "empresa_id + " } else { "" };
            faltan.push(format!(
                "{} ({con}{}) → {}",
                c.tabla,
                c.columnas.iter().cloned().collect::<Vec<_>>().join(", "),
                c.destino
            ));
        }
    }
    (faltan, comprobadas)
}

/// La base real: las claves de los tres esquemas, sus columnas y los nombres de todas las tablas.
async fn catalogo(pool: &sqlx::PgPool) -> (Vec<Clave>, HashMap<String, HashSet<String>>, HashSet<String>) {
    let esquemas: Vec<String> = ESQUEMAS.iter().map(|s| (*s).to_owned()).collect();
    let filas: Vec<(String, Vec<String>, String)> = sqlx::query_as(
        "SELECT c.relname::text, array_agg(a.attname::text ORDER BY k.ord), cf.relname::text
         FROM pg_constraint con
         JOIN pg_class c ON c.oid = con.conrelid
         JOIN pg_namespace n ON n.oid = c.relnamespace
         JOIN pg_class cf ON cf.oid = con.confrelid
         CROSS JOIN LATERAL unnest(con.conkey) WITH ORDINALITY AS k(attnum, ord)
         JOIN pg_attribute a ON a.attrelid = c.oid AND a.attnum = k.attnum
         WHERE con.contype = 'f' AND n.nspname = ANY($1)
         GROUP BY con.oid, c.relname, cf.relname",
    )
    .bind(&esquemas)
    .fetch_all(pool)
    .await
    .unwrap();
    let reales = filas
        .into_iter()
        .map(|(tabla, columnas, destino)| Clave {
            tabla,
            con_empresa: columnas.iter().any(|c| c == "empresa_id"),
            columnas: columnas.into_iter().filter(|c| c != "empresa_id").collect(),
            destino,
        })
        .collect();
    let columnas: Vec<(String, String)> = sqlx::query_as(
        "SELECT c.relname::text, a.attname::text FROM pg_attribute a
         JOIN pg_class c ON c.oid = a.attrelid JOIN pg_namespace n ON n.oid = c.relnamespace
         WHERE a.attnum > 0 AND NOT a.attisdropped AND c.relkind = 'r' AND n.nspname = ANY($1)",
    )
    .bind(&esquemas)
    .fetch_all(pool)
    .await
    .unwrap();
    let mut por_tabla: HashMap<String, HashSet<String>> = HashMap::new();
    for (t, c) in columnas {
        por_tabla.entry(t).or_default().insert(c);
    }
    let tablas: Vec<(String,)> = sqlx::query_as(
        "SELECT c.relname::text FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace
         WHERE c.relkind = 'r' AND n.nspname NOT IN ('pg_catalog', 'information_schema')",
    )
    .fetch_all(pool)
    .await
    .unwrap();
    (reales, por_tabla, tablas.into_iter().map(|(t,)| t).collect())
}

fn diseno() -> Vec<Clave> {
    claves_del_diseno(include_str!("../../../../docs/bd/bd.sql"))
}

/// La prueba que importa: en la base migrada no falta ninguna clave del diseño que ya se pueda poner.
#[tokio::test]
async fn ninguna_clave_del_diseno_con_destino_existente_falta_en_la_base() {
    let Some(pool) = pool_migrado().await else { return };
    let (reales, columnas, tablas) = catalogo(&pool).await;
    let (faltan, comprobadas) = faltantes(&diseno(), &reales, &columnas, &tablas);
    assert!(
        faltan.is_empty(),
        "faltan claves foráneas del diseño: {faltan:#?}"
    );
    eprintln!("claves del diseño comprobadas: {comprobadas}");
    // Que no pase en vacío: si el análisis dejara de reconocer las tablas, nada se compararía.
    assert!(
        comprobadas >= 30,
        "solo se compararon {comprobadas} claves del diseño"
    );
}

/// La comparación sabe fallar: con una clave menos en la base, la reporta (regla I-001). Sin base.
#[test]
fn la_comparacion_detecta_una_clave_que_falta() {
    let diseno = vec![Clave {
        tabla: "archivos".into(),
        columnas: ["subido_por".to_owned()].into(),
        destino: "membresias".into(),
        con_empresa: true,
    }];
    let columnas = HashMap::from([(
        "archivos".to_owned(),
        ["empresa_id", "subido_por"].map(String::from).into(),
    )]);
    let tablas: HashSet<String> = ["membresias", "usuarios"].map(String::from).into();
    assert_eq!(
        faltantes(&diseno, &[], &columnas, &tablas).0,
        ["archivos (empresa_id + subido_por) → membresias"]
    );
    let puesta = Clave {
        tabla: "archivos".into(),
        columnas: ["subido_por".to_owned()].into(),
        destino: "usuarios".into(),
        con_empresa: false,
    };
    assert!(faltantes(&diseno, &[puesta], &columnas, &tablas).0.is_empty());
    // Con un destino que todavía no existe no se exige.
    assert!(faltantes(&diseno, &[], &columnas, &HashSet::new()).0.is_empty());
}
