//! Las carpetas de disco: una ruta que sale de la carpeta (por `..` o por un enlace simbólico) se rechaza; lo de adentro pasa.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use kernel::EmpresaId;
use std::os::unix::fs::symlink;
use std::path::PathBuf;
use studios_application::ports::outbound::{Carpetas, ErrorRuta};
use studios_domain::RutaRelativa;
use studios_outbound::CarpetasDisco;
use uuid::Uuid;

/// La empresa dueña de `videos/ok.mp4` en las pruebas.
const EMPRESA_A: u128 = 0xA1;
/// Otra empresa, que no tiene carpeta ni archivos.
const EMPRESA_B: u128 = 0xB2;

/// Una empresa de las pruebas.
fn empresa(n: u128) -> EmpresaId {
    EmpresaId::desde(Uuid::from_u128(n))
}

/// Una carpeta temporal propia con `entrada/<empresa A>/` y `salida/` y un archivo secreto afuera.
fn escenario() -> (PathBuf, CarpetasDisco) {
    let base = std::env::temp_dir().join(format!("studios-carpetas-{}", Uuid::new_v4().simple()));
    std::fs::create_dir_all(base.join(format!("entrada/{}/videos", empresa(EMPRESA_A).valor()))).unwrap();
    std::fs::create_dir_all(base.join("salida")).unwrap();
    std::fs::write(
        base.join(format!("entrada/{}/videos/ok.mp4", empresa(EMPRESA_A).valor())),
        b"video",
    )
    .unwrap();
    std::fs::write(base.join("secreto.txt"), b"no sale").unwrap();
    (
        base.clone(),
        CarpetasDisco::nuevo(base.join("entrada"), base.join("salida")),
    )
}

#[tokio::test]
async fn un_archivo_dentro_de_la_entrada_se_resuelve() {
    // Aceptación: 041-R4
    let (base, c) = escenario();
    let real = c
        .material(empresa(EMPRESA_A), &RutaRelativa::nueva("videos/ok.mp4").unwrap())
        .await
        .unwrap();
    assert!(
        real.starts_with(
            base.canonicalize()
                .unwrap()
                .join("entrada")
                .join(empresa(EMPRESA_A).valor().to_string())
        )
    );
    assert_eq!(
        c.material(
            empresa(EMPRESA_A),
            &RutaRelativa::nueva("videos/no-existe.mp4").unwrap()
        )
        .await,
        Err(ErrorRuta::Fuera)
    );
    assert_eq!(
        c.material(empresa(EMPRESA_A), &RutaRelativa::nueva("videos").unwrap())
            .await,
        Err(ErrorRuta::Fuera),
        "una carpeta no es material"
    );
}

#[tokio::test]
async fn un_enlace_simbolico_que_sale_de_la_entrada_se_rechaza() {
    // Aceptación: 041-R4
    // Seguridad: entrada no confiable, enlace simbólico fuera de la carpeta
    let (base, c) = escenario();
    symlink(
        base.join("secreto.txt"),
        base.join(format!(
            "entrada/{}/videos/enlace.mp4",
            empresa(EMPRESA_A).valor()
        )),
    )
    .unwrap();
    symlink(
        &base,
        base.join(format!("entrada/{}/salto", empresa(EMPRESA_A).valor())),
    )
    .unwrap();
    assert_eq!(
        c.material(
            empresa(EMPRESA_A),
            &RutaRelativa::nueva("videos/enlace.mp4").unwrap()
        )
        .await,
        Err(ErrorRuta::Fuera)
    );
    assert_eq!(
        c.material(
            empresa(EMPRESA_A),
            &RutaRelativa::nueva("salto/secreto.txt").unwrap()
        )
        .await,
        Err(ErrorRuta::Fuera)
    );
}

#[tokio::test]
async fn la_descarga_no_sale_de_la_carpeta_de_salida() {
    // Seguridad: entrada no confiable, `..` y rutas absolutas al leer un video
    let (base, c) = escenario();
    let (empresa, produccion) = (EmpresaId::desde(Uuid::new_v4()), Uuid::new_v4());
    let (destino, relativa) = c.destino(empresa, produccion, 1).await;
    std::fs::write(&destino, b"mp4").unwrap();
    assert_eq!(c.leer_video(&relativa).await.unwrap(), b"mp4");
    for mala in ["../secreto.txt", "/etc/passwd", "a/../../secreto.txt", ""] {
        assert_eq!(c.leer_video(mala).await, Err(ErrorRuta::Fuera), "{mala}");
    }
    symlink(base.join("secreto.txt"), base.join("salida/enlace.mp4")).unwrap();
    assert_eq!(c.leer_video("enlace.mp4").await, Err(ErrorRuta::Fuera));
}

