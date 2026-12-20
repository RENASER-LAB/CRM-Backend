//! Aplica las reglas al grafo real del workspace y comprueba con grafos de mentira que una violación sí se detecta.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use architecture_tests::{Crate, revisar};
use std::process::Command;

/// El grafo real: cada miembro del workspace con sus dependencias normales, leído de `cargo metadata`.
fn grafo_real() -> Vec<Crate> {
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
        .map(|p| Crate {
            nombre: p["name"].as_str().unwrap().into(),
            deps: p["dependencies"]
                .as_array()
                .unwrap()
                .iter()
                .filter(|d| d["kind"].is_null())
                .map(|d| d["name"].as_str().unwrap().into())
                .collect(),
        })
        .collect()
}

fn c(nombre: &str, deps: &[&str]) -> Crate {
    Crate {
        nombre: nombre.into(),
        deps: deps.iter().map(|d| (*d).into()).collect(),
    }
}

// Aceptación: 001-R18
#[test]
fn el_workspace_cumple_la_arquitectura() {
    let grafo = grafo_real();
    assert!(
        grafo.len() >= 48,
        "se esperaban los 48 crates, hay {}",
        grafo.len()
    );
    let errores = revisar(&grafo);
    assert!(errores.is_empty(), "violaciones:\n{}", errores.join("\n"));
}

#[test]
fn los_modulos_de_la_024_no_forman_ciclos_y_seguimiento_no_depende_de_captacion() {
    // Aceptación: 024-A43-B1
    let grafo = grafo_real();
    let nombres: Vec<&str> = grafo.iter().map(|c| c.nombre.as_str()).collect();
    for modulo in ["anuncios", "campanas", "captacion", "webhooks", "generador"] {
        assert!(
            nombres.iter().any(|n| n.starts_with(&format!("{modulo}-"))),
            "falta el módulo {modulo}"
        );
    }
    let de_seguimiento = grafo.iter().filter(|c| c.nombre.starts_with("seguimiento-"));
    for c in de_seguimiento {
        assert!(
            !c.deps.iter().any(|d| d.starts_with("captacion-")),
            "{} depende de captación",
            c.nombre
        );
    }
    // Un ciclo de mentira entre campañas y captación se detecta (la regla general de ciclos, aplicada a estos módulos).
    let e = revisar(&[
        c("kernel", &[]),
        c("campanas-api", &["kernel"]),
        c("captacion-api", &["kernel"]),
        c("campanas-outbound", &["captacion-api"]),
        c("captacion-outbound", &["campanas-api"]),
    ]);
    assert!(e.iter().any(|x| x.contains("ciclo")), "{e:?}");
}

#[test]
fn el_dominio_que_usa_la_base_se_detecta() {
    let e = revisar(&[c("kernel", &[]), c("ventas-domain", &["kernel", "sqlx"])]);
    assert_eq!(e, vec!["ventas-domain no puede usar sqlx (ARCH-01 y ARCH-02)"]);
}

#[test]
fn el_adaptador_de_entrada_que_usa_la_base_se_detecta() {
    let e = revisar(&[c("kernel", &[]), c("ventas-inbound", &["kernel", "sqlx"])]);
    assert_eq!(e, vec!["ventas-inbound no puede usar sqlx (ARCH-01 y ARCH-02)"]);
}

#[test]
fn el_adaptador_de_salida_que_sirve_http_se_detecta() {
    let e = revisar(&[c("ventas-outbound", &["axum"])]);
    assert_eq!(e, vec!["ventas-outbound no puede usar axum (ARCH-01 y ARCH-02)"]);
}

#[test]
fn el_handler_que_usa_el_repositorio_se_detecta() {
    let e = revisar(&[
        c("ventas-outbound", &[]),
        c("ventas-inbound", &["ventas-outbound"]),
    ]);
    assert_eq!(e, vec!["ventas-inbound no puede depender de ventas-outbound"]);
}

#[test]
fn leer_el_dominio_de_otro_modulo_se_detecta() {
    let e = revisar(&[c("pagos-domain", &[]), c("ventas-outbound", &["pagos-domain"])]);
    assert_eq!(e, vec!["ventas-outbound no puede depender de pagos-domain"]);
}

#[test]
fn la_api_de_otro_modulo_si_se_puede_usar_desde_un_adaptador() {
    assert!(revisar(&[c("pagos-api", &[]), c("ventas-outbound", &["pagos-api"])]).is_empty());
    assert!(revisar(&[c("pagos-api", &[]), c("ventas-inbound", &["pagos-api"])]).is_empty());
}

