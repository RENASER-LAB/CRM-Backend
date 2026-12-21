//! Arma las órdenes de FFmpeg del montaje, en dos pasos para que la memoria quede acotada: cada corte se renderiza solo (un
//! decodificador a la vez) a un archivo intermedio con un número exacto de cuadros y de muestras de audio, y luego se unen
//! todos con el demuxer `concat`, se nivela el audio, se queman los subtítulos y se codifica el MP4 final. Todo son
//! argumentos sueltos que arma el servidor; ningún texto del usuario llega a un grafo (los subtítulos van en un archivo).

use super::proceso::arg;
use super::sonda::entrada_segura;
use std::collections::HashSet;
use std::ffi::OsString;
use std::path::Path;
use studios_domain::{Corte, Formato};
use uuid::Uuid;

/// Cuadros por segundo del video final.
pub(crate) const CUADROS_POR_SEGUNDO: u64 = 30;
/// Frecuencia del audio final.
const FRECUENCIA_AUDIO: u32 = 48_000;
/// Muestras de audio por cuadro de video (48 000 / 30): audio y video de cada corte miden lo mismo, sin desfase acumulado.
const MUESTRAS_POR_CUADRO: u64 = 1_600;
/// Calidad de los archivos intermedios (x264, casi sin pérdida visible; el final se vuelve a codificar a 20).
const CRF_INTERMEDIO: &str = "12";
/// Nombre del archivo de subtítulos dentro de la carpeta de trabajo (el proceso corre allí: la ruta no lleva caracteres especiales).
pub(crate) const ARCHIVO_SUBTITULOS: &str = "subtitulos.ass";
/// Nombre de la lista de intermedios para el demuxer `concat`.
pub(crate) const ARCHIVO_LISTA: &str = "lista.txt";
/// Nombre del MP4 parcial dentro de la carpeta de trabajo.
pub(crate) const ARCHIVO_PARCIAL: &str = "salida.mp4";
/// Lectores que acepta el paso final: el demuxer `concat` y el contenedor `mov` de los intermedios.
const FORMATOS_FINAL: &str = "concat,mov,mp4,m4a,3gp,3g2,mj2";

/// Un corte ya ubicado en el video final: cuántos cuadros tiene y cuándo empieza.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Tramo {
    pub cuadros: u64,
    /// Milisegundos en el video final donde empieza (los subtítulos usan este mismo tiempo).
    pub inicio_ms: u64,
}

/// Milisegundos como segundos con tres decimales (`1500` → `"1.500"`), la forma exacta que FFmpeg lee.
pub(crate) fn segundos(ms: u32) -> String {
    format!("{}.{:03}", ms / 1000, ms % 1000)
}

/// Ubica cada corte con cuadros enteros según el tiempo **acumulado**: el cuadro donde termina un corte es el redondeo del
/// tiempo total hasta él, así el error de redondeo no se suma y el video dura lo que dice el plan (40 cortes de 1 010 ms
/// dan 40 400 ms, no 41 400).
pub(crate) fn tramos(cortes: &[Corte]) -> Vec<Tramo> {
    let (mut acumulado_ms, mut cuadros_antes) = (0_u64, 0_u64);
    let mut salida = Vec::with_capacity(cortes.len());
    for c in cortes {
        acumulado_ms += u64::from(c.fin_ms.saturating_sub(c.inicio_ms));
        let hasta = (acumulado_ms * CUADROS_POR_SEGUNDO + 500) / 1000;
        salida.push(Tramo {
            cuadros: hasta - cuadros_antes,
            inicio_ms: (cuadros_antes * 1000 + CUADROS_POR_SEGUNDO / 2) / CUADROS_POR_SEGUNDO,
        });
        cuadros_antes = hasta;
    }
    salida
}

/// El nombre del archivo intermedio del corte `i`.
pub(crate) fn nombre_intermedio(i: usize) -> String {
    format!("corte-{i:03}.mov")
}

/// El contenido de la lista para el demuxer `concat`: un `file` por intermedio, con nombres simples.
pub(crate) fn lista_concat(cantidad: usize) -> String {
    (0..cantidad)
        .map(|i| format!("file '{}'\n", nombre_intermedio(i)))
        .collect()
}

