//! Que no vuelva a pasar (issue #46): toda clave foránea del diseño aprobado (`docs/bd/bd.sql`) en una tabla de `archivos`,
//! `ia` o `publicaciones`, cuyo destino ya existe en la base, tiene su clave foránea real. Compara el diseño con `pg_constraint`
//! de una base migrada por completo (en el orden de `crm_api::migrar`).
//!
//! Dos reglas de comparación, escritas aquí porque el diseño y las migraciones difieren a propósito. Primera: `empresa_id` no
//! cuenta, porque las hijas llevan la empresa en una clave compuesta y quien actúa (`titular_id`, `autor_id`…) apunta a
//! `usuarios.usuarios (id)` sin ella (un admin de plataforma actúa sin ser miembro de la empresa). Segunda: el diseño apunta
//! a `membresias` y las migraciones a `usuarios.usuarios` en esas columnas ([`EQUIVALENTES`]). Las tablas se comparan con su
//! esquema (`ia.auditoria` no es `publicaciones.auditoria`), y `empresa_id → empresas` no se cuenta como comprobada.
//!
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
/// (tabla del diseño, esquema real, tabla real): el diseño dice «membresías» y la base apunta a la persona.
const EQUIVALENTES: [(&str, &str, &str); 1] = [("membresias", "usuarios", "usuarios")];
/// (esquema, tabla, columna, razón): claves del diseño que hoy romperían el flujo.
const EXCEPCIONES: [(&str, &str, &str, &str); 1] = [(
    "ia",
    "ia_trabajos",
    "publicacion_id",
    "la publicación se crea después de encolar el trabajo (pedido.rs → entrega.rs); issue #54 y 0003_claves_foraneas.sql",
)];
/// (esquema, tabla, columna): las nueve claves que agrega el issue #46. Si alguna no aparece entre las comprobadas, la prueba
/// falla aunque el resto esté bien: así un cambio en el análisis no las deja sin mirar.
const NUEVAS: [(&str, &str, &str); 9] = [
    ("archivos", "archivos", "subido_por"),
    ("ia", "conexiones_ia", "titular_id"),
    ("ia", "ia_trabajos", "solicitado_por"),
    ("ia", "ia_trabajos", "lamina_orden"),
    ("ia", "ia_ejecuciones", "solicitado_por"),
    ("ia", "ia_ejecuciones", "conversacion_id"),
    ("ia", "ia_llamadas", "aprobada_por"),
    ("publicaciones", "publicaciones", "autor_id"),
    ("publicaciones", "publicacion_revisiones", "revisor_id"),
];

/// Una clave foránea: su esquema y tabla (vacío el esquema en el diseño, que no lo trae), columnas (sin `empresa_id`), el
/// destino y si la clave incluye `empresa_id`.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
struct Clave {
    esquema: String,
    tabla: String,
    columnas: BTreeSet<String>,
    destino_esquema: String,
    destino: String,
    con_empresa: bool,
}

/// El catálogo de la base: claves foráneas de los tres esquemas, sus columnas por (esquema, tabla) y los esquemas de cada
/// tabla (por nombre) de toda la base.
struct Catalogo {
    reales: Vec<Clave>,
    columnas: HashMap<(String, String), HashSet<String>>,
    esquemas_de: HashMap<String, Vec<String>>,
}

/// Lo que dejó una comparación: las claves del diseño que faltan y las que se comprobaron (esquema, tabla, columnas).
#[derive(Debug, Default)]
struct Resultado {
    faltan: Vec<String>,
    comprobadas: Vec<(String, String, BTreeSet<String>)>,
}

