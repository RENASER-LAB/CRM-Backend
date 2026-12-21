//! Pruebas del montaje con FFmpeg real: un MP4 vertical con dos cortes y subtítulos, el control de calidad y los caminos
//! que deben fallar. Si falta FFmpeg fallan con un mensaje claro (no se saltan).
#![allow(clippy::unwrap_used)]

mod comun;

use comun::{
    Carpeta, exigir_ffmpeg, flujo, generar_desfasado, generar_hueco, generar_marcas,
    generar_mkv_sin_duracion, generar_silencioso, generar_sin_duracion_variable, generar_video,
    guardar_copia, medir_marcas, sha256sum, sondear,
};
use std::path::{Path, PathBuf};
use std::time::Duration;
use studios_application::ports::outbound::{ErrorPaso, MaterialParaMontar, Montador, VideoMontado};
use studios_domain::{Corte, Formato, LimitesPlan, MaterialDelPlan, Palabra, PlanEdicion};
use studios_outbound::montaje::{ConfigMontaje, MontadorFfmpeg};
use uuid::Uuid;

const CON_VOZ: Uuid = Uuid::from_u128(0xA);
const SIN_AUDIO: Uuid = Uuid::from_u128(0xB);

/// Una palabra de prueba.
fn palabra(texto: &str, i: u32, f: u32) -> Palabra {
    Palabra {
        texto: texto.to_owned(),
        inicio_ms: i,
        fin_ms: f,
    }
}

/// Un material de prueba en el disco.
fn material(id: Uuid, ruta: PathBuf, duracion_ms: u32, palabras: Vec<Palabra>) -> MaterialParaMontar {
    MaterialParaMontar {
        id,
        ruta,
        duracion_ms,
        palabras,
    }
}

/// Un corte del material.
fn corte(material: Uuid, inicio_ms: u32, fin_ms: u32, es_gancho: bool) -> Corte {
    Corte {
        material,
        inicio_ms,
        fin_ms,
        es_gancho,
    }
}

/// El plan comprobado de esos cortes para `pedida` milisegundos.
fn plan(cortes: Vec<Corte>, subtitulos: bool, pedida: u32) -> PlanEdicion {
    let mats = [
        MaterialDelPlan {
            id: CON_VOZ,
            duracion_ms: 8000,
        },
        MaterialDelPlan {
            id: SIN_AUDIO,
            duracion_ms: 4000,
        },
    ];
    PlanEdicion::comprobar(
        "Prueba",
        cortes,
        subtitulos,
        LimitesPlan {
            duracion_ms: pedida,
            materiales: &mats,
        },
    )
    .unwrap()
}

/// La carpeta con un material con voz (8 s, 1280x720 con audio) y otro sin audio (4 s).
fn materiales(c: &Carpeta) -> Vec<MaterialParaMontar> {
    generar_video(&c.ruta("a.mp4"), 8, 1280, 720, true);
    generar_video(&c.ruta("b.mp4"), 4, 1280, 720, false);
    let voz = vec![
        palabra("Hola", 1100, 1500),
        palabra("esto", 1600, 1900),
        palabra("es", 1950, 2100),
        palabra("una", 2150, 2300),
        palabra("prueba", 2350, 2900),
        palabra("fuera", 6000, 6400),
    ];
    vec![
        material(CON_VOZ, c.ruta("a.mp4"), 8000, voz),
        material(SIN_AUDIO, c.ruta("b.mp4"), 4000, Vec::new()),
    ]
}

/// El plan base: gancho de 2,5 s del material con voz y 2 s del material sin audio = 4,5 s.
fn plan_base(subtitulos: bool) -> PlanEdicion {
    plan(
        vec![corte(CON_VOZ, 1000, 3500, true), corte(SIN_AUDIO, 0, 2000, false)],
        subtitulos,
        4500,
    )
}

/// El montador con la configuración por defecto.
fn montador() -> MontadorFfmpeg {
    MontadorFfmpeg::nuevo(ConfigMontaje::default())
}