/// El grafo de un corte: el video con fps fijo desde el instante 0 (sin `setpts`, que borraría los huecos iniciales), el
/// encuadre con relleno y recorte centrado, y exactamente `cuadros` cuadros (se repite el último si falta uno); el audio a
/// 48 kHz alineado a 0, estéreo y con exactamente `cuadros × 1 600` muestras, o silencio si el material no tiene audio.
pub(crate) fn grafo_corte(cuadros: u64, formato: Formato, con_audio: bool) -> String {
    let (ancho, alto) = formato.medidas();
    let muestras = cuadros * MUESTRAS_POR_CUADRO;
    let video = format!(
        "[0:v:0]fps={CUADROS_POR_SEGUNDO}:start_time=0,scale={ancho}:{alto}:force_original_aspect_ratio=increase,\
         crop={ancho}:{alto},setsar=1,format=yuv420p,tpad=stop=-1:stop_mode=clone,trim=end_frame={cuadros}[v]"
    );
    let audio = if con_audio {
        format!(
            "[0:a:0]aresample={FRECUENCIA_AUDIO}:async=1:first_pts=0,aformat=sample_fmts=s16:channel_layouts=stereo,\
             apad,atrim=end_sample={muestras}[a]"
        )
    } else {
        format!("anullsrc=r={FRECUENCIA_AUDIO}:cl=stereo,atrim=end_sample={muestras}[a]")
    };
    format!("{video};{audio}")
}

/// Los argumentos para renderizar un corte a su intermedio: tramo exacto del material (`-ss` y `-t`), el grafo de
/// [`grafo_corte`], video x264 casi sin pérdida y audio PCM en `mov`.
pub(crate) fn argumentos_corte(
    corte: &Corte,
    tramo: &Tramo,
    ruta: &Path,
    con_audio: bool,
    formato: Formato,
    salida: &str,
) -> Vec<OsString> {
    let mut args = ["-nostdin", "-hide_banner", "-nostats", "-v", "error", "-y"]
        .map(arg)
        .to_vec();
    args.extend([
        arg("-ss"),
        arg(segundos(corte.inicio_ms)),
        arg("-t"),
        arg(segundos(corte.fin_ms.saturating_sub(corte.inicio_ms))),
    ]);
    args.extend(entrada_segura(ruta));
    args.extend([
        arg("-filter_complex"),
        arg(grafo_corte(tramo.cuadros, formato, con_audio)),
    ]);
    args.extend(
        [
            "-map",
            "[v]",
            "-map",
            "[a]",
            "-c:v",
            "libx264",
            "-preset",
            "veryfast",
            "-crf",
            CRF_INTERMEDIO,
        ]
        .map(arg),
    );
    args.extend(["-pix_fmt", "yuv420p", "-c:a", "pcm_s16le", "-f", "mov", salida].map(arg));
    args
}

/// El grafo del paso final: subtítulos (o nada) sobre el video unido y, si se pide, `loudnorm` a -16 LUFS sobre el audio.
pub(crate) fn grafo_final(con_subtitulos: bool, nivelar: bool) -> String {
    let video = if con_subtitulos {
        format!("[0:v]subtitles=filename={ARCHIVO_SUBTITULOS}[vout]")
    } else {
        "[0:v]null[vout]".to_owned()
    };
    let nivel = if nivelar {
        "loudnorm=I=-16:TP=-1.5:LRA=11,"
    } else {
        ""
    };
    format!("{video};[0:a]{nivel}aresample={FRECUENCIA_AUDIO},aformat=channel_layouts=stereo[aout]")
}

/// Los argumentos del paso final: une los intermedios de [`ARCHIVO_LISTA`] con `concat` y codifica H.264 + AAC en MP4 hacia
/// [`ARCHIVO_PARCIAL`]. Corre en la carpeta de trabajo, por eso los nombres son relativos.
pub(crate) fn argumentos_final(con_subtitulos: bool, nivelar: bool) -> Vec<OsString> {
    let mut args = ["-nostdin", "-hide_banner", "-nostats", "-v", "error", "-y"]
        .map(arg)
        .to_vec();
    args.extend(
        [
            "-protocol_whitelist",
            "file",
            "-format_whitelist",
            FORMATOS_FINAL,
            "-f",
            "concat",
            "-i",
            ARCHIVO_LISTA,
        ]
        .map(arg),
    );
    args.extend([arg("-filter_complex"), arg(grafo_final(con_subtitulos, nivelar))]);
    args.extend(
        [
            "-map", "[vout]", "-map", "[aout]", "-c:v", "libx264", "-preset", "veryfast", "-crf", "20",
        ]
        .map(arg),
    );
    args.extend(["-profile:v", "high", "-pix_fmt", "yuv420p", "-r"].map(arg));
    args.push(arg(CUADROS_POR_SEGUNDO.to_string()));
    args.extend(["-c:a", "aac", "-b:a", "160k", "-ar"].map(arg));
    args.push(arg(FRECUENCIA_AUDIO.to_string()));
    args.extend(["-movflags", "+faststart", "-f", "mp4", ARCHIVO_PARCIAL].map(arg));
    args
}

