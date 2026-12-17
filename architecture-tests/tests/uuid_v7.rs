//! Todo identificador que crea el código es UUID v7, como los que crea la base con `uuidv7()` (regla del dueño, 2026-12-17,
//! issue #53): lleva la hora y se ordena por creación. Esta prueba mira, bajo la raíz del repositorio:
//! * los `.rs` que están en un directorio `src/` (de `modules/`, `apps/`, `platform/` y `shared/`): en el CÓDIGO busca `new_v4`,
//!   `new_v1`, `now_v1`, `new_v5`… (todo `new_vN`/`now_vN` con N distinto de 7) y en los TEXTOS (el SQL escrito en Rust) busca
//!   `gen_random_uuid` y `uuid_generate_v…`;
//! * los `.sql` de los directorios `migrations/` (esos mismos nombres, sin los comentarios `--`).
//!
//! No mira: `tests/`, `examples/` ni `benches/`; lo que está bajo un atributo de prueba (`#[cfg(test)]`, `#[cfg(all(test, …))]`,
//! `#[test]`, `#[tokio::test]`, `#[sqlx::test]`) dentro de `src/`; los comentarios; ni el directorio `architecture-tests/`, `docs/`
//! o `scripts/`. Para separar código, textos y comentarios usa [`architecture_tests::lexico::separar`], el mismo lector que usa la
//! prueba de CQRS.
//!
//! Hay un caso en que v7 es incorrecto: lo que no es un identificador sino un secreto (por ejemplo, el token de invitación),
//! porque v7 lleva la hora y tiene menos azar. Para esos, y para un nombre de archivo temporal, se agrega una excepción POR
//! ARCHIVO a [`EXCEPCIONES`]: la ruta desde la raíz del repositorio y el MOTIVO (no puede estar vacío; sale en el mensaje de
//! fallo), y se explica en el PR. Una excepción cuyo archivo ya no usa v4 también falla: así la lista no se llena de restos.
#![allow(clippy::unwrap_used)]

use architecture_tests::lexico::separar;
use std::collections::HashSet;
use std::path::{Path, PathBuf};

/// (ruta desde la raíz, motivo): archivos que pueden usar un UUID que no es v7. El motivo no puede estar vacío.
const EXCEPCIONES: [(&str, &str); 1] = [(
    "modules/archivos/outbound/src/disco.rs",
    "solo da nombre a un archivo temporal, no es un identificador",
)];

/// Los directorios que no se recorren.
const IGNORADOS: [&str; 9] = [
    "target",
    ".git",
    ".claude",
    "node_modules",
    "graphify-out",
    "architecture-tests",
    "docs",
    "scripts",
    "deploy",
];

/// La raíz del repositorio.
fn raiz() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..")
}

