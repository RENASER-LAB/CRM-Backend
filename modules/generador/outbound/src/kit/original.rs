//! Ejemplo autorizado de 033. El contenido histórico solo entra en las pruebas, nunca en una campaña nueva.
use super::*;
use std::{fs, path::Path};

/// Une la información de la campaña, las preguntas y la redacción del ejemplo. Usa el mismo contexto que el kit.
pub(super) fn ejemplo() -> Value {
    let mut c: Value = serde_json::from_str(include_str!(
        "../../../../../specs/033-revision-local/paridad/campana.json"
    ))
    .unwrap();
    let paginas: Value = serde_json::from_str(include_str!(
        "../../../../../specs/033-revision-local/secundarias.json"
    ))
    .unwrap();
    let portada: Value = serde_json::from_str(include_str!(
        "../../../../../specs/033-revision-local/portada.json"
    ))
    .unwrap();
    c.as_object_mut()
        .unwrap()
        .extend(paginas.as_object().unwrap().clone());
    c["original"]
        .as_object_mut()
        .unwrap()
        .extend(portada.as_object().unwrap().clone());
    c["original"]["anio"] = 2026.into();
    c
}

// Seguridad: cada alternativa de la foto se comprueba antes de construir el srcset.
#[test]
fn rechaza_recursos_externos_en_variantes() {
    let mut c = ejemplo();
    for ruta in ["../otra.webp", "https://imagen.test/a", "a.webp, b.webp"] {
        c["fotos"][0]["variantes"][0]["src"] = ruta.into();
        assert!(renderizar(&c, &BTreeMap::new()).is_err());
    }
    let mut c = ejemplo();
    c["redes"] = json!([{"nombre":"Red", "url":"javascript:alert(1)"}]);
    assert!(renderizar(&c, &BTreeMap::new()).is_err());
}

/// Guarda el sitio con el mismo formato de sondeo que 036 y verifica cada recurso fotográfico con su huella.
fn exportar(c: &Value, nombre: &str, directorio: &Path) -> Result<(), Box<dyn std::error::Error>> {
    let mut sitio = renderizar(c, &BTreeMap::new())?;
    let ruta = directorio.join(nombre);
    for entrada in fs::read_dir(directorio.join("aprobado/ejemplo/_astro"))? {
        let archivo = entrada?.path();
        if archivo.extension().is_some_and(|e| e == "webp") {
            let nombre = archivo
                .file_name()
                .ok_or("Foto sin nombre")?
                .to_str()
                .ok_or("Nombre de archivo inválido")?;
            activos::agregar(&mut sitio, &format!("medios/{nombre}"), fs::read(archivo)?);
        }
    }
    let mut revision = generador_domain::revision::Revision::default();
    crate::revision::html::revisar(c, &sitio, &mut revision);
    assert_eq!(revision.bloqueo(), None);
    guardar(sitio, &ruta)
}

/// Cada paquete se escribe dentro del laboratorio de comparación.
fn guardar(sitio: BTreeMap<String, Vec<u8>>, ruta: &Path) -> Result<(), Box<dyn std::error::Error>> {
    for (nombre, bytes) in &sitio {
        let archivo = ruta.join(nombre);
        fs::create_dir_all(archivo.parent().ok_or("Directorio de prueba")?)?;
        fs::write(archivo, bytes)?;
    }
    Ok(())
}

// Aceptación: 033-R11. Se genera en dos fechas para el reloj controlado de 036 y para Maestro web sin alterar su reloj.
#[test]
fn ejemplo_para_navegador() -> Result<(), Box<dyn std::error::Error>> {
    let mut c = ejemplo();
    let sitio = renderizar(&c, &Default::default())?;
    assert_eq!(sitio.keys().filter(|r| r.ends_with(".html")).count(), 4);
    let Some(dir) = std::env::var_os("B4_REFERENCIA") else {
        return Ok(());
    };
    let ruta = Path::new(&dir);
    exportar(&c, "rust", ruta)?;
    opcionales(ruta)?;
    for clave in ["inicia_en", "termina_en", "hora_registro"] {
        c["sesiones"][0][clave] = c["sesiones"][0][clave]
            .as_str()
            .unwrap()
            .replace("2026-", "2037-")
            .into();
    }
    exportar(&c, "maestro", ruta)
}

/// Los controles opcionales no cambian la portada histórica. Se montan con las macros efectivas del kit.
fn opcionales(dir: &Path) -> Result<(), Box<dyn std::error::Error>> {
    let mut c = ejemplo();
    let mut sitio = BTreeMap::new();
    let poster = fs::read(dir.join("opcionales/ejemplo/_astro/video-poster.CYO-7yKd_1FMJkH.webp"))?;
    let foto = activos::agregar(&mut sitio, "medios/poster.webp", poster);
    let video = fs::read(dir.join("sitio/src/eventos/ejemplo/medios/ensayo.mp4"))?;
    let pelicula = activos::agregar(&mut sitio, "medios/ensayo.mp4", video);
    c["videos"] = json!([{"titulo":"Video de ensayo","src":pelicula,"poster":foto}]);
    c["sesiones"].as_array_mut().unwrap().push(
        json!({"id":"aqp2","lugar":"Teatro Fénix","ciudad":"Arequipa","inicia_en":"2026-11-15T23:00:00Z"}),
    );
    c["original"]["cuestionario"]["base"] = true.into();
    c["link_pago"] = "https://pago.example/ensayo".into();
    c["cifras"] =
        json!([{"valor":"2","etiqueta":"Sesiones","aprobada":true},{"valor":"Oculta","aprobada":false}]);
    c["testimonios"] = json!([{"nombre":"Participante de prueba","texto":"Testimonio de ensayo.","tiene_permiso":true},{"nombre":"Oculta","tiene_permiso":false}]);
    let mut datos = datos_publicos(&c, &Default::default())?;
    datos["c"]["base"] = "./".into();
    datos["pagina"] = "landing".into();
    let mut entorno = Environment::new();
    entorno.set_auto_escape_callback(|_| AutoEscape::Html);
    let plantilla=PAGINA.replace("{{ PortadaOriginal() }}",
        "<main>{{ CabeceraOriginal(c.original.cuestionario, c.sesiones[0]) }}{{ Sesiones() }}{{ Cifras() }}{{ Testimonios() }}{{ Pago() }}{{ VideoLigero() }}</main>");
    entorno.add_template("muestra.html", &plantilla)?;
    activos::incorporar(
        &mut sitio,
        &mut datos,
        activos::estilos_del_sitio(None, false, true),
    );
    let html = entorno.get_template("muestra.html")?.render(Serde(&datos))?;
    assert!(!html.contains("Oculta"));
    sitio.insert("index.html".into(), html.into_bytes());
    guardar(sitio, &dir.join("opcionales-rust"))
}
