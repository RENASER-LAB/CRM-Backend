//! Reglas de dependencias de `arquitectura.md` (sección 3 y ARCH-01) como funciones puras. Las pruebas de este crate
//! las aplican al grafo real del workspace (`cargo metadata`) y a grafos de mentira que deben fallar.

use std::collections::{BTreeMap, BTreeSet};

/// Un crate del workspace y sus dependencias normales (no las de prueba).
pub struct Crate {
    pub nombre: String,
    pub deps: Vec<String>,
}

/// Capa de un crate según su nombre: `<modulo>-<capa>`, o uno de los compartidos.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Capa {
    Api,
    Domain,
    Application,
    Inbound,
    Outbound,
    Kernel,
    Plataforma,
    App,
    Pruebas,
}

/// Infraestructura que no puede entrar al núcleo: HTTP, base, runtime y proveedores de IA (ARCH-01).
const INFRAESTRUCTURA: [&str; 7] = ["axum", "sqlx", "tokio", "tower", "tower-http", "rig-core", "rmcp"];

/// Lo que cada adaptador tampoco puede usar: el de entrada no toca la base (ARCH-02) y el de salida no sirve HTTP.
const PROHIBIDO_EN_INBOUND: [&str; 1] = ["sqlx"];
const PROHIBIDO_EN_OUTBOUND: [&str; 2] = ["axum", "tower-http"];

/// ¿La capa puede usar el crate externo `dep`?
fn externo_permitido(capa: Capa, dep: &str) -> bool {
    match capa {
        Capa::Api | Capa::Domain | Capa::Application => !INFRAESTRUCTURA.contains(&dep),
        Capa::Inbound => !PROHIBIDO_EN_INBOUND.contains(&dep),
        Capa::Outbound => !PROHIBIDO_EN_OUTBOUND.contains(&dep),
        _ => true,
    }
}

/// Separa `empresas-application` en (`empresas`, Application). Los compartidos no tienen módulo.
fn clasificar(nombre: &str) -> Option<(Option<&str>, Capa)> {
    let fija = match nombre {
        "kernel" => Some(Capa::Kernel),
        "plataforma" => Some(Capa::Plataforma),
        "crm-api" => Some(Capa::App),
        "architecture-tests" => Some(Capa::Pruebas),
        _ => None,
    };
    if let Some(c) = fija {
        return Some((None, c));
    }
    let (modulo, capa) = nombre.rsplit_once('-')?;
    let capa = match capa {
        "api" => Capa::Api,
        "domain" => Capa::Domain,
        "application" => Capa::Application,
        "inbound" => Capa::Inbound,
        "outbound" => Capa::Outbound,
        _ => return None,
    };
    Some((Some(modulo), capa))
}

/// ¿Puede `origen` depender del crate interno `destino`? Es la tabla de la sección 3 de `arquitectura.md`.
fn permitido(origen: (Option<&str>, Capa), destino: (Option<&str>, Capa)) -> bool {
    let mismo = origen.0.is_some() && origen.0 == destino.0;
    let api_ajena = destino.1 == Capa::Api && !mismo;
    match (origen.1, destino.1) {
        (Capa::App, _) => true,
        (Capa::Pruebas | Capa::Kernel, _) => false,
        (_, Capa::Kernel) => true,
        (Capa::Plataforma, _) => false,
        (Capa::Api | Capa::Domain, _) => false,
        (Capa::Application, Capa::Api | Capa::Domain) => mismo,
        (Capa::Inbound, Capa::Application) => mismo,
        (Capa::Inbound, Capa::Api) => true,
        (Capa::Inbound, Capa::Plataforma) => true,
        (Capa::Outbound, Capa::Application | Capa::Domain) => mismo,
        (Capa::Outbound, Capa::Plataforma) => true,
        (Capa::Outbound, Capa::Api) => mismo || api_ajena,
        _ => false,
    }
}