/// Cuántas carpetas de trabajo (`.montaje-*`) quedaron en `carpeta`.
fn restos(carpeta: &Path) -> usize {
    std::fs::read_dir(carpeta)
        .unwrap()
        .filter_map(Result::ok)
        .filter(|e| e.file_name().to_string_lossy().starts_with(".montaje"))
        .count()
}

// Aceptación: 041-R8
/// Un MP4 vertical real con dos cortes y subtítulos: 1080x1920, H.264, AAC, 30 fps, duración del plan, y el control pasa.
#[tokio::test]
async fn monta_un_mp4_vertical_con_dos_cortes_y_subtitulos() {
    exigir_ffmpeg();
    let c = Carpeta::nueva();
    let mats = materiales(&c);
    let destino = c.ruta("salida/final.mp4");
    let m = montador();
    let video = m
        .montar(&plan_base(true), Formato::Vertical, &mats, &destino)
        .await
        .unwrap();
    assert_eq!(video.ruta, destino);
    guardar_copia(&destino, "vertical.mp4");
    let s = sondear(&destino);
    let v = flujo(&s, "video").unwrap();
    let a = flujo(&s, "audio").unwrap();
    assert_eq!(
        (v["width"].as_u64(), v["height"].as_u64()),
        (Some(1080), Some(1920))
    );
    assert_eq!(
        (v["codec_name"].as_str(), v["avg_frame_rate"].as_str()),
        (Some("h264"), Some("30/1"))
    );
    assert_eq!(
        (a["codec_name"].as_str(), a["sample_rate"].as_str()),
        (Some("aac"), Some("48000"))
    );
    let duracion: f64 = s["format"]["duration"].as_str().unwrap().parse().unwrap();
    assert!((duracion - 4.5).abs() < 0.3, "duración {duracion}");
    let control = m
        .controlar(&video, &plan_base(true), Formato::Vertical)
        .await
        .unwrap();
    assert!(control.problemas.is_empty(), "{:?}", control.problemas);
    assert_eq!((control.ancho, control.alto), (1080, 1920));
    assert_eq!(
        restos(destino.parent().unwrap()),
        0,
        "quedó una carpeta de trabajo"
    );
}

// Aceptación: 041-R8
/// El encuadre con recorte centrado funciona en los otros formatos y el audio de un material sin pista es silencio.
#[tokio::test]
async fn monta_formato_cuadrado_y_horizontal() {
    exigir_ffmpeg();
    let c = Carpeta::nueva();
    let mats = materiales(&c);
    let p = plan(
        vec![corte(SIN_AUDIO, 0, 1500, true), corte(CON_VOZ, 0, 1500, false)],
        false,
        3000,
    );
    let m = montador();
    for (formato, nombre) in [(Formato::Cuadrado, "c.mp4"), (Formato::Horizontal, "h.mp4")] {
        let v = m.montar(&p, formato, &mats, &c.ruta(nombre)).await.unwrap();
        let control = m.controlar(&v, &p, formato).await.unwrap();
        assert!(
            control.problemas.is_empty(),
            "{formato:?}: {:?}",
            control.problemas
        );
        assert!(flujo(&sondear(&v.ruta), "audio").is_some());
    }
}

// Aceptación: 041-R8
/// Medir da una huella SHA-256 estable (mismo contenido, misma huella) y la duración.
#[tokio::test]
async fn mide_huella_y_duracion() {
    exigir_ffmpeg();
    let c = Carpeta::nueva();
    generar_video(&c.ruta("a.mp4"), 3, 640, 360, true);
    generar_video(&c.ruta("otro.mp4"), 2, 640, 360, true);
    std::fs::copy(c.ruta("a.mp4"), c.ruta("copia.mp4")).unwrap();
    let m = montador();
    let (h1, d1) = m.medir(&c.ruta("a.mp4")).await.unwrap();
    let (h2, _) = m.medir(&c.ruta("copia.mp4")).await.unwrap();
    let (h3, _) = m.medir(&c.ruta("otro.mp4")).await.unwrap();
    assert_eq!((h1.len(), h1.chars().all(|x| x.is_ascii_hexdigit())), (64, true));
    assert_eq!(h1, h2);
    assert_ne!(h1, h3);
    assert!((2900..=3200).contains(&d1), "duración {d1}");
}

