//! Arma la orden de FFmpeg para montar el plan: un solo comando con un grafo de filtros. Cada corte es una entrada con su
//! tramo exacto (`-ss` y `-t`), se encuadra al formato, se une, se nivela el audio y se queman los subtítulos. Todo son
//! argumentos sueltos que arma el servidor; ningún texto del usuario llega a este grafo (los subtítulos van en un archivo).

use super::proceso::arg;
use super::sonda::entrada_segura;
use std::collections::HashSet;
use std::ffi::OsString;
use std::path::PathBuf;
use studios_domain::{Corte, Formato};
use uuid::Uuid;

/// Cuadros por segundo del video final.
pub(crate) const CUADROS_POR_SEGUNDO: u32 = 30;
/// Frecuencia del audio final.
const FRECUENCIA_AUDIO: u32 = 48_000;
/// Nombre del archivo de subtítulos dentro de la carpeta de trabajo (el proceso corre allí: la ruta no lleva caracteres especiales).
pub(crate) const ARCHIVO_SUBTITULOS: &str = "subtitulos.ass";
/// Nombre del MP4 parcial dentro de la carpeta de trabajo.
pub(crate) const ARCHIVO_PARCIAL: &str = "salida.mp4";

/// Un corte listo para FFmpeg: dónde está su material y si ese material trae audio.
pub(crate) struct CorteListo<'a> {
    pub corte: &'a Corte,
    pub ruta: PathBuf,
    pub con_audio: bool,
}

/// Milisegundos como segundos con tres decimales (`1500` → `"1.500"`), la forma exacta que FFmpeg lee.
pub(crate) fn segundos(ms: u32) -> String {
    format!("{}.{:03}", ms / 1000, ms % 1000)
}

/// El tramo de video de un corte: encuadre con relleno y recorte centrado a las medidas del formato, 30 cuadros por segundo.
fn filtro_video(i: usize, ancho: u32, alto: u32) -> String {
    format!(
        "[{i}:v:0]fps={CUADROS_POR_SEGUNDO},scale={ancho}:{alto}:force_original_aspect_ratio=increase,crop={ancho}:{alto},\
         setsar=1,format=yuv420p,setpts=PTS-STARTPTS[v{i}]"
    )
}

/// El tramo de audio de un corte: el del material en estéreo a 48 kHz y con la duración exacta, o silencio si el material no
/// tiene audio.
fn filtro_audio(i: usize, listo: &CorteListo<'_>, duracion: &str) -> String {
    if listo.con_audio {
        format!(
            "[{i}:a:0]aresample={FRECUENCIA_AUDIO},aformat=sample_fmts=fltp:channel_layouts=stereo,asetpts=PTS-STARTPTS,\
             apad=whole_dur={duracion},atrim=duration={duracion}[a{i}]"
        )
    } else {
        format!("anullsrc=r={FRECUENCIA_AUDIO}:cl=stereo:d={duracion}[a{i}]")
    }
}

