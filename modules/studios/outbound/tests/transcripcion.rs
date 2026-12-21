//! Pruebas del transcriptor con programas Whisper simulados (un script de Python de prueba que escribe el JSON). Sin
//! Python3 fallan con un mensaje claro. El programa real (faster-whisper) no se usa aquí: es lento y baja un modelo.
#![allow(clippy::unwrap_used)]

mod comun;

use comun::Carpeta;
use std::path::Path;
use std::process::Command;
use std::time::Duration;
use studios_application::ports::outbound::{ErrorPaso, Transcriptor};
use studios_outbound::transcripcion::{ConfigWhisper, ErrorConfigWhisper, TranscriptorWhisper};

/// Falla con un mensaje claro si no hay `python3`.
fn exigir_python() {
    let ok = Command::new("python3")
        .arg("--version")
        .output()
        .is_ok_and(|o| o.status.success());
    assert!(
        ok,
        "FALTA python3: instálalo para correr las pruebas del transcriptor de Studios"
    );
}

/// Un transcriptor cuyo "Whisper" es el script `cuerpo` de Python (recibe video y ruta de salida, como `words.py`).
fn con_script(c: &Carpeta, cuerpo: &str, tiempo: Duration) -> TranscriptorWhisper {
    exigir_python();
    let script = c.ruta("whisper_falso.py");
    std::fs::write(
        &script,
        format!("import sys, json, time\nvideo, salida = sys.argv[1], sys.argv[2]\n{cuerpo}\n"),
    )
    .unwrap();
    TranscriptorWhisper::nuevo(ConfigWhisper {
        interprete: "python3".into(),
        script,
        carpeta_trabajo: c.ruta("trabajo"),
        tiempo,
    })
}

/// Un archivo de video de mentira (el script falso no lo lee).
fn video(c: &Carpeta) -> std::path::PathBuf {
    let ruta = c.ruta("v.mp4");
    std::fs::write(&ruta, b"x").unwrap();
    ruta
}

/// Cuántas carpetas de trabajo quedaron.
fn restos(c: &Carpeta) -> usize {
    std::fs::read_dir(c.ruta("trabajo")).map_or(0, Iterator::count)
}

// Aceptación: 041-R6
/// Las palabras salen con sus tiempos en milisegundos, y la carpeta de trabajo se borra.
#[tokio::test]
async fn lee_las_palabras_con_sus_tiempos() {
    let c = Carpeta::nueva();
    let t = con_script(
        &c,
        r#"json.dump([{"text":" Hola","start":0.52,"end":0.9},{"text":"mundo","start":1.0,"end":1.4}], open(salida, "w"))"#,
        Duration::from_secs(20),
    );
    let p = t.transcribir(&video(&c)).await.unwrap();
    assert_eq!(p.len(), 2);
    assert_eq!(
        (p[0].texto.as_str(), p[0].inicio_ms, p[0].fin_ms),
        ("Hola", 520, 900)
    );
    assert_eq!(restos(&c), 0);
}

// Seguridad: tiempos imposibles del programa se rechazan antes de llegar al montaje.
/// Tiempos negativos, al revés o fuera de orden son inválidos.
#[tokio::test]
async fn rechaza_tiempos_invalidos() {
    let c = Carpeta::nueva();
    for json in [
        r#"[{"text":"a","start":2.0,"end":1.0}]"#,
        r#"[{"text":"a","start":-3,"end":1.0}]"#,
        r#"[{"text":"a","start":5,"end":6},{"text":"b","start":1,"end":2}]"#,
        r#"{"no":"es una lista"}"#,
    ] {
        let t = con_script(
            &c,
            &format!("open(salida, 'w').write('{json}')"),
            Duration::from_secs(20),
        );
        let r = t.transcribir(&video(&c)).await;
        assert!(matches!(r, Err(ErrorPaso::Invalido(_))), "{json}: {r:?}");
    }
}

/// Un programa que falla es un fallo del servicio (se puede reintentar), y uno lento vence su tiempo.
#[tokio::test]
async fn programa_que_falla_o_tarda() {
    let c = Carpeta::nueva();
    let falla = con_script(&c, "sys.exit(3)", Duration::from_secs(20));
    assert_eq!(
        falla.transcribir(&video(&c)).await.err(),
        Some(ErrorPaso::Servicio)
    );
    let lento = con_script(&c, "time.sleep(30)", Duration::from_millis(300));
    assert_eq!(lento.transcribir(&video(&c)).await.err(), Some(ErrorPaso::Tiempo));
    let sin_salida = con_script(&c, "pass", Duration::from_secs(20));
    assert_eq!(
        sin_salida.transcribir(&video(&c)).await.err(),
        Some(ErrorPaso::Servicio)
    );
    assert_eq!(restos(&c), 0);
}

/// Un video que no está en el disco, o con ruta relativa, es inválido sin lanzar nada.
#[tokio::test]
async fn video_inexistente_es_invalido() {
    let c = Carpeta::nueva();
    let t = con_script(&c, "pass", Duration::from_secs(20));
    assert!(matches!(
        t.transcribir(&c.ruta("no_esta.mp4")).await,
        Err(ErrorPaso::Invalido(_))
    ));
    assert!(matches!(
        t.transcribir(Path::new("v.mp4")).await,
        Err(ErrorPaso::Invalido(_))
    ));
}

// Seguridad: el programa corre dentro de la carpeta de trabajo, así que las rutas relativas no sirven y se rechazan al configurar.
/// Una ruta relativa (del script, del intérprete o de la carpeta) se rechaza al crear el transcriptor, antes de transcribir y
/// sin crear nada en el disco; `nuevo` no la deja pasar al transcribir.
#[tokio::test]
async fn rechaza_rutas_relativas_al_configurar() {
    exigir_python();
    let c = Carpeta::nueva();
    let tiempo = Duration::from_secs(5);
    let con = |interprete: &str, script: std::path::PathBuf, carpeta: std::path::PathBuf| ConfigWhisper {
        interprete: interprete.into(),
        script,
        carpeta_trabajo: carpeta,
        tiempo,
    };
    for mala in [
        con("python3", "words.py".into(), c.ruta("trabajo")),
        con("bin/python", c.ruta("s.py"), c.ruta("trabajo")),
        con("python3", c.ruta("s.py"), "trabajo".into()),
    ] {
        assert_eq!(
            TranscriptorWhisper::validado(mala.clone()).err(),
            Some(ErrorConfigWhisper)
        );
        let t = TranscriptorWhisper::nuevo(mala);
        assert_eq!(t.transcribir(&video(&c)).await.err(), Some(ErrorPaso::Servicio));
    }
    assert!(
        !c.ruta("trabajo").exists(),
        "no debe crear carpetas con una configuración inválida"
    );
    assert!(TranscriptorWhisper::validado(con("python3", c.ruta("s.py"), c.ruta("t"))).is_ok());
}
