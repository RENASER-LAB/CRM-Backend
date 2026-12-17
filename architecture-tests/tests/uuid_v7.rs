//! Todo identificador que crea el código es UUID v7, como los que crea la base con `uuidv7()` (regla del dueño, 2026-12-17,
//! issue #53): lleva la hora y se ordena por creación. Esta prueba recorre el código de producción (todo `src/` de `modules/`,
//! `apps/`, `platform/` y `shared/`) y falla si encuentra `new_v4` (o `new_v1`, `now_v1`, `new_v3`, `new_v5`, `new_v6`,
//! `new_v8`…) fuera de pruebas. No se miran: `tests/`, `examples/`, ni lo que está bajo `#[cfg(test)]`, `#[test]` o
//! `#[tokio::test]` dentro de `src/`, ni los comentarios.
//!
//! Hay un caso en que v7 es incorrecto: lo que no es un identificador sino un secreto (por ejemplo, el token de invitación),
//! porque v7 lleva la hora y tiene menos azar. Para esos, y para un nombre de archivo temporal, se agrega una excepción POR
//! ARCHIVO a [`EXCEPCIONES`]: la ruta desde la raíz del repositorio y el motivo, y se explica en el PR. Una excepción cuyo archivo
//! ya no usa v4 también falla: así la lista no se llena de restos.
#![allow(clippy::unwrap_used)]

use std::path::{Path, PathBuf};

/// (ruta desde la raíz, motivo): archivos de producción que pueden usar un UUID que no es v7.
const EXCEPCIONES: [(&str, &str); 1] = [(
    "modules/archivos/outbound/src/disco.rs",
    "solo da nombre a un archivo temporal, no es un identificador",
)];

/// Los directorios que no se recorren.
const IGNORADOS: [&str; 6] = [
    "target",
    ".git",
    ".claude",
    "node_modules",
    "graphify-out",
    "architecture-tests",
];

/// La raíz del repositorio.
fn raiz() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..")
}

/// Lo que el analizador va recordando de una línea a la siguiente: si está dentro de una cadena (y de qué tipo).
#[derive(Clone, Copy, PartialEq, Eq)]
enum EnCadena {
    No,
    /// Una cadena normal `"…"`, que puede seguir en la línea siguiente.
    Normal,
    /// Una cadena cruda `r#"…"#` con tantos `#`.
    Cruda(usize),
}

/// Una línea de código sin su comentario `// …` y la cuenta de llaves que abre menos las que cierra. Las llaves y los `//` que
/// están dentro de cadenas (`"{{n}}"`, `"http://…"`) o de caracteres (`'{'`) no cuentan. `estado` pasa de una línea a la
/// siguiente porque una cadena puede abarcar varias.
fn analizar_linea(linea: &str, estado: &mut EnCadena) -> (String, i32) {
    let c: Vec<char> = linea.chars().collect();
    let (mut codigo, mut llaves, mut i) = (String::new(), 0_i32, 0);
    while i < c.len() {
        match *estado {
            EnCadena::Normal => {
                if c[i] == '\\' {
                    codigo.push(c[i]);
                    i += 1;
                } else if c[i] == '"' {
                    *estado = EnCadena::No;
                }
            }
            EnCadena::Cruda(h) => {
                if c[i] == '"' && c.len() >= i + 1 + h && c[i + 1..i + 1 + h].iter().all(|x| *x == '#') {
                    *estado = EnCadena::No;
                    codigo.extend(&c[i..i + 1 + h]);
                    i += h;
                }
            }
            EnCadena::No => {
                if c[i] == '/' && c.get(i + 1) == Some(&'/') {
                    break;
                } else if c[i] == '"' {
                    *estado = EnCadena::Normal;
                } else if c[i] == 'r' && matches!(c.get(i + 1), Some('"' | '#')) {
                    let almohadillas = c[i + 1..].iter().take_while(|x| **x == '#').count();
                    if c.get(i + 1 + almohadillas) == Some(&'"') {
                        *estado = EnCadena::Cruda(almohadillas);
                        codigo.extend(&c[i..i + 2 + almohadillas]);
                        i += 1 + almohadillas;
                    }
                } else if c[i] == '\'' && c.get(i + 2) == Some(&'\'') {
                    // Un carácter como '{' o 'a': se salta entero.
                    codigo.extend(&c[i..i + 3]);
                    i += 2;
                } else if c[i] == '{' {
                    llaves += 1;
                } else if c[i] == '}' {
                    llaves -= 1;
                }
            }
        }
        if i < c.len() {
            codigo.push(c[i]);
        }
        i += 1;
    }
    (codigo, llaves)
}