/// El grafo de filtros completo: tramos, unión, nivelación de sonoridad (loudnorm, -16 LUFS) y subtítulos. Termina en las
/// salidas `[vout]` y `[aout]`.
pub(crate) fn grafo(cortes: &[CorteListo<'_>], formato: Formato, con_subtitulos: bool) -> String {
    let (ancho, alto) = formato.medidas();
    let mut partes = Vec::new();
    let mut unidos = String::new();
    for (i, listo) in cortes.iter().enumerate() {
        let duracion = segundos(listo.corte.fin_ms.saturating_sub(listo.corte.inicio_ms));
        partes.push(filtro_video(i, ancho, alto));
        partes.push(filtro_audio(i, listo, &duracion));
        unidos.push_str(&format!("[v{i}][a{i}]"));
    }
    partes.push(format!(
        "{unidos}concat=n={}:v=1:a=1[vunido][aunido]",
        cortes.len()
    ));
    partes.push(format!(
        "[aunido]loudnorm=I=-16:TP=-1.5:LRA=11,aresample={FRECUENCIA_AUDIO},aformat=channel_layouts=stereo[aout]"
    ));
    partes.push(if con_subtitulos {
        format!("[vunido]subtitles=filename={ARCHIVO_SUBTITULOS}[vout]")
    } else {
        "[vunido]null[vout]".to_owned()
    });
    partes.join(";")
}

/// Todos los argumentos de FFmpeg para montar: una entrada por corte, el grafo y la codificación H.264 + AAC en MP4.
/// El resultado va a [`ARCHIVO_PARCIAL`], en la carpeta donde corre el proceso.
pub(crate) fn argumentos(cortes: &[CorteListo<'_>], formato: Formato, con_subtitulos: bool) -> Vec<OsString> {
    let mut args = ["-nostdin", "-hide_banner", "-nostats", "-v", "error", "-y"]
        .map(arg)
        .to_vec();
    for listo in cortes {
        args.extend([
            arg("-ss"),
            arg(segundos(listo.corte.inicio_ms)),
            arg("-t"),
            arg(segundos(listo.corte.fin_ms.saturating_sub(listo.corte.inicio_ms))),
        ]);
        args.extend(entrada_segura(&listo.ruta));
    }
    args.extend([
        arg("-filter_complex"),
        arg(grafo(cortes, formato, con_subtitulos)),
    ]);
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

    /// Un corte de prueba de 1,5 a 3 s.
    fn corte() -> Corte {
        Corte {
            material: Uuid::from_u128(1),
            inicio_ms: 1500,
            fin_ms: 3000,
            es_gancho: true,
        }
    }

    /// Los milisegundos pasan a segundos exactos.
    #[test]
    fn segundos_exactos() {
        assert_eq!(segundos(1500), "1.500");
        assert_eq!(segundos(5), "0.005");
        assert_eq!(segundos(61_040), "61.040");
    }

    /// Un material sin audio recibe silencio de la duración del corte; con audio, se usa su pista.
    #[test]
    fn silencio_si_no_hay_audio() {
        let c = corte();
        let sin = CorteListo {
            corte: &c,
            ruta: "/a.mp4".into(),
            con_audio: false,
        };
        let con = CorteListo {
            corte: &c,
            ruta: "/a.mp4".into(),
            con_audio: true,
        };
        assert!(grafo(&[sin], Formato::Vertical, false).contains("anullsrc=r=48000:cl=stereo:d=1.500[a0]"));
        assert!(grafo(&[con], Formato::Vertical, true).contains("[0:a:0]aresample=48000"));
    }

    /// El grafo encuadra a las medidas del formato y termina en subtítulos si se piden.
    #[test]
    fn grafo_con_medidas_y_subtitulos() {
        let c = corte();
        let l = CorteListo {
            corte: &c,
            ruta: "/a.mp4".into(),
            con_audio: true,
        };
        let g = grafo(&[l], Formato::Vertical, true);
        assert!(g.contains("scale=1080:1920:force_original_aspect_ratio=increase,crop=1080:1920"));
        assert!(g.contains("loudnorm") && g.contains("subtitles=filename=subtitulos.ass[vout]"));
    }

    // Seguridad: cada entrada lleva su lista blanca y nada pasa por una línea de shell.
    #[test]
    fn entradas_con_lista_blanca() {
        let c = corte();
        let l = CorteListo {
            corte: &c,
            ruta: "/a b;c.mp4".into(),
            con_audio: true,
        };
        let a: Vec<String> = argumentos(&[l], Formato::Cuadrado, false)
            .iter()
            .map(|s| s.to_string_lossy().into_owned())
            .collect();
        assert!(
            a.windows(2)
                .any(|w| w[0] == "-protocol_whitelist" && w[1] == "file")
        );
        assert!(a.contains(&"-nostdin".to_owned()) && a.contains(&"/a b;c.mp4".to_owned()));
    }
}
