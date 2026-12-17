//! Cada módulo con migraciones se recompila cuando cambian (issue #59): `sqlx::migrate!` las guarda en el binario y Cargo solo se entera
//! por el `build.rs` del módulo. Revisa los módulos reales y, con una carpeta de mentira, que uno sin él sí se detecta.
#![allow(clippy::unwrap_used)]

use std::fs;
use std::path::{Path, PathBuf};

/// La línea que pide la documentación de SQLx 0.9.1 en el `build.rs`.
const AVISO: &str = r#"println!("cargo:rerun-if-changed=migrations");"#;

/// Los módulos de `modulos` que tienen `outbound/migrations` y cuyo `outbound/build.rs` falta o no lleva [`AVISO`].
fn sin_aviso(modulos: &Path) -> Vec<String> {
    let mut faltan: Vec<String> = fs::read_dir(modulos)
        .unwrap()
        .map(|m| m.unwrap().path())
        .filter(|m| m.join("outbound/migrations").is_dir())
        .filter(|m| !fs::read_to_string(m.join("outbound/build.rs")).is_ok_and(|b| b.contains(AVISO)))
        .map(|m| m.file_name().unwrap().to_string_lossy().into_owned())
        .collect();
    faltan.sort();
    faltan
}

#[test]
fn cada_modulo_con_migraciones_se_recompila_cuando_cambian() {
    let modulos = Path::new(env!("CARGO_MANIFEST_DIR")).join("../modules");
    assert_eq!(
        sin_aviso(&modulos),
        Vec::<String>::new(),
        "les falta outbound/build.rs con {AVISO}"
    );
}

#[test]
fn un_modulo_con_migraciones_y_sin_su_aviso_se_detecta() {
    let raiz: PathBuf = std::env::temp_dir().join(format!("crm-migraciones-{}", std::process::id()));
    for (modulo, migraciones, build) in [
        ("bueno", true, Some(AVISO)),
        ("sin-archivo", true, None),
        ("sin-linea", true, Some("fn main() {}")),
        ("sin-migraciones", false, None),
    ] {
        let salida = raiz.join(modulo).join("outbound");
        fs::create_dir_all(if migraciones {
            salida.join("migrations")
        } else {
            salida.clone()
        })
        .unwrap();
        if let Some(texto) = build {
            fs::write(salida.join("build.rs"), texto).unwrap();
        }
    }
    let faltan = sin_aviso(&raiz);
    fs::remove_dir_all(&raiz).unwrap();
    assert_eq!(faltan, vec!["sin-archivo", "sin-linea"]);
}
