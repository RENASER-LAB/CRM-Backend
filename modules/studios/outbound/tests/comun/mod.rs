//! Lo que comparten las pruebas de integración de Studios: la base migrada, empresas, marcas, materiales y producciones de
//! ejemplo. Necesita `TEST_DATABASE_URL` (crm_app) y `TEST_DATABASE_URL_MIGRACIONES` (dueño de las tablas); sin ellas se salta,
//! salvo con `EXIGIR_BD=1`, que la hace fallar. Base: `scripts/bd-prueba.sh`.
#![allow(clippy::unwrap_used, dead_code)]

use kernel::{EmpresaId, MarcaId};
use plataforma::bd::{self, transaccion_de};
use sqlx::PgPool;
use studios_application::ports::outbound::{
    ActorAuditoria, DatosAuditoria, EscribirProducciones, Materiales,
};
use studios_domain::{
    DatosMaterial, DatosProduccion, Formato, Material, Modo, Produccion, RutaRelativa,
};
use studios_outbound::{EscrituraProduccionesPg, MaterialesPg};
use time::OffsetDateTime;
use uuid::Uuid;

/// La persona de prueba que pide y registra (sin llave foránea: usuarios es de otro módulo).
pub const PERSONA: Uuid = Uuid::from_u128(0xA0_41_01);

/// El pool de `crm_app` con empresas y studios ya migrados; `None` si no hay base y no se exige.
pub async fn pool_migrado() -> Option<PgPool> {
    let (Ok(url), Ok(url_dueno)) = (
        std::env::var("TEST_DATABASE_URL"),
        std::env::var("TEST_DATABASE_URL_MIGRACIONES"),
    ) else {
        assert!(
            std::env::var("EXIGIR_BD").is_err(),
            "faltan las URL de la base de prueba y EXIGIR_BD=1 las exige"
        );
        eprintln!("sin TEST_DATABASE_URL y TEST_DATABASE_URL_MIGRACIONES: se salta la prueba de integración");
        return None;
    };
    let dueno = bd::conectar_para_migrar(&url_dueno).await.unwrap();
    bd::migrar(&dueno, empresas_outbound::migraciones(), empresas_outbound::ESQUEMA).await.unwrap();
    bd::migrar(&dueno, studios_outbound::migraciones(), studios_outbound::ESQUEMA).await.unwrap();
    dueno.close().await;
    Some(bd::conectar(&url, 8).await.unwrap())
}

/// Crea una empresa (crm_app puede insertar) y devuelve su id.
pub async fn empresa(pool: &PgPool) -> EmpresaId {
    let slug = format!("stu-{}", &Uuid::new_v4().simple().to_string()[..12]);
    let id: Uuid = sqlx::query_scalar("INSERT INTO empresas.empresas (nombre, slug) VALUES ('Prueba', $1) RETURNING id")
        .bind(slug)
        .fetch_one(pool)
        .await
        .unwrap();
    EmpresaId::desde(id)
}

/// Crea una marca en la empresa, dentro de su transacción.
pub async fn marca(pool: &PgPool, empresa: EmpresaId) -> MarcaId {
    let mut tx = transaccion_de(pool, empresa).await.unwrap();
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO empresas.marcas (empresa_id, nombre, nombre_corto, color) VALUES ($1, $2, 'ER', '#0035a6') RETURNING id",
    )
    .bind(empresa.valor())
    .bind(format!("Escuela {}", Uuid::new_v4().simple()))
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    MarcaId::desde(id)
}

/// La auditoría de una persona del equipo.
pub fn auditoria() -> DatosAuditoria {
    DatosAuditoria { actor: ActorAuditoria::Equipo, usuario: Some(PERSONA), accion: "prueba" }
}

/// Registra un material de la marca con una huella y una ruta únicas, con permiso de uso vigente.
pub async fn material(pool: &PgPool, empresa: EmpresaId, marca: MarcaId) -> Uuid {
    let n = Uuid::new_v4().simple().to_string();
    let m = Material::nuevo(DatosMaterial {
        id: Uuid::now_v7(),
        empresa,
        marca,
        ruta: RutaRelativa::nueva(&format!("videos/{n}.mp4")).unwrap(),
        huella: format!("{n}{n}"),
        duracion_ms: 30_000,
        con_permiso_uso: true,
        permiso_vence_en: None,
        registrado_por: PERSONA,
    })
    .unwrap();
    MaterialesPg::nuevo(pool.clone()).registrar(&m, &auditoria()).await.unwrap();
    m.id()
}

/// Una producción pendiente nueva con su clave y sus materiales (todavía no guardada).
pub fn produccion(empresa: EmpresaId, marca: MarcaId, clave: &str, materiales: Vec<Uuid>) -> Produccion {
    Produccion::nueva(DatosProduccion {
        id: Uuid::now_v7(),
        empresa,
        marca,
        solicitante: PERSONA,
        modo: Modo::Reels,
        formato: Formato::Vertical,
        orden: "Un reel de 30 segundos".into(),
        duracion_ms: 30_000,
        presupuesto_tokens: None,
        clave: clave.into(),
        materiales,
        ahora: OffsetDateTime::now_utc(),
    })
    .unwrap()
}

