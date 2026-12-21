//! Reglas de dependencias de `arquitectura.md` (sección 3 y ARCH-01) como funciones puras. Las pruebas de este crate
//! las aplican al grafo real del workspace (`cargo metadata`) y a grafos de mentira que deben fallar.

pub mod cqrs;
pub mod lexico;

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
const INFRAESTRUCTURA: [&str; 11] = [
    "axum",
    "sqlx",
    "pgvector",
    "tokio",
    "tower",
    "tower-http",
    "rig-core",
    "rig-agent",
    "reqwest",
    "oauth2",
    "rmcp",
];

/// Lo que cada adaptador tampoco puede usar: el de entrada no toca la base (ARCH-02) y el de salida no sirve HTTP.
const PROHIBIDO_EN_INBOUND: [&str; 1] = ["sqlx"];
const PROHIBIDO_EN_OUTBOUND: [&str; 2] = ["axum", "tower-http"];

/// Crates externos que solo pueden usar los crates nombrados (los adaptadores que los envuelven): `lettre` es del adaptador de
/// correo, así el dominio, la aplicación y los demás módulos no conocen al cliente SMTP (spec 010, 010-R8); `rig-core` es del
/// adaptador de IA, y `base64` (aprobado el 2026-12-15, spec 012) de los dos adaptadores que codifican imágenes: el puente
/// de ChatGPT (`ia-outbound`) y `render` (`publicaciones-outbound`). `pgvector` (aprobado el 2026-12-17, spec 025) es del
/// adaptador de la base de `ia`, el único que guarda y busca vectores.
const RESERVADOS: [(&str, &[&str]); 4] = [
    ("lettre", &["notificaciones-outbound"]),
    ("rig-core", &["ia-outbound"]),
    ("base64", &["ia-outbound", "publicaciones-outbound"]),
    ("pgvector", &["ia-outbound"]),
];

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
            } else if let Some((_, duenos)) = RESERVADOS.iter().find(|(r, _)| r == d)
                && !duenos.contains(&c.nombre.as_str())
            {
                errores.push(format!(
                    "{} no puede usar {d}: solo {}",
                    c.nombre,
                    duenos.join(" y ")
                ));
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
