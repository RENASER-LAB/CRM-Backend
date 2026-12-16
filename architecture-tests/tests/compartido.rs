//! scripts/compartido.sh frena un commit que toca algo compartido (regla 1 de «Varios agentes en paralelo» en AGENTS.md)
//! y deja pasar el resto. Cada caso arma un índice de git propio y temporal (GIT_INDEX_FILE): no toca el del repositorio.
#![allow(clippy::unwrap_used)]

use std::path::PathBuf;
use std::process::Command;

/// La raíz del repositorio.
fn raiz() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..")
}

/// Corre scripts/compartido.sh con un índice que solo tiene estas rutas (como archivos vacíos) y con los `--propio`
/// dados. Devuelve si salió en 0.
fn pasa(rutas: &[&str], propios: &[&str]) -> bool {
    let indice = std::env::temp_dir().join(format!(
        "compartido-{}-{}",
        std::process::id(),
        rutas.join("+").replace('/', "_")
    ));
    let git = |args: &[&str]| {
        let s = Command::new("git")
            .args(args)
            .current_dir(raiz())
            .env("GIT_INDEX_FILE", &indice)
            .status()
            .unwrap();
        assert!(s.success(), "git {args:?}");
    };
    // Índice igual a HEAD: solo lo agregado abajo cuenta como «por commitear».
    git(&["read-tree", "HEAD"]);
    let vacio = "e69de29bb2d1d6434b8b29ae775ad8c2e48c5391";
    for r in rutas {
        git(&[
            "update-index",
            "--add",
            "--cacheinfo",
            &format!("100644,{vacio},{r}"),
        ]);
    }
    let mut cmd = Command::new("bash");
    cmd.arg("scripts/compartido.sh")
        .current_dir(raiz())
        .env("GIT_INDEX_FILE", &indice);
    for p in propios {
        cmd.args(["--propio", p]);
    }
    let salida = cmd.output().unwrap();
    let _ = std::fs::remove_file(&indice);
    salida.status.success()
}

#[test]
fn lo_de_un_modulo_pasa_y_lo_compartido_frena() {
    assert!(pasa(&[], &[]), "sin cambios, pasa");
    assert!(
        pasa(&["modules/chats-prueba/domain/src/nuevo.rs"], &[]),
        "el dominio de un módulo no es compartido"
    );
    assert!(
        !pasa(&["shared/kernel/src/nuevo.rs"], &[]),
        "el kernel es compartido"
    );
    assert!(
        !pasa(&["modules/chats-prueba/api/src/nuevo.rs"], &[]),
        "la API pública de un módulo es compartida"
    );
    assert!(
        !pasa(&["modules/x/domain/src/a.rs", "scripts/nuevo.sh"], &[]),
        "basta con un archivo compartido"
    );
}

#[test]
fn el_dueno_de_un_modulo_puede_marcar_su_api_como_propia() {
    assert!(pasa(
        &["modules/chats-prueba/api/src/nuevo.rs"],
        &["modules/chats-prueba/api"]
    ));
    assert!(
        !pasa(
            &["modules/chats-prueba/api/src/a.rs", "apps/api/src/lib.rs"],
            &["modules/chats-prueba/api"]
        ),
        "lo propio no tapa lo demás compartido"
    );
}
