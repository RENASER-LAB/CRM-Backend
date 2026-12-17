//! Apoyo compartido de las pruebas que comparan las claves foráneas del diseño aprobado (`docs/bd/bd.sql`) con las de la base
//! migrada (issues #46 y #51: `ia-outbound` y `seguimiento-outbound`). No es una prueba ni un crate: cada archivo de pruebas lo
//! incluye con `#[path = "…/platform/tests/apoyo/catalogo.rs"]`, y trae sus [`Reglas`]. Necesita `sqlx` en el crate que lo incluye.
//!
//! Dos reglas de comparación, porque el diseño y las migraciones difieren a propósito. Primera: `empresa_id` no cuenta, porque
//! las hijas llevan la empresa en una clave compuesta y quien actúa (`titular_id`, `autor_id`…) apunta a `usuarios.usuarios (id)`
//! sin ella (un admin de plataforma actúa sin ser miembro de la empresa). Segunda: el diseño apunta a `membresias` y las
//! migraciones a `usuarios.usuarios` en esas columnas ([`Reglas::equivalentes`]), salvo las que [`Reglas::por_columna`] manda a
//! otro destino. Las tablas se comparan con su esquema, y `empresa_id → empresas` no se cuenta como comprobada.
//!
//! Lo que el diseño tiene y todavía no se puede poner va en [`Reglas::excepciones`], con su razón: no hay otra forma de saltarse la
//! comparación. Si bd.sql cambia de formato, el análisis falla en vez de dejar de comparar.
#![allow(dead_code, clippy::unwrap_used)]

use std::collections::{BTreeSet, HashMap, HashSet};

/// Lo que cada módulo decide de la comparación: qué esquemas mira y en qué difiere el diseño de la base a propósito.
pub struct Reglas {
    /// Los esquemas que revisa la prueba.
    pub esquemas: &'static [&'static str],
    /// (tabla del diseño, esquema real, tabla real): el diseño dice «membresías» y la base apunta a la persona.
    pub equivalentes: &'static [(&'static str, &'static str, &'static str)],
    /// (esquema, tabla, columna, esquema real, tabla real): una columna cuyo destino real no es el equivalente de siempre.
    pub por_columna: &'static [(
        &'static str,
        &'static str,
        &'static str,
        &'static str,
        &'static str,
    )],
    /// (esquema, tabla, columna, razón): claves del diseño que hoy romperían el flujo.
    pub excepciones: &'static [(&'static str, &'static str, &'static str, &'static str)],
}

/// Una clave foránea: su esquema y tabla (vacío el esquema en el diseño, que no lo trae), columnas (sin `empresa_id`), el
/// destino y si la clave incluye `empresa_id`.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Clave {
    pub esquema: String,
    pub tabla: String,
    pub columnas: BTreeSet<String>,
    pub destino_esquema: String,
    pub destino: String,
    pub con_empresa: bool,
}

/// El catálogo de la base: claves foráneas de los esquemas revisados, sus columnas por (esquema, tabla) y los esquemas de cada
/// tabla (por nombre) de toda la base.
pub struct Catalogo {
    pub reales: Vec<Clave>,
    pub columnas: HashMap<(String, String), HashSet<String>>,
    pub esquemas_de: HashMap<String, Vec<String>>,
}

/// Lo que dejó una comparación: las claves del diseño que faltan y las que se comprobaron (esquema, tabla, columnas).
#[derive(Debug, Default)]
pub struct Resultado {
    pub faltan: Vec<String>,
    pub comprobadas: Vec<(String, String, BTreeSet<String>)>,
}

/// Una línea `ALTER TABLE t ADD FOREIGN KEY (a, b) REFERENCES d (x, y);` de `bd.sql`; `None` si tiene otra forma.
pub fn clave_de_la_linea(linea: &str) -> Option<Clave> {
    let (tabla, resto) = linea
        .strip_prefix("ALTER TABLE ")?
        .split_once(" ADD FOREIGN KEY (")?;
    let (columnas, resto) = resto.split_once(") REFERENCES ")?;
    let (destino, _) = resto.split_once(" (")?;
    Some(Clave {
        esquema: String::new(),
        tabla: tabla.into(),
        columnas: columnas
            .split(", ")
            .filter(|c| *c != "empresa_id")
            .map(str::to_owned)
            .collect(),
        destino_esquema: String::new(),
        destino: destino.into(),
        con_empresa: columnas.split(", ").any(|c| c == "empresa_id"),
    })
}