/// ¿La línea abre un ítem de prueba?
fn es_atributo_de_prueba(linea: &str) -> bool {
    let l = linea.trim();
    l == "#[cfg(test)]" || l == "#[test]" || l == "#[tokio::test]" || l.starts_with("#[tokio::test(")
}

/// El código de producción de `texto`: sin comentarios de línea y con los ítems de prueba en blanco (la línea del atributo y
/// todo hasta cerrar el ítem: su llave de cierre o, si no tiene llaves, su `;`). Conserva el número de líneas. Falla si no
/// encuentra dónde termina un ítem de prueba: mejor un error que mirar de menos.
fn codigo_de_produccion(texto: &str) -> Result<String, String> {
    let mut estado = EnCadena::No;
    let analizadas: Vec<(String, i32)> = texto.lines().map(|l| analizar_linea(l, &mut estado)).collect();
    let mut salida = Vec::with_capacity(analizadas.len());
    let mut i = 0;
    while i < analizadas.len() {
        if !es_atributo_de_prueba(&analizadas[i].0) {
            salida.push(analizadas[i].0.clone());
            i += 1;
            continue;
        }
        let (mut profundidad, mut abierto, mut j) = (0_i32, false, i + 1);
        salida.push(String::new());
        loop {
            let (codigo, llaves) = analizadas.get(j).ok_or_else(|| {
                format!(
                    "no encuentro dónde termina el ítem de prueba de la línea {}",
                    i + 1
                )
            })?;
            abierto |= codigo.contains('{');
            profundidad += llaves;
            salida.push(String::new());
            j += 1;
            if (abierto && profundidad <= 0) || (!abierto && codigo.trim_end().ends_with(';')) {
                break;
            }
        }
        i = j;
    }
    Ok(salida.join("\n"))
}

/// Los usos de un UUID que no es v7 en el código de producción de `texto`: (línea, nombre de la función). Busca `new_vN` y
/// `now_vN` con N distinto de 7, en el texto ya sin comentarios ni pruebas.
fn usos_que_no_son_v7(texto: &str) -> Result<Vec<(usize, String)>, String> {
    let limpio = codigo_de_produccion(texto)?;
    let mut usos = Vec::new();
    for (n, linea) in limpio.lines().enumerate() {
        for prefijo in ["new_v", "now_v"] {
            for (pos, _) in linea.match_indices(prefijo) {
                let resto = &linea[pos + prefijo.len()..];
                let version: String = resto.chars().take_while(char::is_ascii_digit).collect();
                if !version.is_empty() && version != "7" {
                    usos.push((n + 1, format!("{prefijo}{version}")));
                }
            }
        }
    }
    Ok(usos)
}

/// Los archivos `.rs` de producción: los que están bajo un directorio `src` y no bajo `tests` ni `examples`.
fn archivos_de_produccion(dir: &Path, dentro_de_src: bool, salida: &mut Vec<PathBuf>) {
    for e in std::fs::read_dir(dir).unwrap() {
        let ruta = e.unwrap().path();
        let nombre = ruta.file_name().unwrap().to_string_lossy().into_owned();
        if ruta.is_dir() {
            if IGNORADOS.contains(&nombre.as_str())
                || nombre == "tests"
                || nombre == "examples"
                || nombre == "benches"
            {
                continue;
            }
            archivos_de_produccion(&ruta, dentro_de_src || nombre == "src", salida);
        } else if dentro_de_src && nombre.ends_with(".rs") {
            salida.push(ruta);
        }
    }
}