/// Una línea `ALTER TABLE t ADD FOREIGN KEY (a, b) REFERENCES d (x, y);` de `bd.sql`; `None` si tiene otra forma.
fn clave_de_la_linea(linea: &str) -> Option<Clave> {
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
fn claves_del_diseno(sql: &str) -> Vec<Clave> {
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
/// el de [`EQUIVALENTES`] si lo hay; si no, el único esquema que tiene esa tabla (o el del origen si hay varios). `Err` si es
/// ambiguo; `Ok(None)` si el destino todavía no existe en la base.
fn destino_real(destino: &str, origen: &str, cat: &Catalogo) -> Result<Option<(String, String)>, String> {
    let Some(esquemas) = cat.esquemas_de.get(destino) else {
        return Ok(None);
    };
    if let Some((_, esq, tabla)) = EQUIVALENTES.iter().find(|(d, _, _)| *d == destino) {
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

/// Compara las claves del diseño con las de la base, solo para las tablas de [`ESQUEMAS`] que tienen todas las columnas de la
/// clave y cuyo destino ya existe, y salvo las de [`EXCEPCIONES`]. Una clave cuenta como comprobada si tiene alguna columna
/// además de `empresa_id`; la de `empresa_id` sola se revisa pero no se cuenta. La cubre una clave real del mismo esquema y
/// tabla, que apunte al destino esperado y que incluya esas columnas.
fn comparar(diseno: &[Clave], cat: &Catalogo) -> Resultado {
    let mut res = Resultado::default();
    for c in diseno {
        for esquema in ESQUEMAS {
            let Some(columnas) = cat.columnas.get(&(esquema.to_owned(), c.tabla.clone())) else {
                continue;
            };
            if !c.columnas.iter().all(|x| columnas.contains(x)) {
                continue;
            }
            let (dest_esq, dest) = match destino_real(&c.destino, esquema, cat) {
                Ok(Some(d)) => d,
                Ok(None) => continue,
                Err(e) => {
                    res.faltan.push(e);
                    continue;
                }
            };
            if EXCEPCIONES.iter().any(|(e, t, col, _)| {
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

/// Las [`NUEVAS`] que no están entre las claves comprobadas.
fn nuevas_sin_mirar(res: &Resultado) -> Vec<String> {
    NUEVAS
        .iter()
        .filter(|(e, t, col)| {
            !res.comprobadas
                .iter()
                .any(|(ce, ct, cols)| ce == e && ct == t && cols.contains(*col))
        })
        .map(|(e, t, col)| format!("{e}.{t}.{col}"))
        .collect()
}

/// La base real: las claves de los tres esquemas con sus esquemas de origen y destino, las columnas de cada tabla de esos
/// esquemas y los esquemas en que está cada tabla de toda la base.
async fn catalogo(pool: &sqlx::PgPool) -> Catalogo {
    let esquemas: Vec<String> = ESQUEMAS.iter().map(|s| (*s).to_owned()).collect();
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

/// Las claves foráneas del diseño aprobado, leídas del `bd.sql` del repositorio.
fn diseno() -> Vec<Clave> {
    claves_del_diseno(include_str!("../../../../docs/bd/bd.sql"))
}

/// La prueba que importa: en la base migrada no falta ninguna clave del diseño que ya se pueda poner, y las nueve de #46
/// están entre las comprobadas.
#[tokio::test]
async fn ninguna_clave_del_diseno_con_destino_existente_falta_en_la_base() {
    let Some(pool) = pool_migrado().await else { return };
    let res = comparar(&diseno(), &catalogo(&pool).await);
    assert!(
        res.faltan.is_empty(),
        "faltan claves foráneas del diseño: {:#?}",
        res.faltan
    );
    eprintln!(
        "claves del diseño comprobadas (sin empresa_id sola): {}",
        res.comprobadas.len()
    );
    // Que no pase en vacío: si el análisis dejara de reconocer las tablas, nada se compararía.
    assert!(
        res.comprobadas.len() >= 15,
        "solo se compararon {}",
        res.comprobadas.len()
    );
    assert_eq!(
        nuevas_sin_mirar(&res),
        Vec::<String>::new(),
        "claves de #46 sin comprobar"
    );
}

/// Un catálogo de mentira con las nueve claves de #46 (más una de otro esquema con el mismo nombre de tabla) y las tablas que
/// ellas necesitan, para probar la comparación sin base.
fn catalogo_de_mentira() -> Catalogo {
    let clave = |e: &str, t: &str, c: &str, de: &str, d: &str| Clave {
        esquema: e.into(),
        tabla: t.into(),
        columnas: [c.to_owned()].into(),
        destino_esquema: de.into(),
        destino: d.into(),
        con_empresa: false,
    };
    let reales = NUEVAS
        .iter()
        .map(|(e, t, c)| match *c {
            "lamina_orden" => Clave {
                columnas: ["publicacion_id".to_owned(), "lamina_orden".to_owned()].into(),
                ..clave(e, t, c, "publicaciones", "publicacion_laminas")
            },
            "conversacion_id" => clave(e, t, c, "conversaciones", "conversaciones"),
            _ => clave(e, t, c, "usuarios", "usuarios"),
        })
        .collect();
    let mut columnas: HashMap<(String, String), HashSet<String>> = HashMap::new();
    for (e, t, c) in NUEVAS {
        columnas.entry((e.into(), t.into())).or_default().extend([
            c.to_owned(),
            "empresa_id".to_owned(),
            "publicacion_id".to_owned(),
        ]);
    }
    let esquemas_de = [
        ("membresias", "usuarios"),
        ("publicacion_laminas", "publicaciones"),
        ("conversaciones", "conversaciones"),
    ]
    .into_iter()
    .map(|(t, e)| (t.to_owned(), vec![e.to_owned()]))
    .collect();
    Catalogo {
        reales,
        columnas,
        esquemas_de,
    }
}

/// El diseño de las nueve claves de #46, en la forma de `bd.sql` (con `empresa_id` en cada una).
fn diseno_de_las_nuevas() -> Vec<Clave> {
    claves_del_diseno_de(&NUEVAS.map(|(_, t, c)| match c {
        "lamina_orden" => format!("ALTER TABLE {t} ADD FOREIGN KEY (empresa_id, publicacion_id, lamina_orden) REFERENCES publicacion_laminas (empresa_id, publicacion_id, orden);"),
        "conversacion_id" => format!("ALTER TABLE {t} ADD FOREIGN KEY (empresa_id, conversacion_id) REFERENCES conversaciones (empresa_id, id);"),
        _ => format!("ALTER TABLE {t} ADD FOREIGN KEY (empresa_id, {c}) REFERENCES membresias (empresa_id, id);"),
    }))
}

/// Como [`claves_del_diseno`] pero sin el mínimo de decenas de claves, para las pruebas con un diseño chico.
fn claves_del_diseno_de(lineas: &[String]) -> Vec<Clave> {
    lineas.iter().map(|l| clave_de_la_linea(l).unwrap()).collect()
}

/// La comparación sabe fallar: con cualquiera de las nueve claves quitada de la base, la reporta; con todas, no dice nada
/// (regla I-001). Sin base.
#[test]
fn la_comparacion_detecta_la_falta_de_cualquiera_de_las_nueve() {
    let diseno = diseno_de_las_nuevas();
    let completo = catalogo_de_mentira();
    let res = comparar(&diseno, &completo);
    assert_eq!(res.faltan, Vec::<String>::new());
    assert_eq!(nuevas_sin_mirar(&res), Vec::<String>::new());
    for i in 0..NUEVAS.len() {
        let mut roto = catalogo_de_mentira();
        let quitada = roto.reales.remove(i);
        let faltan = comparar(&diseno, &roto).faltan;
        assert_eq!(
            faltan.len(),
            1,
            "sin {}.{}: {faltan:?}",
            quitada.esquema,
            quitada.tabla
        );
        assert!(
            faltan[0].starts_with(&format!("{}.{} ", quitada.esquema, quitada.tabla)),
            "{faltan:?}"
        );
    }
}

/// Cruzar tablas por nombre no basta: una clave del mismo nombre de tabla en otro esquema o hacia otro destino no cubre la
/// del diseño. Sin base.
#[test]
fn una_clave_de_otro_esquema_o_de_otro_destino_no_cubre_la_del_diseno() {
    let diseno = diseno_de_las_nuevas();
    let mut otro_esquema = catalogo_de_mentira();
    otro_esquema.reales[0].esquema = "publicaciones".into();
    assert_eq!(comparar(&diseno, &otro_esquema).faltan.len(), 1);
    let mut otro_destino = catalogo_de_mentira();
    otro_destino.reales[1].destino_esquema = "empresas".into();
    assert_eq!(comparar(&diseno, &otro_destino).faltan.len(), 1);
    // Con el destino sin crear todavía no se exige.
    let mut sin_destino = catalogo_de_mentira();
    sin_destino.esquemas_de.remove("conversaciones");
    assert!(comparar(&diseno, &sin_destino).faltan.is_empty());
}

/// La excepción de `ia_trabajos.publicacion_id` no cuenta como falta ni como comprobada. Sin base.
#[test]
fn la_excepcion_documentada_no_se_exige() {
    let diseno = claves_del_diseno_de(&[
        "ALTER TABLE ia_trabajos ADD FOREIGN KEY (empresa_id, publicacion_id) REFERENCES publicaciones (empresa_id, id);".into(),
    ]);
    let mut cat = catalogo_de_mentira();
    cat.esquemas_de
        .insert("publicaciones".into(), vec!["publicaciones".into()]);
    let res = comparar(&diseno, &cat);
    assert!(res.faltan.is_empty() && res.comprobadas.is_empty(), "{res:?}");
}
