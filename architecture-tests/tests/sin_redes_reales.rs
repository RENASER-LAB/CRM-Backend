//! Publicar es simulado en esta fase (spec 023, R13 y criterio 4): ningún código del servicio nombra las direcciones de la API de
//! Meta ni de TikTok, y el adaptador de salida de publicaciones no usa un cliente HTTP. Revisa el código real y, con una carpeta
//! de mentira, que una dirección prohibida sí se detecta (el caso que debe fallar).
#![allow(clippy::unwrap_used)]

use std::fs;
use std::path::{Path, PathBuf};

/// Las direcciones de las API reales de Meta y TikTok (n8n las usa; aquí no pueden aparecer hasta que el dueño apruebe cuentas).
const DIRECCIONES_PROHIBIDAS: [&str; 4] = [
    "graph.facebook.com",
    "graph.instagram.com",
    "open.tiktokapis.com",
    "open-api.tiktok.com",
];

/// Lo que delata un cliente HTTP en el adaptador de publicar.
const CLIENTES_HTTP: [&str; 2] = ["reqwest", "ClienteHttp"];

/// Todos los `.rs` de una carpeta, recursivamente.
fn fuentes(carpeta: &Path, dentro: &mut Vec<PathBuf>) {
    let Ok(entradas) = fs::read_dir(carpeta) else {
        return;
    };
    for e in entradas {
        let ruta = e.unwrap().path();
        if ruta.is_dir() {
            fuentes(&ruta, dentro);
        } else if ruta.extension().is_some_and(|x| x == "rs") {
            dentro.push(ruta);
        }
    }
}

/// Cada archivo de `carpetas` que contiene alguna de `palabras`, con la palabra.
fn hallazgos(carpetas: &[PathBuf], palabras: &[&str]) -> Vec<String> {
    let mut archivos = Vec::new();
    for c in carpetas {
        fuentes(c, &mut archivos);
    }
    archivos
        .iter()
        .flat_map(|a| {
            let texto = fs::read_to_string(a).unwrap();
            palabras
                .iter()
                .filter(move |p| texto.contains(**p))
                .map(move |p| format!("{}: {p}", a.display()))
        })
        .collect()
}

/// La raíz del repositorio.
fn raiz() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
}

/// Las carpetas `src` de todos los módulos y de las apps, más `platform/src`.
fn codigo_del_servicio() -> Vec<PathBuf> {
    let mut carpetas = vec![raiz().join("platform/src"), raiz().join("shared/kernel/src")];
    for base in ["modules", "apps"] {
        for m in fs::read_dir(raiz().join(base)).unwrap() {
            let m = m.unwrap().path();
            carpetas.push(m.join("src"));
            for capa in ["api", "domain", "application", "inbound", "outbound"] {
                carpetas.push(m.join(capa).join("src"));
            }
        }
    }
    carpetas
}

// Aceptación: 023-R13
#[test]
fn ningun_codigo_nombra_la_api_de_meta_ni_de_tiktok() {
    assert_eq!(
        hallazgos(&codigo_del_servicio(), &DIRECCIONES_PROHIBIDAS),
        Vec::<String>::new()
    );
}

// Aceptación: 023-R13
#[test]
fn el_adaptador_de_publicar_no_usa_un_cliente_http() {
    let salida = raiz().join("modules/publicaciones/outbound/src/salida");
    assert!(salida.is_dir(), "falta el adaptador de salida");
    assert_eq!(hallazgos(&[salida], &CLIENTES_HTTP), Vec::<String>::new());
}

#[test]
fn una_direccion_prohibida_o_un_cliente_http_se_detectan() {
    let carpeta = std::env::temp_dir().join(format!("crm-sin-redes-{}", std::process::id()));
    fs::create_dir_all(carpeta.join("salida")).unwrap();
    fs::write(
        carpeta.join("salida/red.rs"),
        "const URL: &str = \"https://graph.facebook.com/v21.0/me\";",
    )
    .unwrap();
    fs::write(carpeta.join("cliente.rs"), "use reqwest::Client;").unwrap();
    let direcciones = hallazgos(std::slice::from_ref(&carpeta), &DIRECCIONES_PROHIBIDAS);
    let clientes = hallazgos(std::slice::from_ref(&carpeta), &CLIENTES_HTTP);
    fs::remove_dir_all(&carpeta).unwrap();
    assert_eq!(direcciones.len(), 1, "{direcciones:?}");
    assert_eq!(clientes.len(), 1, "{clientes:?}");
}
