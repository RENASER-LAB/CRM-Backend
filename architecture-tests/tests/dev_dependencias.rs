//! Ninguna prueba usa el dominio ni la aplicación de OTRO módulo: los módulos se hablan por su API pública
//! (`arquitectura.md` §1 y §3). `dependencias.rs` revisa las dependencias normales; esta revisa las de pruebas, que antes
//! quedaban sin mirar (incidente I-001 de la spec 021: unas pruebas usaron `usuarios-domain` y nada falló). Se permiten
//! en pruebas el `-api` y el `-outbound` de otros módulos (este último, para migrar sus tablas en pruebas de integración).
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::process::Command;

/// Un crate de `modules/` con sus dependencias de pruebas, por nombre.
struct ConPruebas {
    nombre: String,
    de_pruebas: Vec<String>,
}

/// Lee de `cargo metadata` los crates de `modules/` con sus dependencias de tipo `dev`. `apps/` (la raíz de composición,
/// que sí arma servicios de varios módulos en sus pruebas) y `architecture-tests` quedan fuera. La usa la prueba del
/// grafo real.
fn grafo_real() -> Vec<ConPruebas> {
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
    let salida = Command::new(cargo)
        .args(["metadata", "--format-version", "1", "--no-deps", "--offline"])
        .current_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/.."))
        .output()
        .expect("cargo metadata");
    assert!(
        salida.status.success(),
        "{}",
        String::from_utf8_lossy(&salida.stderr)
    );
    let meta: serde_json::Value = serde_json::from_slice(&salida.stdout).unwrap();
    meta["packages"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|p| {
            p["manifest_path"]
                .as_str()
                .is_some_and(|m| m.contains("/modules/"))
        })
        .map(|p| ConPruebas {
            nombre: p["name"].as_str().unwrap().into(),
            de_pruebas: p["dependencies"]
                .as_array()
                .unwrap()
                .iter()
                .filter(|d| d["kind"].as_str() == Some("dev"))
                .map(|d| d["name"].as_str().unwrap().into())
                .collect(),
        })
        .collect()
}

/// El módulo y la capa de un crate de módulo (`usuarios-domain` → `("usuarios", "domain")`); `None` si no es de un
/// módulo (kernel, plataforma, apps…).
fn modulo_y_capa(nombre: &str) -> Option<(&str, &str)> {
    let (modulo, capa) = nombre.rsplit_once('-')?;
    matches!(capa, "api" | "domain" | "application" | "inbound" | "outbound").then_some((modulo, capa))
}

/// Las dependencias de pruebas prohibidas: el `-domain` o el `-application` de otro módulo. Las usan las dos pruebas.
fn prohibidas(crates: &[ConPruebas]) -> Vec<String> {
    let mut malas = Vec::new();
    for c in crates {
        let Some((propio, _)) = modulo_y_capa(&c.nombre) else {
            continue;
        };
        for d in &c.de_pruebas {
            if let Some((otro, capa)) = modulo_y_capa(d)
                && otro != propio
                && matches!(capa, "domain" | "application")
            {
                malas.push(format!("{} usa en pruebas {d}: usa su API pública", c.nombre));
            }
        }
    }
    malas
}

#[test]
fn ninguna_prueba_usa_el_dominio_ni_la_aplicacion_de_otro_modulo() {
    let malas = prohibidas(&grafo_real());
    assert!(malas.is_empty(), "{malas:#?}");
}

#[test]
fn una_prueba_que_usa_el_dominio_de_otro_modulo_se_detecta() {
    let de = |nombre: &str, deps: &[&str]| ConPruebas {
        nombre: nombre.into(),
        de_pruebas: deps.iter().map(|d| (*d).into()).collect(),
    };
    let falso = [
        de("empresas-application", &["usuarios-domain", "empresas-domain"]),
        de("publicaciones-outbound", &["empresas-outbound", "archivos-api"]),
        de("ventas-application", &["eventos-application"]),
    ];
    assert_eq!(
        prohibidas(&falso),
        vec![
            "empresas-application usa en pruebas usuarios-domain: usa su API pública".to_owned(),
            "ventas-application usa en pruebas eventos-application: usa su API pública".to_owned(),
        ]
    );
}