/// Crea y guarda una producción con un material nuevo de la marca; devuelve su id.
pub async fn guardada(pool: &PgPool, empresa: EmpresaId, marca: MarcaId) -> Uuid {
    let mat = material(pool, empresa, marca).await;
    let p = produccion(empresa, marca, &Uuid::new_v4().to_string(), vec![mat]);
    EscrituraProduccionesPg::nuevo(pool.clone()).crear(&p, &auditoria()).await.unwrap().id

// ---- Ayudas de las pruebas de T2 ----
// Ayudas de las pruebas de T2: carpetas temporales y comprobación de FFmpeg (sin FFmpeg las pruebas fallan, no se saltan).
#![allow(dead_code)]

use std::path::{Path, PathBuf};
use std::process::Command;

/// Una carpeta temporal que se borra al terminar la prueba.
pub struct Carpeta(pub PathBuf);

impl Carpeta {
    /// Crea una carpeta nueva bajo el directorio temporal del sistema.
    pub fn nueva() -> Self {
        let ruta = std::env::temp_dir().join(format!("studios-t2-{}", Uuid::now_v7()));
        std::fs::create_dir_all(&ruta).unwrap();
        Self(ruta)
    }

    /// Una ruta dentro de la carpeta.
    pub fn ruta(&self, nombre: &str) -> PathBuf {
        self.0.join(nombre)
    }
}

impl Drop for Carpeta {
    /// Borra la carpeta con todo lo que tenga.
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Falla con un mensaje claro si falta FFmpeg 8, ffprobe, libx264 o libass: sin ellos estas pruebas no pueden decir nada.
pub fn exigir_ffmpeg() {
    let ok = |programa: &str, args: &[&str]| {
        Command::new(programa)
            .args(args)
            .output()
            .is_ok_and(|o| o.status.success())
    };
    assert!(
        ok("ffmpeg", &["-version"]) && ok("ffprobe", &["-version"]),
        "FALTA FFmpeg: instala ffmpeg y ffprobe (versión 8 o la que fije el CI) para correr las pruebas de montaje de Studios"
    );
    let filtros = Command::new("ffmpeg")
        .args(["-hide_banner", "-filters"])
        .output()
        .unwrap();
    let codecs = Command::new("ffmpeg")
        .args(["-hide_banner", "-encoders"])
        .output()
        .unwrap();
    let (filtros, codecs) = (
        String::from_utf8_lossy(&filtros.stdout),
        String::from_utf8_lossy(&codecs.stdout),
    );
    assert!(
        filtros.contains(" subtitles "),
        "FALTA libass en FFmpeg: el filtro `subtitles` es obligatorio"
    );
    assert!(
        filtros.contains(" loudnorm "),
        "FALTA el filtro `loudnorm` en FFmpeg"
    );
    assert!(
        codecs.contains("libx264"),
        "FALTA libx264 en FFmpeg: el montaje codifica H.264"
    );
}

/// Genera un video de prueba con `lavfi` (patrón de barras y, si se pide, un tono): MP4 H.264 con AAC.
pub fn generar_video(ruta: &Path, segundos: u32, ancho: u32, alto: u32, con_audio: bool) {
    let video = format!("testsrc2=size={ancho}x{alto}:rate=30:duration={segundos}");
    let audio = format!("sine=frequency=440:sample_rate=48000:duration={segundos}");
    let mut args = vec!["-v", "error", "-y", "-f", "lavfi", "-i", &video];
    if con_audio {
        args.extend(["-f", "lavfi", "-i", &audio, "-c:a", "aac"]);
    }
    args.extend(["-c:v", "libx264", "-pix_fmt", "yuv420p"]);
    let r = Command::new("ffmpeg").args(&args).arg(ruta).output().unwrap();
    assert!(r.status.success(), "no se pudo generar el video de prueba");
}

/// Lo que ffprobe dice de un archivo, como JSON.
pub fn sondear(ruta: &Path) -> serde_json::Value {
    let r = Command::new("ffprobe")
        .args([
            "-v",
            "error",
            "-show_entries",
            "stream=codec_type,codec_name,width,height,avg_frame_rate,sample_rate:format=duration",
            "-of",
            "json",
        ])
        .arg(ruta)
        .output()
        .unwrap();
    serde_json::from_slice(&r.stdout).unwrap()
}

/// El primer flujo de ese tipo (`video` o `audio`) de la respuesta de [`sondear`].
pub fn flujo(sonda: &serde_json::Value, tipo: &str) -> Option<serde_json::Value> {
    sonda["streams"]
        .as_array()?
        .iter()
        .find(|f| f["codec_type"] == tipo)
        .cloned()
}

/// Si la variable `STUDIOS_T2_SALIDAS` apunta a una carpeta, copia allí el MP4 para mirarlo a mano (un fotograma, por ejemplo).
pub fn guardar_copia(video: &Path, nombre: &str) {
    if let Ok(carpeta) = std::env::var("STUDIOS_T2_SALIDAS") {
        std::fs::create_dir_all(&carpeta).unwrap();
        std::fs::copy(video, Path::new(&carpeta).join(nombre)).unwrap();
    }