/// Revisa el grafo y devuelve cada violación en una línea: crate desconocido, dependencia interna prohibida,
/// infraestructura en el núcleo y ciclos entre módulos. Vacío = cumple.
pub fn revisar(crates: &[Crate]) -> Vec<String> {
    let internos: BTreeSet<&str> = crates.iter().map(|c| c.nombre.as_str()).collect();
    let mut errores = Vec::new();
    let mut modulos: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
    for c in crates {
        let Some(origen) = clasificar(&c.nombre) else {
            errores.push(format!("{}: nombre sin capa conocida", c.nombre));
            continue;
        };
        for d in &c.deps {
            if internos.contains(d.as_str()) {
                let Some(destino) = clasificar(d) else { continue };
                if !permitido(origen, destino) {
                    errores.push(format!("{} no puede depender de {d}", c.nombre));
                }
                if let (Some(a), Some(b)) = (origen.0, destino.0)
                    && a != b
                {
                    modulos.entry(a).or_default().insert(b);
                }
            } else if !externo_permitido(origen.1, d) {
                errores.push(format!("{} no puede usar {d} (ARCH-01 y ARCH-02)", c.nombre));
            }
        }
    }
    errores.extend(ciclos(&modulos));
    errores
}

/// Busca ciclos entre módulos con una búsqueda en profundidad: un módulo no puede terminar dependiendo de sí mismo.
fn ciclos(grafo: &BTreeMap<&str, BTreeSet<&str>>) -> Vec<String> {
    fn visitar<'a>(
        n: &'a str,
        g: &BTreeMap<&'a str, BTreeSet<&'a str>>,
        camino: &mut Vec<&'a str>,
        hechos: &mut BTreeSet<&'a str>,
        salida: &mut Vec<String>,
    ) {
        if let Some(i) = camino.iter().position(|x| *x == n) {
            salida.push(format!(
                "ciclo entre módulos: {} -> {n}",
                camino[i..].join(" -> ")
            ));
            return;
        }
        if !hechos.insert(n) {
            return;
        }
        camino.push(n);
        for siguiente in g.get(n).into_iter().flatten() {
            visitar(siguiente, g, camino, hechos, salida);
        }
        camino.pop();
    }
    let mut salida = Vec::new();
    let mut hechos = BTreeSet::new();
    for n in grafo.keys() {
        visitar(n, grafo, &mut Vec::new(), &mut hechos, &mut salida);
    }
    salida
}

// ---------------------------------------------------------------------------------------------------------------------
// CQRS ligero (sección 8 de `arquitectura.md` y spec 007): el código de consultas no escribe.
// ---------------------------------------------------------------------------------------------------------------------

use std::fs;
use std::path::{Path, PathBuf};

/// Lo que el código de consultas de un módulo no puede nombrar: sus entidades y sus tipos de escritura.
pub struct ReglasModulo {
    pub modulo: &'static str,
    pub prohibidos: &'static [&'static str],
}

/// Una escritura permitida dentro de una consulta, con su motivo. Es la única forma de saltarse la regla, y queda
/// escrita aquí para que el dueño la vea.
pub struct Excepcion {
    /// Ruta del archivo desde `modules/`, por ejemplo `usuarios/outbound/src/lectura.rs`.
    pub archivo: &'static str,
    /// La palabra que se permite en ese archivo, por ejemplo `INSERT`.
    pub palabra: &'static str,
    pub motivo: &'static str,
}

/// Los módulos con CQRS ligero y lo que sus consultas no pueden nombrar (entidades, datos de alta o de cambio y el
/// error de guardar). Además, para todos, los nombres que empiezan con [`PREFIJOS_DE_ESCRITURA`].
pub const MODULOS_CQRS: [ReglasModulo; 2] = [
    ReglasModulo {
        modulo: "empresas",
        prohibidos: &[
            "Empresa",
            "NuevaEmpresa",
            "CambiosEmpresa",
            "CrearEmpresa",
            "EditarEmpresa",
            "CargarEmpresa",
            "ErrorGuardar",
        ],
    },
    ReglasModulo {
        modulo: "usuarios",
        prohibidos: &[
            "Miembro",
            "NuevoMiembro",
            "Rol",
            "AgregarPersona",
            "CambiarRol",
            "ErrorGuardar",
        ],
    },
];