#[test]
fn la_aplicacion_no_puede_usar_la_api_de_otro_modulo() {
    let e = revisar(&[c("pagos-api", &[]), c("ventas-application", &["pagos-api"])]);
    assert_eq!(e, vec!["ventas-application no puede depender de pagos-api"]);
}

#[test]
fn un_ciclo_entre_modulos_se_detecta() {
    let e = revisar(&[
        c("pagos-api", &[]),
        c("ventas-api", &[]),
        c("ventas-outbound", &["pagos-api"]),
        c("pagos-outbound", &["ventas-api"]),
    ]);
    assert_eq!(e, vec!["ciclo entre módulos: pagos -> ventas -> pagos"]);
}

// Aceptación: 010-R8
#[test]
fn lettre_solo_lo_usa_el_adaptador_de_correo() {
    let bien = revisar(&[c("notificaciones-outbound", &["lettre"])]);
    assert!(bien.is_empty(), "{bien:?}");
    // Ni el dominio ni la aplicación ni la entrada ni otro módulo lo conocen (el dominio y la aplicación, además, por ARCH-01
    // no pueden usar infraestructura; aquí se prueba la regla propia de lettre).
    for crate_ajeno in [
        "notificaciones-domain",
        "notificaciones-application",
        "notificaciones-inbound",
        "usuarios-outbound",
        "crm-api",
        "plataforma",
    ] {
        let e = revisar(&[c(crate_ajeno, &["lettre"])]);
        assert_eq!(
            e,
            vec![format!(
                "{crate_ajeno} no puede usar lettre: solo notificaciones-outbound"
            )],
            "{crate_ajeno}"
        );
    }
}

#[test]
fn rig_core_solo_lo_usa_el_adaptador_de_ia() {
    let bien = revisar(&[c("ia-outbound", &["rig-core"])]);
    assert!(bien.is_empty(), "{bien:?}");
    // El núcleo ya lo rechaza por ARCH-01; los adaptadores, la app y `plataforma` por ser reservado.
    for crate_ajeno in [
        "publicaciones-outbound",
        "ia-inbound",
        "notificaciones-outbound",
        "crm-api",
        "plataforma",
    ] {
        let e = revisar(&[c(crate_ajeno, &["rig-core"])]);
        assert_eq!(
            e,
            vec![format!("{crate_ajeno} no puede usar rig-core: solo ia-outbound")],
            "{crate_ajeno}"
        );
    }
}

#[test]
fn pgvector_solo_lo_usa_el_adaptador_de_salida_de_ia() {
    assert!(revisar(&[c("ia-outbound", &["pgvector"])]).is_empty());
    for crate_ajeno in [
        "publicaciones-outbound",
        "usuarios-outbound",
        "crm-api",
        "plataforma",
    ] {
        let e = revisar(&[c(crate_ajeno, &["pgvector"])]);
        assert_eq!(
            e,
            vec![format!("{crate_ajeno} no puede usar pgvector: solo ia-outbound")],
            "{crate_ajeno}"
        );
    }
    // En el núcleo es infraestructura (ARCH-01), aunque sea del mismo módulo.
    for nucleo in ["ia-domain", "ia-application", "ia-api"] {
        let e = revisar(&[c(nucleo, &["pgvector"])]);
        assert_eq!(
            e,
            vec![format!("{nucleo} no puede usar pgvector (ARCH-01 y ARCH-02)")]
        );
    }
}

#[test]
fn base64_solo_lo_usan_los_adaptadores_de_ia_y_de_render() {
    for permitido in ["ia-outbound", "publicaciones-outbound"] {
        let bien = revisar(&[c(permitido, &["base64"])]);
        assert!(bien.is_empty(), "{permitido}: {bien:?}");
    }
    for crate_ajeno in [
        "ia-inbound",
        "publicaciones-inbound",
        "archivos-outbound",
        "notificaciones-outbound",
        "crm-api",
        "plataforma",
    ] {
        let e = revisar(&[c(crate_ajeno, &["base64"])]);
        assert_eq!(
            e,
            vec![format!(
                "{crate_ajeno} no puede usar base64: solo ia-outbound y publicaciones-outbound"
            )],
            "{crate_ajeno}"
        );
    }
}

#[test]
fn plataforma_no_puede_depender_de_un_modulo() {
    let e = revisar(&[c("ventas-api", &[]), c("plataforma", &["ventas-api"])]);
    assert_eq!(e, vec!["plataforma no puede depender de ventas-api"]);
}