// Aceptación: 041-R8
/// El control de calidad detecta la duración, las medidas y la falta de audio, y un archivo ilegible.
#[tokio::test]
async fn el_control_detecta_los_problemas() {
    exigir_ffmpeg();
    let c = Carpeta::nueva();
    generar_video(&c.ruta("sin_audio.mp4"), 2, 1280, 720, false);
    std::fs::write(c.ruta("roto.mp4"), b"esto no es un video").unwrap();
    let m = montador();
    let largo = plan(vec![corte(CON_VOZ, 0, 6000, true)], false, 6000);
    let r = m
        .controlar(
            &VideoMontado {
                ruta: c.ruta("sin_audio.mp4"),
            },
            &largo,
            Formato::Vertical,
        )
        .await
        .unwrap();
    let todos = r.problemas.join(" | ");
    assert!(
        todos.contains("mide 1280x720")
            && todos.contains("audio")
            && todos.contains("la pista de video dura 2000"),
        "{todos}"
    );
    let roto = m
        .controlar(
            &VideoMontado {
                ruta: c.ruta("roto.mp4"),
            },
            &largo,
            Formato::Vertical,
        )
        .await
        .unwrap();
    assert_eq!(roto.problemas, vec!["el archivo no se puede leer".to_owned()]);
}

/// Un video ilegible es inválido al medir y al montar, y no deja nada en el destino.
#[tokio::test]
async fn un_video_ilegible_es_invalido() {
    exigir_ffmpeg();
    let c = Carpeta::nueva();
    std::fs::write(c.ruta("a.mp4"), b"basura").unwrap();
    let m = montador();
    assert!(matches!(
        m.medir(&c.ruta("a.mp4")).await,
        Err(ErrorPaso::Invalido(_))
    ));
    let mats = vec![
        material(CON_VOZ, c.ruta("a.mp4"), 8000, vec![]),
        material(SIN_AUDIO, c.ruta("a.mp4"), 4000, vec![]),
    ];
    let destino = c.ruta("final.mp4");
    let r = m
        .montar(&plan_base(false), Formato::Vertical, &mats, &destino)
        .await;
    assert!(matches!(r, Err(ErrorPaso::Invalido(_))), "{r:?}");
    assert!(!destino.exists());
}

/// Un montaje que se pasa del tiempo falla con `Tiempo` y no deja un MP4 a medias ni carpetas de trabajo.
#[tokio::test]
async fn el_tiempo_vencido_no_deja_un_mp4_a_medias() {
    exigir_ffmpeg();
    let c = Carpeta::nueva();
    let mats = materiales(&c);
    let m = MontadorFfmpeg::nuevo(ConfigMontaje {
        tiempo_montaje: Duration::from_millis(1),
        ..ConfigMontaje::default()
    });
    let destino = c.ruta("final.mp4");
    let r = m
        .montar(&plan_base(true), Formato::Vertical, &mats, &destino)
        .await;
    assert_eq!(r.err(), Some(ErrorPaso::Tiempo));
    assert!(!destino.exists(), "quedó un archivo en el destino");
    assert_eq!(restos(&c.0), 0, "quedó una carpeta de trabajo");
}

// Seguridad: texto hostil en los subtítulos no rompe el montaje ni abre otras líneas de ASS.
/// Las palabras con llaves, barras y saltos se montan como texto inocuo.
#[tokio::test]
async fn texto_hostil_en_los_subtitulos() {
    exigir_ffmpeg();
    let c = Carpeta::nueva();
    let mut mats = materiales(&c);
    mats[0].palabras = vec![
        palabra("{\\an8\\pos(0,0)}hola", 1100, 1500),
        palabra(
            "\\N\nDialogue: 0,0:00:00.00,0:00:09.00,Principal,,0,0,0,,INYECTADO",
            1600,
            2000,
        ),
        palabra(&"X".repeat(5000), 2100, 2500),
        palabra("%{expr}':,;", 2600, 3000),
    ];
    let destino = c.ruta("final.mp4");
    let m = montador();
    let v = m
        .montar(&plan_base(true), Formato::Vertical, &mats, &destino)
        .await
        .unwrap();
    guardar_copia(&destino, "hostil.mp4");
    let control = m
        .controlar(&v, &plan_base(true), Formato::Vertical)
        .await
        .unwrap();
    assert!(control.problemas.is_empty(), "{:?}", control.problemas);
}