/// Las excepciones vigentes. `GET …/roles` crea los roles base la primera vez que se pide (spec 006, decisión 1; spec
/// 007, decisión 1): el dueño debe confirmarla o cambiarla.
pub const EXCEPCIONES_CQRS: [Excepcion; 1] = [Excepcion {
    archivo: "usuarios/outbound/src/lectura.rs",
    palabra: "INSERT",
    motivo: "GET roles crea los roles base si faltan, en el mismo viaje que los lee (spec 006, decisión 1)",
}];

/// Todo nombre que empiece así es de escritura o de comandos: puertos `Guardar…`, servicios y puertos `Comandos…` y
/// adaptadores `Escritura…`.
const PREFIJOS_DE_ESCRITURA: [&str; 3] = ["Guardar", "Comandos", "Escritura"];

/// Módulos de archivo que son del lado de los comandos.
const MODULOS_DE_ESCRITURA: [&str; 2] = ["escritura", "comandos"];

/// Palabras de SQL que escriben.
const SQL_QUE_ESCRIBE: [&str; 5] = ["INSERT", "UPDATE", "DELETE", "TRUNCATE", "MERGE"];

/// Un archivo es de consultas si se llama `consultas.rs` o `lectura.rs`: el nombre marca el lado.
const NOMBRES_DE_CONSULTAS: [&str; 2] = ["consultas", "lectura"];

/// Las capas de un módulo donde viven consultas.
const CAPAS_CON_CONSULTAS: [&str; 3] = ["application", "inbound", "outbound"];

/// Quita los comentarios (`//` y `/* */`) de un fuente de Rust sin tocar los textos entre comillas ni las líneas
/// (para que los números de línea sigan valiendo). Los textos se dejan porque el SQL vive en ellos.
pub fn sin_comentarios(fuente: &str) -> String {
    let c: Vec<char> = fuente.chars().collect();
    let mut salida = String::with_capacity(fuente.len());
    let (mut i, mut en_texto) = (0, false);
    while i < c.len() {
        let (a, b) = (c[i], c.get(i + 1).copied());
        if en_texto {
            salida.push(a);
            if a == '\\'
                && let Some(b) = b
            {
                salida.push(b);
                i += 1;
            } else if a == '"' {
                en_texto = false;
            }
        } else if a == '/' && b == Some('/') {
            while i < c.len() && c[i] != '\n' {
                i += 1;
            }
            continue;
        } else if a == '/' && b == Some('*') {
            i += 2;
            while i < c.len() && !(c[i] == '*' && c.get(i + 1) == Some(&'/')) {
                if c[i] == '\n' {
                    salida.push('\n');
                }
                i += 1;
            }
            i += 2;
            continue;
        } else if a == '\'' && b == Some('"') && c.get(i + 2) == Some(&'\'') {
            // El carácter `'"'` no abre un texto.
            salida.push_str("'\"'");
            i += 3;
            continue;
        } else {
            en_texto = a == '"';
            salida.push(a);
        }
        i += 1;
    }
    salida
}

/// Las palabras de un fuente (letras, dígitos y `_`) con su número de línea.
fn palabras(fuente: &str) -> Vec<(usize, String)> {
    let mut v = Vec::new();
    for (n, linea) in fuente.lines().enumerate() {
        let mut actual = String::new();
        for ch in linea.chars().chain(std::iter::once(' ')) {
            if ch.is_alphanumeric() || ch == '_' {
                actual.push(ch);
            } else if !actual.is_empty() {
                v.push((n + 1, std::mem::take(&mut actual)));
            }
        }
    }
    v
}

/// ¿Por qué esta palabra no puede estar en código de consultas? `None` si puede.
fn motivo_de(palabra: &str, prohibidos: &[&str]) -> Option<&'static str> {
    if prohibidos.contains(&palabra) {
        Some("entidad o tipo de escritura del módulo")
    } else if PREFIJOS_DE_ESCRITURA.iter().any(|p| palabra.starts_with(p))
        || MODULOS_DE_ESCRITURA.contains(&palabra)
    {
        Some("puerto, servicio o adaptador de escritura")
    } else if SQL_QUE_ESCRIBE.contains(&palabra.to_ascii_uppercase().as_str()) {
        Some("SQL que escribe")
    } else {
        None
    }
}