/// Lee de `bd.sql` todas las claves foráneas con [`clave_de_la_linea`]. Falla si una línea con `FOREIGN KEY` tiene otra forma:
/// así un cambio de formato no deja la prueba vacía.
pub fn claves_del_diseno(sql: &str) -> Vec<Clave> {
    let claves: Vec<Clave> = sql
        .lines()
        .filter(|l| l.contains("FOREIGN KEY"))
        .map(|l| {
            clave_de_la_linea(l)
                .ok_or_else(|| format!("línea de bd.sql con otra forma: {l}"))
                .unwrap()
        })
        .collect();
    assert!(
        claves.len() > 50,
        "bd.sql debería traer decenas de claves foráneas, leí {}",
        claves.len()
    );
    claves
}

/// El (esquema, tabla) real al que debe apuntar una clave del diseño con destino `destino` desde el esquema `origen`:
/// el de [`Reglas::equivalentes`] si lo hay; si no, el único esquema que tiene esa tabla (o el del origen si hay varios). `Err` si
/// es ambiguo; `Ok(None)` si el destino todavía no existe en la base.
pub fn destino_real(
    destino: &str,
    origen: &str,
    cat: &Catalogo,
    reglas: &Reglas,
) -> Result<Option<(String, String)>, String> {
    let Some(esquemas) = cat.esquemas_de.get(destino) else {
        return Ok(None);
    };
    if let Some((_, esq, tabla)) = reglas.equivalentes.iter().find(|(d, _, _)| *d == destino) {
        return Ok(Some(((*esq).into(), (*tabla).into())));
    }
    match esquemas.as_slice() {
        [uno] => Ok(Some((uno.clone(), destino.into()))),
        varios if varios.iter().any(|e| e == origen) => Ok(Some((origen.into(), destino.into()))),
        varios => Err(format!(
            "el destino {destino} existe en varios esquemas: {varios:?}"
        )),
    }
}

/// Compara las claves del diseño con las de la base, solo para las tablas de [`Reglas::esquemas`] que tienen todas las columnas
/// de la clave y cuyo destino ya existe, y salvo las de [`Reglas::excepciones`]. Una clave cuenta como comprobada si tiene alguna
/// columna además de `empresa_id`; la de `empresa_id` sola se revisa pero no se cuenta. La cubre una clave real del mismo
/// esquema y tabla, que apunte al destino esperado y que incluya esas columnas.
pub fn comparar(diseno: &[Clave], cat: &Catalogo, reglas: &Reglas) -> Resultado {
    let mut res = Resultado::default();
    for c in diseno {
        for esquema in reglas.esquemas.iter().copied() {
            let Some(columnas) = cat.columnas.get(&(esquema.to_owned(), c.tabla.clone())) else {
                continue;
            };
            if !c.columnas.iter().all(|x| columnas.contains(x)) {
                continue;
            }
            let (dest_esq, dest) = match destino_de(c, esquema, cat, reglas) {
                Ok(Some(d)) => d,
                Ok(None) => continue,
                Err(e) => {
                    res.faltan.push(e);
                    continue;
                }
            };
            if reglas.excepciones.iter().any(|(e, t, col, _)| {
                *e == esquema && *t == c.tabla && c.columnas.len() == 1 && c.columnas.contains(*col)
            }) {
                continue;
            }
            let cubierta = cat.reales.iter().any(|r| {
                r.esquema == esquema
                    && r.tabla == c.tabla
                    && if c.columnas.is_empty() {
                        r.con_empresa
                    } else {
                        r.destino_esquema == dest_esq
                            && r.destino == dest
                            && c.columnas.is_subset(&r.columnas)
                    }
            });
            if !c.columnas.is_empty() {
                res.comprobadas
                    .push((esquema.into(), c.tabla.clone(), c.columnas.clone()));
            }
            if !cubierta {
                let con = if c.con_empresa { "empresa_id + " } else { "" };
                res.faltan.push(format!(
                    "{esquema}.{} ({con}{}) → {dest_esq}.{dest}",
                    c.tabla,
                    c.columnas.iter().cloned().collect::<Vec<_>>().join(", ")
                ));
            }
        }
    }
    res
}

