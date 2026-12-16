//! La guía para crear el cliente OAuth de Google (specs/011-opciones-ingreso/guia-google.md) no se queda vieja: nombra
//! la URL de retorno exacta del Keycloak local y todas las variables de Google que usa deploy/local. Solo lee archivos.
#![allow(clippy::unwrap_used)]

/// Lee un archivo del repositorio, relativo a la raíz del workspace.
fn leer(ruta: &str) -> String {
    std::fs::read_to_string(format!("{}/../../{ruta}", env!("CARGO_MANIFEST_DIR"))).unwrap()
}

// Aceptación: 011-R8
#[test]
fn la_guia_de_google_tiene_la_url_de_retorno_y_las_variables_de_deploy_local() {
    let guia = leer("specs/011-opciones-ingreso/guia-google.md");
    let compose = leer("deploy/local/compose.yaml");
    // El puerto publicado de Keycloak sale del compose («127.0.0.1:PUERTO:8080»), no se supone.
    let puerto = compose
        .lines()
        .find_map(|l| {
            l.trim()
                .trim_start_matches("- ")
                .trim_matches('"')
                .strip_prefix("127.0.0.1:")?
                .strip_suffix(":8080")
                .map(str::to_owned)
        })
        .unwrap();
    let retorno = format!("http://127.0.0.1:{puerto}/realms/crm/broker/google/endpoint");
    assert!(
        guia.contains(&retorno),
        "la guía debe dar la URL de retorno exacta: {retorno}"
    );
    let variables: std::collections::BTreeSet<&str> = compose
        .split(|c: char| !(c.is_ascii_uppercase() || c == '_'))
        .filter(|p| p.starts_with("CRM_GOOGLE_"))
        .collect();
    assert!(!variables.is_empty(), "deploy/local usa variables de Google");
    for v in variables {
        assert!(guia.contains(v), "la guía no explica la variable {v}");
    }
}