/// La prueba: ningún archivo de producción crea un UUID que no sea v7, salvo los de [`EXCEPCIONES`], y toda excepción se usa.
#[test]
fn todo_identificador_que_crea_el_codigo_es_uuid_v7() {
    let raiz = raiz();
    let mut archivos = Vec::new();
    archivos_de_produccion(&raiz, false, &mut archivos);
    assert!(
        archivos.len() > 100,
        "debería ver cientos de archivos de producción, vi {}",
        archivos.len()
    );
    let (mut malos, mut usadas) = (Vec::new(), Vec::new());
    for a in &archivos {
        let relativa = a
            .strip_prefix(&raiz)
            .unwrap()
            .to_string_lossy()
            .replace('\\', "/");
        let usos = usos_que_no_son_v7(&std::fs::read_to_string(a).unwrap())
            .map_err(|e| format!("{relativa}: {e}"))
            .unwrap();
        if usos.is_empty() {
            continue;
        }
        if EXCEPCIONES.iter().any(|(r, _)| *r == relativa) {
            usadas.push(relativa);
        } else {
            malos.extend(usos.iter().map(|(l, f)| format!("{relativa}:{l}: {f}")));
        }
    }
    assert!(
        malos.is_empty(),
        "estos usos no crean un UUID v7 (usa `Uuid::now_v7()`): {malos:#?}\n\
         Si de verdad NO es un identificador (un secreto, o el nombre de un archivo temporal), agrega el archivo a EXCEPCIONES en \
         architecture-tests/tests/uuid_v7.rs con su ruta y el motivo, y explícalo en el PR."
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

/// El detector sabe fallar (regla I-001): encuentra un `new_v4` y las otras versiones en código de producción, sin confundirse
/// con v7, comentarios ni pruebas dentro de `src`. Sin tocar el disco.
#[test]
fn el_detector_encuentra_los_usos_y_no_da_falsos_positivos() {
    let malo = "fn id() -> Uuid {\n    Uuid::new_v4()\n}\nfn otro() { uuid::Uuid::new_v5(&ns, b\"x\"); Uuid::now_v1(); }\n";
    assert_eq!(
        usos_que_no_son_v7(malo).unwrap(),
        [
            (2, "new_v4".to_owned()),
            (4, "new_v5".to_owned()),
            (4, "now_v1".to_owned())
        ]
    );
    // v7, comentarios y pruebas no cuentan, aunque la prueba tenga llaves anidadas y quede código de producción después.
    let bueno = "/// Antes era `Uuid::new_v4()`.\nfn id() -> Uuid {\n    Uuid::now_v7() // no new_v4\n}\n\
        #[cfg(test)]\nmod pruebas {\n    use super::*;\n    #[test]\n    fn t() {\n        if true { let _ = Uuid::new_v4(); }\n    }\n}\n\
        #[tokio::test]\nasync fn suelta() { let _ = Uuid::new_v4(); }\nfn otro() -> Uuid {\n    Uuid::new_v7(ts)\n}\n";
    assert_eq!(usos_que_no_son_v7(bueno).unwrap(), Vec::<(usize, String)>::new());
    // Un `new_v4` DESPUÉS de un módulo de pruebas sí se ve.
    let despues = "#[cfg(test)]\nmod pruebas {\n    fn t() {}\n}\nfn id() -> Uuid {\n    Uuid::new_v4()\n}\n";
    assert_eq!(usos_que_no_son_v7(despues).unwrap(), [(6, "new_v4".to_owned())]);
}