/// El destino real de la clave `c` del diseño: el de [`Reglas::por_columna`] si es de una sola columna y está ahí; si no,
/// [`destino_real`].
fn destino_de(
    c: &Clave,
    esquema: &str,
    cat: &Catalogo,
    reglas: &Reglas,
) -> Result<Option<(String, String)>, String> {
    if c.columnas.len() == 1 {
        if let Some((_, _, _, de, d)) = reglas
            .por_columna
            .iter()
            .find(|(e, t, col, _, _)| *e == esquema && *t == c.tabla && c.columnas.contains(*col))
        {
            return Ok(Some(((*de).into(), (*d).into())));
        }
    }
    destino_real(&c.destino, esquema, cat, reglas)
}

/// Las `nuevas` (esquema, tabla, columna) que no están entre las claves comprobadas: así un cambio en el análisis no las deja sin
/// mirar.
pub fn nuevas_sin_mirar(res: &Resultado, nuevas: &[(&str, &str, &str)]) -> Vec<String> {
    nuevas
        .iter()
        .filter(|(e, t, col)| {
            !res.comprobadas
                .iter()
                .any(|(ce, ct, cols)| ce == e && ct == t && cols.contains(*col))
        })
        .map(|(e, t, col)| format!("{e}.{t}.{col}"))
        .collect()
}

/// La base real: las claves de los esquemas revisados con sus esquemas de origen y destino, las columnas de cada tabla de esos
/// esquemas y los esquemas en que está cada tabla de toda la base.
pub async fn catalogo(pool: &sqlx::PgPool, esquemas: &[&str]) -> Catalogo {
    let esquemas: Vec<String> = esquemas.iter().map(|s| (*s).to_owned()).collect();
    let filas: Vec<(String, String, Vec<String>, String, String)> = sqlx::query_as(
        "SELECT n.nspname::text, c.relname::text, array_agg(a.attname::text ORDER BY k.ord), nf.nspname::text, cf.relname::text
         FROM pg_constraint con
         JOIN pg_class c ON c.oid = con.conrelid
         JOIN pg_namespace n ON n.oid = c.relnamespace
         JOIN pg_class cf ON cf.oid = con.confrelid
         JOIN pg_namespace nf ON nf.oid = cf.relnamespace
         CROSS JOIN LATERAL unnest(con.conkey) WITH ORDINALITY AS k(attnum, ord)
         JOIN pg_attribute a ON a.attrelid = c.oid AND a.attnum = k.attnum
         WHERE con.contype = 'f' AND n.nspname = ANY($1)
         GROUP BY con.oid, n.nspname, c.relname, nf.nspname, cf.relname",
    )
    .bind(&esquemas)
    .fetch_all(pool)
    .await
    .unwrap();
    let reales = filas
        .into_iter()
        .map(|(esquema, tabla, columnas, destino_esquema, destino)| Clave {
            esquema,
            tabla,
            con_empresa: columnas.iter().any(|c| c == "empresa_id"),
            columnas: columnas.into_iter().filter(|c| c != "empresa_id").collect(),
            destino_esquema,
            destino,
        })
        .collect();
    let columnas: Vec<(String, String, String)> = sqlx::query_as(
        "SELECT n.nspname::text, c.relname::text, a.attname::text FROM pg_attribute a
         JOIN pg_class c ON c.oid = a.attrelid JOIN pg_namespace n ON n.oid = c.relnamespace
         WHERE a.attnum > 0 AND NOT a.attisdropped AND c.relkind = 'r' AND n.nspname = ANY($1)",
    )
    .bind(&esquemas)
    .fetch_all(pool)
    .await
    .unwrap();
    let mut por_tabla: HashMap<(String, String), HashSet<String>> = HashMap::new();
    for (e, t, c) in columnas {
        por_tabla.entry((e, t)).or_default().insert(c);
    }
    let tablas: Vec<(String, String)> = sqlx::query_as(
        "SELECT n.nspname::text, c.relname::text FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace
         WHERE c.relkind = 'r' AND n.nspname NOT IN ('pg_catalog', 'information_schema')",
    )
    .fetch_all(pool)
    .await
    .unwrap();
    let mut esquemas_de: HashMap<String, Vec<String>> = HashMap::new();
    for (e, t) in tablas {
        esquemas_de.entry(t).or_default().push(e);
    }
    Catalogo {
        reales,
        columnas: por_tabla,
        esquemas_de,
    }
}