// Seguridad: un archivo que finge ser un video no puede leer otras rutas (lista blanca de lectores y de protocolos).
/// Un guion de unión de FFmpeg con extensión .mp4 que apunta a otro archivo se rechaza como ilegible.
#[tokio::test]
async fn un_guion_de_union_no_se_lee() {
    exigir_ffmpeg();
    let c = Carpeta::nueva();
    generar_video(&c.ruta("real.mp4"), 2, 320, 240, true);
    let guion = format!("ffconcat version 1.0\nfile '{}'\n", c.ruta("real.mp4").display());
    std::fs::write(c.ruta("falso.mp4"), guion).unwrap();
    let m = montador();
    assert!(matches!(
        m.medir(&c.ruta("falso.mp4")).await,
        Err(ErrorPaso::Invalido(_))
    ));
    assert!(m.medir(&c.ruta("real.mp4")).await.is_ok());
}

/// Un destino que no es .mp4, un material con ruta relativa o uno que no se entregó son inválidos.
#[tokio::test]
async fn rechaza_destinos_y_materiales_invalidos() {
    exigir_ffmpeg();
    let c = Carpeta::nueva();
    let mats = materiales(&c);
    let m = montador();
    let p = plan_base(false);
    assert!(matches!(
        m.montar(&p, Formato::Vertical, &mats, &c.ruta("x.mov")).await,
        Err(ErrorPaso::Invalido(_))
    ));
    assert!(matches!(
        m.montar(&p, Formato::Vertical, &mats[..1], &c.ruta("x.mp4"))
            .await,
        Err(ErrorPaso::Invalido(_))
    ));
    let mut relativos = mats.clone();
    relativos[0].ruta = PathBuf::from("a.mp4");
    assert!(matches!(
        m.montar(&p, Formato::Vertical, &relativos, &c.ruta("x.mp4"))
            .await,
        Err(ErrorPaso::Invalido(_))
    ));
    assert!(!c.ruta("x.mp4").exists());
}

/// Los cortes de la prueba de desfase: `n` cortes de 1 010 ms del material con voz; el corte `i` cae sobre la palabra `i % 7`.
fn cortes_largos(n: u32) -> Vec<Corte> {
    (0..n)
        .map(|i| corte(CON_VOZ, (i % 7) * 1000, (i % 7) * 1000 + 1010, i == 0))
        .collect()
}

/// Un material con voz (8 s) con una palabra por segundo: `p0` a `p7`, cada una a 100-500 ms de su segundo.
fn material_con_palabras_por_segundo(c: &Carpeta) -> Vec<MaterialParaMontar> {
    generar_video(&c.ruta("a.mp4"), 8, 1280, 720, true);
    let palabras = (0..8)
        .map(|k| palabra(&format!("p{k}"), k * 1000 + 100, k * 1000 + 500))
        .collect();
    vec![material(CON_VOZ, c.ruta("a.mp4"), 8000, palabras)]
}

// Aceptación: 041-R8
/// 40 cortes de 1 010 ms (plan de 40 400 ms) dan un video de 40,4 s en las dos pistas, no de 41,4 s, y el control pasa.
#[tokio::test]
async fn cuarenta_cortes_no_acumulan_desfase() {
    exigir_ffmpeg();
    let c = Carpeta::nueva();
    let mats = material_con_palabras_por_segundo(&c);
    let p = plan(cortes_largos(40), true, 40_400);
    let m = montador();
    let destino = c.ruta("largo.mp4");
    let v = m.montar(&p, Formato::Vertical, &mats, &destino).await.unwrap();
    guardar_copia(&destino, "largo.mp4");
    let s = sondear(&destino);
    for tipo in ["video", "audio"] {
        let d: f64 = flujo(&s, tipo).unwrap()["duration"]
            .as_str()
            .unwrap()
            .parse()
            .unwrap();
        assert!((d - 40.4).abs() < 0.1, "la pista de {tipo} dura {d}");
    }
    let control = m.controlar(&v, &p, Formato::Vertical).await.unwrap();
    assert!(control.problemas.is_empty(), "{:?}", control.problemas);
    assert!(
        (40_300..=40_500).contains(&control.duracion_ms),
        "{}",
        control.duracion_ms
    );
}