#[tokio::test]
async fn el_archivo_de_otra_empresa_no_se_resuelve_y_da_lo_mismo_que_uno_inexistente() {
    // Aceptación: 041-R4
    // Seguridad: aislamiento entre empresas; la respuesta no revela si el archivo existe en otra
    let (_, c) = escenario();
    let ruta = RutaRelativa::nueva("videos/ok.mp4").unwrap();
    assert!(
        c.material(empresa(EMPRESA_A), &ruta).await.is_ok(),
        "la dueña sí lo ve"
    );
    let de_otra = c.material(empresa(EMPRESA_B), &ruta).await;
    let inexistente = c
        .material(
            empresa(EMPRESA_B),
            &RutaRelativa::nueva("videos/no-existe.mp4").unwrap(),
        )
        .await;
    assert_eq!(de_otra, Err(ErrorRuta::Fuera));
    assert_eq!(
        de_otra, inexistente,
        "existe en otra empresa y no existe: la misma respuesta"
    );
}

#[tokio::test]
async fn un_video_que_pasa_del_tope_dice_demasiado_grande_y_no_fuera() {
    // Aceptación: 041-R8
    let (base, c) = escenario();
    let (empresa, produccion) = (EmpresaId::desde(Uuid::new_v4()), Uuid::new_v4());
    let (destino, relativa) = c.destino(empresa, produccion, 1).await;
    // Un archivo disperso: ocupa casi nada en el disco pero mide 256 MiB y un byte.
    let f = std::fs::File::create(&destino).unwrap();
    f.set_len((256 << 20) + 1).unwrap();
    assert_eq!(c.leer_video(&relativa).await, Err(ErrorRuta::DemasiadoGrande));
    assert_eq!(
        c.leer_video("no-existe.mp4").await,
        Err(ErrorRuta::Fuera),
        "lo que no existe sigue siendo «fuera»"
    );
    drop(base);
}

#[tokio::test]
async fn desde_otra_empresa_ni_la_ruta_con_el_id_de_la_primera_ni_un_enlace_a_su_carpeta_dan_el_archivo() {
    // Aceptación: 041-R4
    // Seguridad: el ataque probable entre empresas (si la carpeta fuera común, las dos rutas resolverían)
    let (base, c) = escenario();
    let (a, b) = (empresa(EMPRESA_A), empresa(EMPRESA_B));
    // La empresa B tiene su carpeta y un archivo; A tiene el suyo (`videos/ok.mp4`, del escenario).
    std::fs::create_dir_all(base.join(format!("entrada/{}", b.valor()))).unwrap();
    std::fs::write(
        base.join(format!("entrada/{}/propio.mp4", b.valor())),
        b"video de B",
    )
    .unwrap();
    // 1. B pide «<uuid de A>/videos/ok.mp4»: con una carpeta común sería el archivo de A.
    let ajena = RutaRelativa::nueva(&format!("{}/videos/ok.mp4", a.valor())).unwrap();
    assert_eq!(c.material(b, &ajena).await, Err(ErrorRuta::Fuera));
    // 2. Dentro de la carpeta de A hay un enlace simbólico que apunta a la carpeta de B: A no puede leer lo de B por él.
    symlink(
        base.join(format!("entrada/{}", b.valor())),
        base.join(format!("entrada/{}/hacia-b", a.valor())),
    )
    .unwrap();
    let por_enlace = RutaRelativa::nueva("hacia-b/propio.mp4").unwrap();
    assert_eq!(c.material(a, &por_enlace).await, Err(ErrorRuta::Fuera));
    // Y cada una sigue viendo lo suyo.
    assert!(
        c.material(b, &RutaRelativa::nueva("propio.mp4").unwrap())
            .await
            .is_ok()
    );
    assert!(
        c.material(a, &RutaRelativa::nueva("videos/ok.mp4").unwrap())
            .await
            .is_ok()
    );
}