/// Los materiales distintos que usan los cortes, sin repetir ids, en orden de aparición: así se sondea cada archivo una sola vez.
pub(crate) fn ids_unicos(cortes: &[Corte]) -> Vec<Uuid> {
    let mut vistos = HashSet::new();
    cortes
        .iter()
        .map(|c| c.material)
        .filter(|id| vistos.insert(*id))
        .collect()
}

#[cfg(test)]
mod pruebas {
    use super::*;

    /// Un corte de prueba del material 1.
    fn corte(inicio_ms: u32, fin_ms: u32) -> Corte {
        Corte {
            material: Uuid::from_u128(1),
            inicio_ms,
            fin_ms,
            es_gancho: false,
        }
    }

    /// Los milisegundos pasan a segundos exactos.
    #[test]
    fn segundos_exactos() {
        assert_eq!(segundos(1500), "1.500");
        assert_eq!(segundos(5), "0.005");
        assert_eq!(segundos(61_040), "61.040");
    }

    // Aceptación: 041-R8
    /// 40 cortes de 1 010 ms suman 1 212 cuadros (40,4 s) y no acumulan desfase; cada tramo empieza donde terminó el anterior.
    #[test]
    fn los_cuadros_siguen_el_tiempo_acumulado() {
        let cortes: Vec<Corte> = (0..40).map(|_| corte(0, 1010)).collect();
        let t = tramos(&cortes);
        assert_eq!(t.iter().map(|x| x.cuadros).sum::<u64>(), 1212);
        assert!(t.iter().all(|x| x.cuadros == 30 || x.cuadros == 31));
        let mut cuadros = 0;
        for x in &t {
            assert_eq!(x.inicio_ms, (cuadros * 1000 + 15) / 30);
            cuadros += x.cuadros;
        }
    }

    /// El grafo de un corte repite el último cuadro, recorta a los cuadros exactos y no usa `setpts`.
    #[test]
    fn grafo_de_corte_exacto() {
        let g = grafo_corte(45, Formato::Vertical, true);
        assert!(
            g.contains("fps=30:start_time=0")
                && g.contains("tpad=stop=-1:stop_mode=clone,trim=end_frame=45[v]")
        );
        assert!(g.contains("scale=1080:1920:force_original_aspect_ratio=increase,crop=1080:1920"));
        assert!(g.contains("aresample=48000:async=1:first_pts=0") && g.contains("atrim=end_sample=72000[a]"));
        assert!(!g.contains("setpts"));
    }

    /// Un material sin audio recibe silencio del largo exacto del corte.
    #[test]
    fn silencio_si_no_hay_audio() {
        let g = grafo_corte(30, Formato::Cuadrado, false);
        assert!(g.contains("anullsrc=r=48000:cl=stereo,atrim=end_sample=48000[a]") && !g.contains("[0:a:0]"));
    }

    /// El paso final une con `concat`, nivela solo si se pide y quema subtítulos solo si hay.
    #[test]
    fn paso_final() {
        let con = grafo_final(true, true);
        assert!(con.contains("subtitles=filename=subtitulos.ass[vout]") && con.contains("loudnorm"));
        let sin = grafo_final(false, false);
        assert!(sin.contains("[0:v]null[vout]") && !sin.contains("loudnorm"));
        assert_eq!(lista_concat(2), "file 'corte-000.mov'\nfile 'corte-001.mov'\n");
    }

    // Seguridad: cada entrada lleva su lista blanca y nada pasa por una línea de shell.
    #[test]
    fn entradas_con_lista_blanca() {
        let c = corte(1500, 3000);
        let t = Tramo {
            cuadros: 45,
            inicio_ms: 0,
        };
        let a: Vec<String> = argumentos_corte(
            &c,
            &t,
            Path::new("/a b;c.mp4"),
            true,
            Formato::Cuadrado,
            "corte-000.mov",
        )
        .iter()
        .map(|s| s.to_string_lossy().into_owned())
        .collect();
        assert!(
            a.windows(2)
                .any(|w| w[0] == "-protocol_whitelist" && w[1] == "file")
        );
        assert!(a.windows(2).any(|w| w[0] == "-format_whitelist"));
        assert!(a.contains(&"-nostdin".to_owned()) && a.contains(&"/a b;c.mp4".to_owned()));
        let f: Vec<String> = argumentos_final(false, true)
            .iter()
            .map(|s| s.to_string_lossy().into_owned())
            .collect();
        assert!(
            f.windows(2)
                .any(|w| w[0] == "-protocol_whitelist" && w[1] == "file")
        );
        assert!(f.contains(&"concat".to_owned()) && f.contains(&"-nostdin".to_owned()));
    }
}