// Aceptación: 041-R8
/// Un MP4 con 2 s de imagen y 6 s de audio no pasa el control (se mide cada pista), y `medir` da la duración del video.
#[tokio::test]
async fn el_control_mide_cada_pista() {
    exigir_ffmpeg();
    let c = Carpeta::nueva();
    generar_desfasado(&c.ruta("desfasado.mp4"), 2, 6);
    let m = montador();
    let dos_segundos = plan(vec![corte(CON_VOZ, 0, 2000, true)], false, 2000);
    let r = m
        .controlar(
            &VideoMontado {
                ruta: c.ruta("desfasado.mp4"),
            },
            &dos_segundos,
            Formato::Horizontal,
        )
        .await
        .unwrap();
    assert!(
        r.problemas.iter().any(|p| p.contains("la pista de audio dura")),
        "{:?}",
        r.problemas
    );
    let (_, duracion) = m.medir(&c.ruta("desfasado.mp4")).await.unwrap();
    assert!((1900..=2100).contains(&duracion), "medir dio {duracion}");
}

/// Un corte que cae fuera de la pista de video real del material es inválido (no un fallo reintentable).
#[tokio::test]
async fn un_corte_fuera_del_video_es_invalido() {
    exigir_ffmpeg();
    let c = Carpeta::nueva();
    generar_video(&c.ruta("a.mp4"), 3, 1280, 720, true);
    generar_video(&c.ruta("b.mp4"), 4, 1280, 720, false);
    let mats = vec![
        material(CON_VOZ, c.ruta("a.mp4"), 8000, vec![]),
        material(SIN_AUDIO, c.ruta("b.mp4"), 4000, vec![]),
    ];
    let p = plan(
        vec![corte(CON_VOZ, 5000, 7000, true), corte(SIN_AUDIO, 0, 2000, false)],
        false,
        4000,
    );
    let r = montador()
        .montar(&p, Formato::Vertical, &mats, &c.ruta("x.mp4"))
        .await;
    assert!(matches!(r, Err(ErrorPaso::Invalido(_))), "{r:?}");
}

// Aceptación: 041-R4
/// La huella es la de los bytes del archivo: igual que `sha256sum`, y un archivo con las mismas pistas pero otro contenedor
/// da una huella distinta.
#[tokio::test]
async fn la_huella_es_la_de_los_bytes() {
    exigir_ffmpeg();
    let c = Carpeta::nueva();
    generar_video(&c.ruta("a.mp4"), 2, 640, 360, true);
    let otro = std::process::Command::new("ffmpeg")
        .args(["-v", "error", "-y", "-i"])
        .arg(c.ruta("a.mp4"))
        .args([
            "-c",
            "copy",
            "-metadata:s:v",
            "rotate=90",
            "-movflags",
            "+faststart",
        ])
        .arg(c.ruta("giro.mp4"))
        .output()
        .unwrap();
    assert!(otro.status.success());
    let m = montador();
    let (h1, _) = m.medir(&c.ruta("a.mp4")).await.unwrap();
    let (h2, _) = m.medir(&c.ruta("giro.mp4")).await.unwrap();
    assert_eq!(h1, sha256sum(&c.ruta("a.mp4")));
    assert_eq!(h2, sha256sum(&c.ruta("giro.mp4")));
    assert_ne!(h1, h2);
}