/// Revisa el fuente de un archivo de consultas y devuelve una línea por cada cosa de escritura que nombra:
/// `archivo:línea: palabra (motivo)`. Las palabras de `permitidas` (las excepciones de ese archivo) se saltan. Vacío =
/// cumple.
pub fn escrituras_en_consultas(
    archivo: &str,
    fuente: &str,
    prohibidos: &[&str],
    permitidas: &[&str],
) -> Vec<String> {
    palabras(&sin_comentarios(fuente))
        .into_iter()
        .filter(|(_, p)| !permitidas.contains(&p.to_ascii_uppercase().as_str()))
        .filter_map(|(linea, p)| motivo_de(&p, prohibidos).map(|m| format!("{archivo}:{linea}: {p} ({m})")))
        .collect()
}

/// Todos los `.rs` de una carpeta, recursivamente y en orden.
fn archivos_rs(carpeta: &Path) -> Vec<PathBuf> {
    let Ok(entradas) = fs::read_dir(carpeta) else {
        return Vec::new();
    };
    let mut rutas: Vec<PathBuf> = entradas.filter_map(|e| e.ok().map(|e| e.path())).collect();
    rutas.sort();
    rutas
        .into_iter()
        .flat_map(|r| {
            if r.is_dir() {
                archivos_rs(&r)
            } else if r.extension().is_some_and(|x| x == "rs") {
                vec![r]
            } else {
                Vec::new()
            }
        })
        .collect()
}

/// Los archivos de consultas de un módulo, por capa: los `.rs` de `modulos/<modulo>/<capa>/src` cuyo nombre es
/// `consultas` o `lectura`. Devuelve (capa, ruta desde `modulos`).
fn archivos_de_consultas(modulos: &Path, modulo: &str) -> Vec<(&'static str, String)> {
    CAPAS_CON_CONSULTAS
        .iter()
        .flat_map(|capa| {
            archivos_rs(&modulos.join(modulo).join(capa).join("src"))
                .into_iter()
                .filter(|r| {
                    r.file_stem()
                        .and_then(|s| s.to_str())
                        .is_some_and(|s| NOMBRES_DE_CONSULTAS.contains(&s))
                })
                .filter_map(|r| {
                    let relativa = r.strip_prefix(modulos).ok()?.to_str()?.to_owned();
                    Some((*capa, relativa))
                })
        })
        .collect()
}

/// Revisa los archivos de consultas de cada módulo de `modulos` (la carpeta `modules/`). Un módulo con reglas en
/// `reglas` debe tener al menos un archivo de consultas en cada capa (si no, la prueba no vigilaría nada). Las
/// excepciones se aplican por archivo y palabra. Devuelve las violaciones; vacío = cumple.
pub fn revisar_consultas(modulos: &Path, reglas: &[ReglasModulo], excepciones: &[Excepcion]) -> Vec<String> {
    let mut errores = Vec::new();
    let Ok(entradas) = fs::read_dir(modulos) else {
        return vec![format!("no se pudo leer {}", modulos.display())];
    };
    let mut nombres: Vec<String> = entradas
        .filter_map(|e| e.ok())
        .filter(|e| e.path().is_dir())
        .filter_map(|e| e.file_name().into_string().ok())
        .collect();
    nombres.sort();
    for modulo in nombres {
        let regla = reglas.iter().find(|r| r.modulo == modulo);
        let prohibidos = regla.map_or(&[][..], |r| r.prohibidos);
        let archivos = archivos_de_consultas(modulos, &modulo);
        if regla.is_some() {
            for capa in CAPAS_CON_CONSULTAS {
                if !archivos.iter().any(|(c, _)| *c == capa) {
                    errores.push(format!(
                        "{modulo}/{capa}: no hay archivo de consultas (consultas.rs o lectura.rs)"
                    ));
                }
            }
        }
        for (_, ruta) in archivos {
            let permitidas: Vec<&str> = excepciones
                .iter()
                .filter(|e| e.archivo == ruta)
                .map(|e| e.palabra)
                .collect();
            let fuente = fs::read_to_string(modulos.join(&ruta)).unwrap_or_default();
            errores.extend(escrituras_en_consultas(&ruta, &fuente, prohibidos, &permitidas));
        }
    }
    errores
}
