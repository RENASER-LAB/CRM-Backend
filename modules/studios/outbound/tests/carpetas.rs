//! Las carpetas de disco: una ruta que sale de la carpeta (por `..` o por un enlace simbólico) se rechaza; lo de adentro pasa.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use kernel::EmpresaId;
use std::os::unix::fs::symlink;
use std::path::PathBuf;
use studios_application::ports::outbound::{Carpetas, ErrorRuta};
use studios_domain::RutaRelativa;
use studios_outbound::CarpetasDisco;
use uuid::Uuid;

/// Una carpeta temporal propia con `entrada/` y `salida/` y un archivo secreto afuera.
fn escenario() -> (PathBuf, CarpetasDisco) {
    let base = std::env::temp_dir().join(format!("studios-carpetas-{}", Uuid::new_v4().simple()));
    std::fs::create_dir_all(base.join("entrada/videos")).unwrap();
    std::fs::create_dir_all(base.join("salida")).unwrap();
    std::fs::write(base.join("entrada/videos/ok.mp4"), b"video").unwrap();
    std::fs::write(base.join("secreto.txt"), b"no sale").unwrap();
    (base.clone(), CarpetasDisco::nuevo(base.join("entrada"), base.join("salida")))
}

#[tokio::test]
async fn un_archivo_dentro_de_la_entrada_se_resuelve() {
    // Aceptación: 041-R4
    let (base, c) = escenario();
    let real = c.material(&RutaRelativa::nueva("videos/ok.mp4").unwrap()).await.unwrap();
    assert!(real.starts_with(base.canonicalize().unwrap().join("entrada")));
    assert_eq!(c.material(&RutaRelativa::nueva("videos/no-existe.mp4").unwrap()).await, Err(ErrorRuta::Fuera));
    assert_eq!(c.material(&RutaRelativa::nueva("videos").unwrap()).await, Err(ErrorRuta::Fuera), "una carpeta no es material");
}

#[tokio::test]
async fn un_enlace_simbolico_que_sale_de_la_entrada_se_rechaza() {
    // Aceptación: 041-R4
    // Seguridad: entrada no confiable, enlace simbólico fuera de la carpeta
    let (base, c) = escenario();
    symlink(base.join("secreto.txt"), base.join("entrada/videos/enlace.mp4")).unwrap();
    symlink(&base, base.join("entrada/salto")).unwrap();
    assert_eq!(c.material(&RutaRelativa::nueva("videos/enlace.mp4").unwrap()).await, Err(ErrorRuta::Fuera));
    assert_eq!(c.material(&RutaRelativa::nueva("salto/secreto.txt").unwrap()).await, Err(ErrorRuta::Fuera));
}

#[tokio::test]
async fn la_descarga_no_sale_de_la_carpeta_de_salida() {
    // Seguridad: entrada no confiable, `..` y rutas absolutas al leer un video
    let (base, c) = escenario();
    let (empresa, produccion) = (EmpresaId::desde(Uuid::new_v4()), Uuid::new_v4());
    let (destino, relativa) = c.destino(empresa, produccion, 1);
    std::fs::write(&destino, b"mp4").unwrap();
    assert_eq!(c.leer_video(&relativa).await.unwrap(), b"mp4");
    for mala in ["../secreto.txt", "/etc/passwd", "a/../../secreto.txt", ""] {
        assert_eq!(c.leer_video(mala).await, Err(ErrorRuta::Fuera), "{mala}");
    }
    symlink(base.join("secreto.txt"), base.join("salida/enlace.mp4")).unwrap();
    assert_eq!(c.leer_video("enlace.mp4").await, Err(ErrorRuta::Fuera));
}