/// Un video corto sin voz (menos de 3 s, sin pista de audio o con una pista en silencio) se monta con audio y pasa el control.
#[tokio::test]
async fn un_video_corto_sin_voz_se_monta() {
    exigir_ffmpeg();
    let c = Carpeta::nueva();
    generar_video(&c.ruta("b.mp4"), 4, 1280, 720, false);
    generar_silencioso(&c.ruta("s.mp4"), 3);
    let m = montador();
    let ids = [(SIN_AUDIO, "b.mp4"), (CON_VOZ, "s.mp4")];
    for (id, nombre) in ids {
        let mats = vec![material(id, c.ruta(nombre), 3000, vec![])];
        let p = plan(vec![corte(id, 0, 1800, true)], false, 1800);
        let v = m
            .montar(&p, Formato::Cuadrado, &mats, &c.ruta(&format!("sal-{nombre}")))
            .await
            .unwrap();
        let control = m.controlar(&v, &p, Formato::Cuadrado).await.unwrap();
        assert!(control.problemas.is_empty(), "{nombre}: {:?}", control.problemas);
    }
}

// Aceptación: 041-R8
/// La imagen y el sonido siguen juntos con cuadros variables y con audio que empieza 1 s tarde: una marca visual y una sonora que
/// coinciden a los 3 s del material caen en el mismo instante (2,5 s) del video cortado de 0,5 a 4 s, que empieza antes que el audio.
#[tokio::test]
async fn la_sincronia_resiste_cuadros_variables_y_audio_tardio() {
    exigir_ffmpeg();
    let c = Carpeta::nueva();
    generar_marcas(&c.ruta("marcas.mp4"));
    let mats = vec![material(CON_VOZ, c.ruta("marcas.mp4"), 6000, vec![])];
    // El corte empieza a 0,5 s, antes de que arranque el audio (1 s): el audio entra tarde dentro del corte.
    let p = plan(vec![corte(CON_VOZ, 500, 4000, true)], false, 3500);
    let destino = c.ruta("sinc.mp4");
    montador()
        .montar(&p, Formato::Cuadrado, &mats, &destino)
        .await
        .unwrap();
    let (imagen, sonido) = medir_marcas(&destino);
    assert!((imagen - 2.5).abs() < 0.1, "la marca visual cae en {imagen} s");
    assert!((sonido - 2.5).abs() < 0.1, "la marca sonora cae en {sonido} s");
    assert!(
        (imagen - sonido).abs() < 0.05,
        "imagen {imagen} s y sonido {sonido} s deberían coincidir"
    );
}

// Aceptación: 041-R8
/// Matroska y WebM no declaran la duración por pista: se lee su etiqueta `DURATION` (o se cuentan los cuadros). Con 2 s de imagen
/// y 6 s de audio, `medir` da 2 s, un corte en 3-5 s es inválido (no un fallo reintentable) y uno dentro del video se monta.
#[tokio::test]
async fn matroska_y_webm_miden_la_pista_de_video() {
    exigir_ffmpeg();
    let c = Carpeta::nueva();
    generar_desfasado(&c.ruta("d.mkv"), 2, 6);
    generar_desfasado(&c.ruta("d.webm"), 2, 6);
    generar_mkv_sin_duracion(&c.ruta("p.mkv"), 2, 6);
    let m = montador();
    for nombre in ["d.mkv", "d.webm", "p.mkv"] {
        let ruta = c.ruta(nombre);
        let (_, duracion) = m.medir(&ruta).await.unwrap();
        assert!(
            (1900..=2150).contains(&duracion),
            "{nombre}: medir dio {duracion}"
        );
        let mats = vec![material(CON_VOZ, ruta, 8000, vec![])];
        let fuera = plan(vec![corte(CON_VOZ, 3000, 5000, true)], false, 2000);
        let r = m
            .montar(
                &fuera,
                Formato::Cuadrado,
                &mats,
                &c.ruta(&format!("fuera-{nombre}.mp4")),
            )
            .await;
        assert!(matches!(r, Err(ErrorPaso::Invalido(_))), "{nombre}: {r:?}");
        let dentro = plan(vec![corte(CON_VOZ, 0, 1500, true)], false, 1500);
        let v = m
            .montar(
                &dentro,
                Formato::Cuadrado,
                &mats,
                &c.ruta(&format!("dentro-{nombre}.mp4")),
            )
            .await
            .unwrap();
        let control = m.controlar(&v, &dentro, Formato::Cuadrado).await.unwrap();
        assert!(control.problemas.is_empty(), "{nombre}: {:?}", control.problemas);
    }
}