/// ¿El carácter forma parte de un nombre (letra, dígito o `_`)?
fn es_de_nombre(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// Las veces que `texto` tiene `prefijo` como palabra que empieza ahí (sin una letra, dígito o `_` justo antes: `renew_v2` no
/// cuenta como `new_v`). Devuelve (línea desde 1, lo que sigue al prefijo hasta el final de la palabra).
fn palabras_que_empiezan_con(texto: &str, prefijo: &str) -> Vec<(usize, String)> {
    let mut usos = Vec::new();
    for (n, linea) in texto.lines().enumerate() {
        for (pos, _) in linea.match_indices(prefijo) {
            if linea[..pos].chars().next_back().is_some_and(es_de_nombre) {
                continue;
            }
            let resto: String = linea[pos + prefijo.len()..]
                .chars()
                .take_while(|c| es_de_nombre(*c))
                .collect();
            usos.push((n + 1, resto));
        }
    }
    usos
}

/// Los `new_vN`/`now_vN` con N distinto de 7 que hay en un código ya separado (sin textos ni comentarios): (línea, nombre).
fn versiones_que_no_son_v7(codigo: &str) -> Vec<(usize, String)> {
    let mut usos = Vec::new();
    for prefijo in ["new_v", "now_v"] {
        for (linea, resto) in palabras_que_empiezan_con(codigo, prefijo) {
            let version: String = resto.chars().take_while(char::is_ascii_digit).collect();
            if !version.is_empty() && version != "7" {
                usos.push((linea, format!("{prefijo}{version}")));
            }
        }
    }
    usos
}

/// Los `gen_random_uuid` y `uuid_generate_v…` que hay en un texto o un `.sql` ya sin comentarios: (línea, nombre).
fn uuids_de_sql_que_no_son_v7(sql: &str) -> Vec<(usize, String)> {
    let mut usos = Vec::new();
    for prefijo in ["gen_random_uuid", "uuid_generate_v"] {
        for (linea, resto) in palabras_que_empiezan_con(sql, prefijo) {
            // `gen_random_uuid` solo vale si la palabra termina ahí; `uuid_generate_v` con cualquier versión.
            if prefijo == "uuid_generate_v" || resto.is_empty() {
                usos.push((linea, format!("{prefijo}{resto}")));
            }
        }
    }
    usos
}

/// ¿El atributo (la línea ya sin comentarios) marca un ítem de prueba? `#[cfg(test)]` y `#[cfg(all(test, …))]` sí; `#[cfg(not(test))]`
/// no (es producción), y cualquier otro `#[cfg(...)]` sin `test` tampoco.
fn es_atributo_de_prueba(linea: &str) -> bool {
    let l = linea.trim();
    if let Some(cfg) = l.strip_prefix("#[cfg(") {
        return !cfg.contains("not(") && cfg.split(|c: char| !es_de_nombre(c)).any(|t| t == "test");
    }
    l.starts_with("#[test]") || l.starts_with("#[tokio::test") || l.starts_with("#[sqlx::test")
}

/// Las líneas (desde 1) que son de prueba: desde el atributo hasta cerrar el ítem (la llave que lo cierra o, si no tiene llaves,
/// su `;`). Cuenta las llaves sobre el CÓDIGO ya separado: los textos están vaciados y los comentarios quitados, así que una
/// llave dentro de un texto no cuenta; los caracteres `'{'` y `'}'` sí vienen en el código y se descartan aquí. `Err` si no
/// encuentra dónde termina un ítem de prueba: mejor un error que mirar de menos.
fn lineas_de_prueba(codigo: &str) -> Result<HashSet<usize>, String> {
    let limpio = codigo.replace("'{'", "   ").replace("'}'", "   ");
    let lineas: Vec<&str> = limpio.lines().collect();
    let mut de_prueba = HashSet::new();
    let mut i = 0;
    while i < lineas.len() {
        if !es_atributo_de_prueba(lineas[i]) {
            i += 1;
            continue;
        }
        let (mut profundidad, mut abierto, mut j) = (0_i32, false, i);
        loop {
            let linea = lineas.get(j).ok_or_else(|| {
                format!(
                    "no encuentro dónde termina el ítem de prueba de la línea {}",
                    i + 1
                )
            })?;
            // En la línea del atributo solo cuenta lo que viene después de su `]`.
            let parte = if j == i {
                linea.split_once(']').map_or("", |(_, r)| r)
            } else {
                linea
            };
            abierto |= parte.contains('{');
            profundidad += parte.matches('{').count() as i32 - parte.matches('}').count() as i32;
            de_prueba.insert(j + 1);
            j += 1;
            if (abierto && profundidad <= 0) || (!abierto && parte.trim_end().ends_with(';')) {
                break;
            }
        }
        i = j;
    }
    Ok(de_prueba)
}

/// Los usos de un UUID que no es v7 en un fuente de Rust, sin contar lo que está bajo atributos de prueba: (línea, nombre).
/// En el código busca `new_vN`/`now_vN`; en los textos, el SQL de UUID que no es v7.
fn hallazgos_de_rust(fuente: &str) -> Result<Vec<(usize, String)>, String> {
    let s = separar(fuente);
    let de_prueba = lineas_de_prueba(&s.codigo)?;
    let mut usos = versiones_que_no_son_v7(&s.codigo);
    usos.extend(uuids_de_sql_que_no_son_v7(&s.textos));
    usos.retain(|(l, _)| !de_prueba.contains(l));
    usos.sort();
    Ok(usos)
}

/// Los usos de un UUID que no es v7 en un `.sql`, sin sus comentarios `--`: (línea, nombre).
fn hallazgos_de_sql(sql: &str) -> Vec<(usize, String)> {
    let sin_comentarios: String = sql
        .lines()
        .map(|l| l.find("--").map_or(l, |i| &l[..i]))
        .collect::<Vec<_>>()
        .join("\n");
    uuids_de_sql_que_no_son_v7(&sin_comentarios)
}

/// Los archivos que se miran: los `.rs` bajo un directorio `src` y los `.sql` bajo un directorio `migrations`, sin entrar en
/// `tests`, `examples`, `benches` ni [`IGNORADOS`].
fn archivos_a_mirar(dir: &Path, en_src: bool, en_migraciones: bool, salida: &mut Vec<PathBuf>) {
    for e in std::fs::read_dir(dir).unwrap() {
        let ruta = e.unwrap().path();
        let nombre = ruta.file_name().unwrap().to_string_lossy().into_owned();
        if ruta.is_dir() {
            if IGNORADOS.contains(&nombre.as_str())
                || ["tests", "examples", "benches"].contains(&nombre.as_str())
            {
                continue;
            }
            archivos_a_mirar(
                &ruta,
                en_src || nombre == "src",
                en_migraciones || nombre == "migrations",
                salida,
            );
        } else if (en_src && nombre.ends_with(".rs")) || (en_migraciones && nombre.ends_with(".sql")) {
            salida.push(ruta);
        }
    }
}

/// La prueba: ningún archivo crea un UUID que no sea v7, salvo los de [`EXCEPCIONES`] (con su motivo), y toda excepción se usa.
#[test]
fn todo_identificador_que_crea_el_codigo_es_uuid_v7() {
    for (ruta, motivo) in EXCEPCIONES {
        assert!(
            !motivo.trim().is_empty(),
            "la excepción de {ruta} no dice su motivo"
        );
    }
    let raiz = raiz();
    let mut archivos = Vec::new();
    archivos_a_mirar(&raiz, false, false, &mut archivos);
    let (rs, sql): (Vec<_>, Vec<_>) = archivos
        .iter()
        .partition(|a| a.extension().is_some_and(|e| e == "rs"));
    assert!(
        rs.len() > 100,
        "debería ver cientos de archivos de Rust, vi {}",
        rs.len()
    );
    assert!(
        sql.len() > 10,
        "debería ver las migraciones, vi {} .sql",
        sql.len()
    );
    let (mut malos, mut usadas) = (Vec::new(), Vec::new());
    for a in &archivos {
        let relativa = a
            .strip_prefix(&raiz)
            .unwrap()
            .to_string_lossy()
            .replace('\\', "/");
        let texto = std::fs::read_to_string(a).unwrap();
        let usos = if a.extension().is_some_and(|e| e == "rs") {
            hallazgos_de_rust(&texto)
                .map_err(|e| format!("{relativa}: {e}"))
                .unwrap()
        } else {
            hallazgos_de_sql(&texto)
        };
        if usos.is_empty() {
            continue;
        }
        if EXCEPCIONES.iter().any(|(r, _)| *r == relativa) {
            usadas.push(relativa);
        } else {
            malos.extend(usos.iter().map(|(l, f)| format!("{relativa}:{l}: {f}")));
        }
    }
    let motivos: Vec<String> = EXCEPCIONES.iter().map(|(r, m)| format!("{r}: {m}")).collect();
    assert!(
        malos.is_empty(),
        "estos usos no crean un UUID v7 (usa `Uuid::now_v7()` o `uuidv7()`): {malos:#?}\n\
         Excepciones hoy: {motivos:#?}\n\
         Si de verdad NO es un identificador (un secreto, o el nombre de un archivo temporal), agrega el archivo a EXCEPCIONES en \
         architecture-tests/tests/uuid_v7.rs con su ruta y su motivo (no vacío), y explícalo en el PR."
    );
    let sobrantes: Vec<&str> = EXCEPCIONES
        .iter()
        .map(|(r, _)| *r)
        .filter(|r| !usadas.iter().any(|u| u == r))
        .collect();
    assert!(
        sobrantes.is_empty(),
        "estas excepciones ya no usan v4; quítalas de EXCEPCIONES: {sobrantes:?}"
    );
}

/// El detector sabe fallar (regla I-001): encuentra `new_v4` y las otras versiones en el código de producción y el SQL de UUID
/// que no es v7 en los textos, con el número de línea. Sin tocar el disco.
#[test]
fn el_detector_encuentra_los_usos() {
    let malo = "fn id() -> Uuid {\n    Uuid::new_v4()\n}\nfn otro() { uuid::Uuid::new_v5(&ns, b\"x\"); Uuid::now_v1(); }\n";
    assert_eq!(
        hallazgos_de_rust(malo).unwrap(),
        [
            (2, "new_v4".to_owned()),
            (4, "new_v5".to_owned()),
            (4, "now_v1".to_owned())
        ]
    );
    let sql = "const S: &str = \"INSERT INTO t (id) VALUES (gen_random_uuid())\";\nconst T: &str = r#\"SELECT uuid_generate_v4()\"#;\n";
    assert_eq!(
        hallazgos_de_rust(sql).unwrap(),
        [
            (1, "gen_random_uuid".to_owned()),
            (2, "uuid_generate_v4".to_owned())
        ]
    );
    assert_eq!(
        hallazgos_de_sql(
            "CREATE TABLE t (id uuid DEFAULT gen_random_uuid()); -- no uuid_generate_v4\nSELECT uuid_generate_v1mc();"
        ),
        [
            (1, "gen_random_uuid".to_owned()),
            (2, "uuid_generate_v1mc".to_owned())
        ]
    );
}

/// Sin falsos positivos: v7, `uuidv7()` de la base, comentarios (de línea y de bloque), cadenas con `new_v4` dentro, nombres que
/// solo terminan igual (`renew_v2`), caracteres `'"'`, llaves dentro de cadenas y cadenas crudas, y todo lo que está bajo atributos
/// de prueba (también `#[cfg(all(test, …))]`), con llaves anidadas y con código de producción después.
#[test]
fn el_detector_no_da_falsos_positivos() {
    let casos = [
        "fn id() -> Uuid { Uuid::now_v7() }",
        "fn id() -> Uuid { Uuid::new_v7(ts) }",
        "/// Antes era `Uuid::new_v4()`.\nfn id() {} // y no new_v4",
        "/* new_v4 */ fn id() {}",
        "/* varias\n líneas con new_v4\n */ fn id() {}",
        "const AYUDA: &str = \"usa Uuid::new_v4() solo en pruebas\";",
        "fn reno() { renew_v2(); brand_new_v4(); }",
        r#"fn comilla() -> char { '"' }
fn id() { Uuid::now_v7(); }"#,
        // Un `'\"'` no abre una cadena, y la llave de `"}"` no cierra el módulo de pruebas.
        r#"#[cfg(test)]
mod pruebas {
    fn t() { let _ = ('\"', "}", Uuid::new_v4()); }
}
fn id() {}"#,
        "const S: &str = \"una llave { sin cerrar\";\n#[cfg(test)]\nmod pruebas { fn t() { Uuid::new_v4(); } }\nfn id() {}",
        "#[cfg(test)]\nmod pruebas {\n    /* } */ fn t() { Uuid::new_v4(); }\n}\nfn id() {}",
        "const CRUDA: &str = r#\"{ new_v4 \"# ;\nfn id() {}",
        "const SQL: &str = \"SELECT uuidv7()\";",
        "#[cfg(test)]\nmod pruebas {\n    use super::*;\n    #[test]\n    fn t() {\n        if true { let _ = Uuid::new_v4(); }\n    }\n}\n#[tokio::test]\nasync fn suelta() { let _ = Uuid::new_v4(); }\nfn otro() -> Uuid {\n    Uuid::now_v7()\n}\n",
        "#[cfg(all(test, feature = \"x\"))]\nmod pruebas { fn t() { Uuid::new_v4(); } }\n",
        "#[cfg(test)]\nuse uuid::Uuid;\nfn id() {}",
        "fn llaves() { let _ = ('{', '}'); }\n#[cfg(test)]\nmod pruebas { fn t() { Uuid::new_v4(); } }\n",
    ];
    for caso in casos {
        assert_eq!(
            hallazgos_de_rust(caso).unwrap(),
            Vec::<(usize, String)>::new(),
            "{caso}"
        );
    }
}

/// Un uso que viene DESPUÉS de lo que parece una prueba sí se ve, y `#[cfg(not(test))]` es producción. Sin base.
#[test]
fn el_detector_ve_lo_que_viene_despues_de_las_pruebas_y_lo_que_no_es_de_prueba() {
    let despues = "#[cfg(test)]\nmod pruebas {\n    fn t() { let _ = \"}\"; }\n}\nfn id() -> Uuid {\n    Uuid::new_v4()\n}\n";
    assert_eq!(hallazgos_de_rust(despues).unwrap(), [(6, "new_v4".to_owned())]);
    // Después de un `'\"'` sigue el código, no una cadena: el `new_v4` de la línea 2 se ve.
    let tras_comilla = r#"fn comilla() -> char { '\"' }
fn id() -> Uuid { Uuid::new_v4() }"#;
    assert_eq!(
        hallazgos_de_rust(tras_comilla).unwrap(),
        [(2, "new_v4".to_owned())]
    );
    let no_es_prueba = "#[cfg(not(test))]\nfn id() -> Uuid { Uuid::new_v4() }\n";
    assert_eq!(
        hallazgos_de_rust(no_es_prueba).unwrap(),
        [(2, "new_v4".to_owned())]
    );
    // Un ítem de prueba que nunca cierra es un error, no un silencio.
    assert!(hallazgos_de_rust("#[cfg(test)]\nmod pruebas {\n").is_err());
}

/// Las excepciones tienen motivo y el mensaje de fallo lo dice (la prueba principal lo arma con [`EXCEPCIONES`]). Sin base.
#[test]
fn cada_excepcion_tiene_su_motivo() {
    for (ruta, motivo) in EXCEPCIONES {
        assert!(ruta.ends_with(".rs") || ruta.ends_with(".sql"), "{ruta}");
        assert!(!motivo.trim().is_empty(), "{ruta} sin motivo");
    }
}