/// Sin espacio libre en disco para el montaje estimado, el montaje falla antes de empezar con un error reintentable (el espacio puede liberarse) y no queda nada.
#[tokio::test]
async fn sin_espacio_libre_es_un_error_claro() {
    exigir_ffmpeg();
    let c = Carpeta::nueva();
    let enorme = 4_000_000_000_u32;
    let mats = [MaterialDelPlan {
        id: CON_VOZ,
        duracion_ms: enorme,
    }];
    let limites = LimitesPlan {
        duracion_ms: enorme,
        materiales: &mats,
    };
    let p = PlanEdicion::comprobar("Enorme", vec![corte(CON_VOZ, 0, enorme, true)], false, limites).unwrap();
    let materiales = vec![material(CON_VOZ, c.ruta("a.mp4"), enorme, vec![])];
    let r = montador()
        .montar(&p, Formato::Vertical, &materiales, &c.ruta("final.mp4"))
        .await;
    assert_eq!(
        r.err(),
        Some(ErrorPaso::Servicio),
        "sin espacio se espera y se reintenta"
    );
    assert_eq!(restos(&c.0), 0);
}

// Aceptación: 041-R8
/// Un Matroska y un WebM de 8 s sin duración en ningún lado y con cuadros variables se miden por el instante de su último
/// paquete (no contando cuadros, que daría la mitad) y se montan.
#[tokio::test]
async fn sin_duracion_y_con_cuadros_variables_se_mide_el_ultimo_paquete() {
    exigir_ffmpeg();
    let c = Carpeta::nueva();
    let m = montador();
    for (nombre, formato) in [("v.mkv", "matroska"), ("v.webm", "webm")] {
        let ruta = c.ruta(nombre);
        generar_sin_duracion_variable(&ruta, formato);
        let (_, duracion) = m.medir(&ruta).await.unwrap();
        assert!(
            (7500..=8300).contains(&duracion),
            "{nombre}: medir dio {duracion}"
        );
        let mats = vec![material(CON_VOZ, ruta, 8000, vec![])];
        let p = plan(vec![corte(CON_VOZ, 5000, 7000, true)], false, 2000);
        let v = m
            .montar(
                &p,
                Formato::Cuadrado,
                &mats,
                &c.ruta(&format!("sal-{nombre}.mp4")),
            )
            .await
            .unwrap();
        let control = m.controlar(&v, &p, Formato::Cuadrado).await.unwrap();
        assert!(control.problemas.is_empty(), "{nombre}: {:?}", control.problemas);
    }
}

// Aceptación: 041-R8
/// Si el corte empieza dentro de un hueco de cuadros del video (solo hay imagen en 0 s y desde los 3 s), el video no se corre: la
/// marca visual y la sonora de los 3,5 s del material caen a los 2,5 s de un corte que empieza en 1 s.
#[tokio::test]
async fn la_sincronia_resiste_un_hueco_al_inicio_del_corte() {
    exigir_ffmpeg();
    let c = Carpeta::nueva();
    generar_hueco(&c.ruta("hueco.mp4"));
    let mats = vec![material(CON_VOZ, c.ruta("hueco.mp4"), 6000, vec![])];
    let p = plan(vec![corte(CON_VOZ, 1000, 5000, true)], false, 4000);
    let destino = c.ruta("hueco-sal.mp4");
    montador()
        .montar(&p, Formato::Cuadrado, &mats, &destino)
        .await
        .unwrap();
    let (imagen, sonido) = medir_marcas(&destino);
    assert!((imagen - 2.5).abs() < 0.1, "la marca visual cae en {imagen} s");
    assert!((sonido - 2.5).abs() < 0.1, "la marca sonora cae en {sonido} s");
}
