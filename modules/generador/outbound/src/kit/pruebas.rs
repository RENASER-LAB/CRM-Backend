use super::*;
use sha2::Digest;

/// Prepara el mínimo público con el contacto y un consentimiento de ensayo.
fn ejemplo() -> Value {
    json!({"codigo":"ejemplo","base":"/l/ejemplo/","titular":"Alquimia para Crear Riqueza",
        "registro":"cuestionario","consentimiento":{"texto":"Acepto el aviso","version":"v1"},
        "preguntas":[{"id":"1","paso":1,"tipo":"nombre","etiqueta":"Tu nombre"},
            {"id":"2","paso":1,"tipo":"whatsapp","etiqueta":"Tu WhatsApp"}],
        "sesiones":[], "ponentes":[]})
}

// Aceptación: 031-R5. El registro conserva la casilla en el primer paso en ambas modalidades.
#[test]
fn la_casilla_de_contacto_esta_desmarcada() -> Result<(), String> {
    let mut c = ejemplo();
    for (modo, ruta) in [
        ("cuestionario", "registro/index.html"),
        ("formulario", "index.html"),
    ] {
        c["registro"] = modo.into();
        let sitio = renderizar(&c, &BTreeMap::new())?;
        let html = String::from_utf8_lossy(&sitio[ruta]);
        let (_, paso) = html
            .split_once("data-rn-paso=\"0\"")
            .ok_or("Falta el primer paso.")?;
        assert!(paso.contains("name=\"acepta_privacidad\" required"));
        assert!(!paso.contains("checked>"));
        assert!(paso.contains("Acepto el aviso"));
        assert!(sitio.contains_key("gracias/index.html"));
        assert_eq!(sitio.contains_key("registro/index.html"), modo == "cuestionario");
    }
    Ok(())
}

// Aceptación: 031-R2. El primero ocupa el cartel y el resto conserva el orden de la campaña.
#[test]
fn ponentes_y_entrada_unica() -> Result<(), String> {
    let mut c = ejemplo();
    c["ponentes"] = json!([{"id":"a","nombre":"Lucía","fotos":[{"src":"foto.webp","alt":"Lucía"}]},
        {"id":"b","nombre":"Benito","fotos":[]}]);
    c["link_pago"] = "https://pago.example/entrada".into();
    let archivos = BTreeMap::from([
        (
            "landing/index.html".into(),
            "{{ BotonRegistro() }}{{ Sesiones() }}{{ Ponente() }}{{ Registro() }}".into(),
        ),
        ("tema.css".into(), ":root { --rn-acento: #fad85d; }".into()),
    ]);
    let sitio = renderizar(&c, &archivos)?;
    let html = String::from_utf8_lossy(&sitio["index.html"]);
    assert!(html.contains("Con Lucía"));
    assert!(html.find("Lucía").ok_or("Falta Lucía")? < html.find("Benito").ok_or("Falta Benito")?);
    assert_eq!(html.matches("data-kit=\"plan\"").count(), 1);
    assert!(!html.contains("pago.example"));
    assert!(String::from_utf8_lossy(&sitio["gracias/index.html"]).contains("pago.example"));
    let css = sitio
        .iter()
        .find(|(p, _)| p.ends_with("/estilos.css"))
        .ok_or("Falta el tema")?
        .1;
    assert!(String::from_utf8_lossy(css).contains("--rn-acento: #fad85d"));
    assert!(sitio.values().all(|p| p.len() < 500_000));
    Ok(())
}

// Seguridad: la propuesta no puede incluir HTML, un programa, una expresión o borrar el consentimiento.
#[test]
fn rechaza_plantillas_y_estilos_ajenos() {
    for (ruta, valor) in [
        ("landing/index.html", "{{ Registro() }}"),
        (
            "landing/index.html",
            "{{ Registro() }}{{ BotonRegistro() }}<script>",
        ),
        ("landing/index.html", "{{ c.consentimiento }}"),
        (
            "landing/index.html",
            "{{ Registro() }}{{ BotonRegistro() }}{{ Registro() }}",
        ),
        (
            "tema.css",
            ":root { --rn-acento: #ffffff; } .rn-casilla { display:none }",
        ),
        ("tema.css", ":root { --rn-acento: #000000; }"),
        ("tema.css", ":root { --rn-acento: url('https://example.test') }"),
    ] {
        let archivos = BTreeMap::from([(ruta.to_owned(), valor.to_owned())]);
        assert!(renderizar(&ejemplo(), &archivos).is_err());
    }
}

// Seguridad: los datos se escapan y ni la base ni las fotos apuntan fuera del paquete.
#[test]
fn aisla_recursos_y_escapa_campos() -> Result<(), String> {
    let mut c = ejemplo();
    c["descripcion"] = "<script>alert(1)</script>".into();
    let sitio = renderizar(&c, &BTreeMap::new())?;
    assert!(!String::from_utf8_lossy(&sitio["index.html"]).contains("<script>alert"));
    for ruta in ["../otra", "/l/otra/foto.jpg", "//otra.test", "data:,", "%2e%2e"] {
        c["fotos"] = json!([{"src":ruta,"alt":"Foto"}]);
        assert!(renderizar(&c, &BTreeMap::new()).is_err());
    }
    c["fotos"] = json!([]);
    c["link_pago"] = "javascript:alert(1)".into();
    assert!(renderizar(&c, &BTreeMap::new()).is_err());
    c["link_pago"] = Value::Null;
    c["base"] = "//otro.test/".into();
    assert!(renderizar(&c, &BTreeMap::new()).is_err());
    Ok(())
}

// Aceptación: 031-R5. La casilla y el campo de contacto pertenecen al paso inicial y no se repiten.
#[test]
fn el_paso_inicial_contiene_el_consentimiento_y_el_contacto() -> Result<(), String> {
    let mut c = ejemplo();
    c["preguntas"]
        .as_array_mut()
        .ok_or("Faltan preguntas")?
        .push(json!({"id":"3","paso":2,"etiqueta":"Correo","tipo":"email"}));
    let sitio = renderizar(&c, &BTreeMap::new())?;
    let html = String::from_utf8_lossy(&sitio["registro/index.html"]);
    let (inicio, resto) = html
        .split_once("data-rn-paso=\"1\"")
        .ok_or("Falta el segundo paso")?;
    assert!(inicio.contains("data-version=\"v1\""));
    assert!(inicio.contains("name=\"acepta_privacidad\" required"));
    assert!(inicio.contains("data-tipo=\"whatsapp\""));
    assert!(inicio.contains("data-tipo=\"nombre\""));
    assert!(!resto.contains("name=\"acepta_privacidad\""));
    assert!(resto.contains("data-tipo=\"email\""));
    c["preguntas"][1]["paso"] = 2.into();
    assert!(renderizar(&c, &BTreeMap::new()).is_err());
    Ok(())
}

// Aceptación: 031-R3. La vista previa sin scripts y la portada comparten la fecha peruana del boleto.
#[test]
fn las_fechas_del_boleto_se_muestran_en_lima() -> Result<(), String> {
    let mut c = ejemplo();
    c["sesiones"] = json!([{"id":"s","inicia_en":"2026-11-15T00:00:00Z","termina_en":"2026-11-15T03:00:00Z","lugar":"Teatro"}]);
    let sitio = renderizar(&c, &BTreeMap::new())?;
    let html = String::from_utf8_lossy(&sitio["index.html"]);
    assert!(html.contains("sábado 14 de noviembre"));
    assert!(html.contains("7:00\u{a0}p.\u{a0}m."));
    assert!(html.contains("data-kit-dato=\"lugar\">Teatro"));
    c["sesiones"][0]["inicia_en"] = "2026-11-14 19:00".into();
    assert!(renderizar(&c, &BTreeMap::new()).is_err());
    Ok(())
}

// Aceptación: 031-R3. Una ilustración del kit no suplanta la foto de una persona.
#[test]
fn energia_sin_fotos_usa_el_horizonte_solo_en_portada() -> Result<(), String> {
    let mut c = ejemplo();
    c["estilos"] = json!(["energia"]);
    c["precio"] = json!("PEN 50.00");
    c["marca"] = json!("Escuela Local");
    let sitio = renderizar(&c, &BTreeMap::new())?;
    let portada = String::from_utf8_lossy(&sitio["index.html"]);
    assert!(portada.contains("PEN 50.00") && portada.contains("Escuela Local"));
    let svg = "<svg class=\"portada__foto rn-horizonte\"";
    assert!(String::from_utf8_lossy(&sitio["index.html"]).contains(svg));
    assert!(!String::from_utf8_lossy(&sitio["registro/index.html"]).contains(svg));
    assert!(!String::from_utf8_lossy(&renderizar(&ejemplo(), &BTreeMap::new())?["index.html"]).contains(svg));
    Ok(())
}

/// El cartel y el video usan la misma ruta interna tanto en la versión aprobada como en el ensayo con marca.
#[test]
fn solo_videos_con_poster_local() -> Result<(), String> {
    // Aceptación: 033-R12
    // Seguridad: ni una dirección externa ni un salto de directorio pueden recibir la marca de prueba.
    let mut c = ejemplo();
    c["videos"] = json!([{"src":"medios/video-1.mp4","poster":"medios/video-1-poster.jpg"}]);
    let sitio = renderizar(&c, &BTreeMap::new())?;
    let html = String::from_utf8_lossy(&sitio["index.html"]);
    let doc = scraper::Html::parse_document(&html);
    let selector = scraper::Selector::parse("video").map_err(|_| "Selector de video")?;
    let video = doc.select(&selector).next().ok_or("Falta el video")?;
    assert_eq!(video.attr("src"), Some("./medios/video-1.mp4"));
    assert_eq!(video.attr("poster"), Some("./medios/video-1-poster.jpg"));
    c["videos"][0]["poster"] = json!("https://ejemplo.test/foto.jpg");
    assert!(renderizar(&c, &BTreeMap::new()).is_err());
    c["videos"][0]["poster"] = json!("../otro.jpg");
    assert!(renderizar(&c, &BTreeMap::new()).is_err());
    Ok(())
}

/// Las diapositivas siguen disponibles sin scripts y React solo ocupa el espacio de los controles.
#[test]
fn carrusel_del_kit_sin_codigo_de_campana() -> Result<(), String> {
    // Aceptación: 038-S1 038-S2 038-S4
    // Seguridad: ningún texto del evento se convierte en un programa ni en una utilidad compilada.
    let mut c = ejemplo();
    c["ponentes"] = json!([{"nombre":"Ada","texto":"<script>texto_solo_de_prueba()</script>"},
        {"nombre":"Luz","texto":"Exposición"}]);
    let sitio = renderizar(&c, &BTreeMap::new())?;
    let html = String::from_utf8_lossy(&sitio["index.html"]);
    assert!(html.contains("Ada") && html.contains("Luz") && html.contains("Exposición"));
    assert!(html.contains("data-rn-controles") && html.contains("data-rn-carrusel"));
    assert!(html.contains("tabindex=\"0\"") && html.contains("aria-label=\"2 de 2\""));
    assert!(!html.contains("<script>texto_solo_de_prueba"));
    let (_, control) = sitio
        .iter()
        .find(|(p, _)| p.ends_with("/sitio/carrusel.js"))
        .ok_or("Falta React")?;
    let js = std::str::from_utf8(control).map_err(|_| "JavaScript ilegible")?;
    assert!(js.contains("data-rn-react") && js.contains("prefers-reduced-motion"));
    for tecla in ["ArrowLeft", "ArrowRight", "Home", "End"] {
        assert!(js.contains(tecla));
    }
    let css = activos::estilos(None, false);
    assert!(css.contains("prefers-reduced-motion: reduce"));
    assert!(css.contains("scroll-snap-type: x mandatory"));
    assert!(!css.contains("url(\"https://") && !css.contains("@import "));
    assert!(!js.contains("texto_solo_de_prueba") && !activos::UTILIDADES.contains("texto_solo_de_prueba"));
    assert!(activos::UTILIDADES.contains(".snap-start"));
    assert!(sitio.values().all(|b| b.len() < 500 * 1024));
    assert!(js.len() + MOTOR.len() <= 250 * 1024);
    Ok(())
}

/// La base del documento conserva el registro y los activos tanto en la raíz como bajo una ruta anidada.
#[test]
fn sitio_completo_con_rutas_y_huellas() -> Result<(), String> {
    // Aceptación: 038-S3
    // Seguridad: alterar un programa o apuntar a fuentes privadas bloquea la entrega.
    let c = ejemplo();
    let mut sitio = renderizar(&c, &BTreeMap::new())?;
    let previa = vistas(&c, &BTreeMap::new())?;
    let evaluar = |archivos: &BTreeMap<String, Vec<u8>>| {
        let mut revision = generador_domain::revision::Revision::default();
        crate::revision::html::revisar(&c, archivos, &mut revision);
        revision.bloqueo()
    };
    assert_eq!(evaluar(&sitio), None);
    for (ruta, bytes) in &sitio {
        if ruta.ends_with(".html") {
            let texto = String::from_utf8_lossy(bytes);
            let doc = scraper::Html::parse_document(&texto);
            let base = if ruta == "index.html" { "./" } else { "../" };
            assert_eq!(doc.root_element().attr("data-base"), Some(base));
            assert!(!texto.contains("data:font/") && !texto.contains("_fuentes/"));
            for elemento in doc.select(
                &scraper::Selector::parse("script,link[rel=stylesheet]").map_err(|_| "Selector inválido")?,
            ) {
                let archivo = elemento
                    .attr("src")
                    .or_else(|| elemento.attr("href"))
                    .and_then(|s| s.strip_prefix(base))
                    .ok_or("Recurso externo")?;
                assert!(archivo.starts_with("v/") && sitio.contains_key(archivo));
                assert!(elemento.inner_html().is_empty());
            }
            if ruta == "registro/index.html" {
                let selector =
                    scraper::Selector::parse("form").map_err(|_| "Selector de formulario inválido")?;
                assert_eq!(
                    doc.select(&selector).next().and_then(|e| e.attr("action")),
                    Some("../registro")
                );
            }
        } else {
            let huella = hex::encode(sha2::Sha256::digest(bytes));
            assert!(ruta.starts_with(&format!("v/{huella}/sitio/")));
            if ruta.ends_with(".woff2") {
                let css = sitio
                    .iter()
                    .find(|(r, _)| r.ends_with("/estilos.css"))
                    .ok_or("Falta CSS")?
                    .1;
                assert!(String::from_utf8_lossy(css).contains(&format!("../../{}", &ruta[2..])));
            }
        }
    }
    for bytes in previa.values() {
        let texto = String::from_utf8_lossy(bytes);
        assert!(texto.contains("<style>") && texto.contains("data:font/woff2;"));
        assert!(!texto.contains("<script") && !texto.contains("rel=\"stylesheet\""));
    }
    let motor = sitio
        .keys()
        .find(|r| r.ends_with("/motor.js"))
        .cloned()
        .ok_or("Falta motor")?;
    let original = sitio
        .insert(motor.clone(), b"alert(1)".to_vec())
        .ok_or("No hay recurso")?;
    assert!(evaluar(&sitio).is_some());
    let mut falsa = sitio.clone();
    let ajeno = activos::agregar(&mut falsa, "sitio/motor.js", b"alert(1)".to_vec());
    let cambiar = |ruta: &str| ruta.split('/').nth(1).unwrap_or_default().to_owned();
    for (ruta, pagina) in &mut falsa {
        if ruta.ends_with(".html") {
            *pagina = String::from_utf8_lossy(pagina)
                .replace(&cambiar(&motor), &cambiar(&ajeno))
                .into_bytes();
        }
    }
    falsa.remove(&motor);
    assert!(evaluar(&falsa).is_some());
    sitio.insert(motor, original);
    let clave = sitio
        .keys()
        .find(|p| p.ends_with(".woff2"))
        .cloned()
        .ok_or("Falta fuente")?;
    let bytes = sitio.remove(&clave).ok_or("No se encontró la fuente")?;
    assert!(evaluar(&sitio).is_some());
    sitio.insert(clave, bytes);
    let portada = sitio["index.html"].clone();
    let alterada = String::from_utf8_lossy(&portada).replace("</main>", "<script>alert(1)</script></main>");
    sitio.insert("index.html".into(), alterada.into_bytes());
    assert!(evaluar(&sitio).is_some());
    sitio.insert("index.html".into(), portada);
    assert_eq!(evaluar(&sitio), None);
    let pagina = String::from_utf8_lossy(&sitio["index.html"]).replace(
        "</main>",
        r#"<img src="./_fuentes/informe.json" alt="privado"></main>"#,
    );
    sitio.insert("index.html".into(), pagina.into_bytes());
    assert!(evaluar(&sitio).is_some());
    Ok(())
}

/// Ensayo reproducible para 036. El directorio de compilación solo recibe datos ficticios del kit.
#[test]
fn carrusel_del_kit_para_navegador() -> Result<(), Box<dyn std::error::Error>> {
    // Aceptación: 038-S4
    let mut c = ejemplo();
    c["marca"] = json!("Escuela de ensayo");
    c["precio"] = json!("PEN 50.00");
    c["estilos"] = json!(["energia"]);
    c["filtro"] = json!(true);
    c["ponentes"] = json!([{"id":"p1","nombre":"Ada","texto":"Primera ponente"},{"id":"p2","nombre":"Luz","texto":"Segunda ponente"}]);
    c["sesiones"] = json!([{"inicia_en":"2031-08-15T15:00:00Z","termina_en":"2031-08-15T18:00:00Z","lugar":"Aula de ensayo"}]);
    c["preguntas"][0]["id"] = json!("00000000-0000-4000-8000-000000000001");
    c["preguntas"][1]["id"] = json!("00000000-0000-4000-8000-000000000002");
    c["preguntas"].as_array_mut().ok_or("Preguntas de ensayo")?.push(json!({
      "id":"00000000-0000-4000-8000-000000000003","tipo":"opcion_unica","paso":2,"obligatoria":true,
      "etiqueta":"¿Puedes asistir al taller?","opciones":[{"texto":"Sí","puntos":1},{"texto":"No","descalifica":true}]
    }));
    let sitio = renderizar(&c, &BTreeMap::new())?;
    let mut revision = generador_domain::revision::Revision::default();
    crate::revision::html::revisar(&c, &sitio, &mut revision);
    assert_eq!(revision.bloqueo(), None);
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../target/ensayo-038");
    std::fs::create_dir_all(&dir)?;
    let mut archivos = Vec::new();
    for (ruta, bytes) in sitio {
        if ruta.ends_with(".html") {
            let html = std::str::from_utf8(&bytes)?;
            if ruta != "index.html" {
                assert!(!html.contains("data-kit=\"carrusel\"") && !html.contains("data-kit=\"imagen\""));
                assert!(
                    html.len()
                        + MOTOR.len()
                        + activos::estilos(None, false).len()
                        + activos::FUENTES
                            .iter()
                            .map(|(_, bytes)| bytes.len())
                            .sum::<usize>()
                        < 500 * 1024
                );
            }
            archivos.push(json!({"ruta":ruta,"texto":html}));
        } else {
            archivos.push(json!({"ruta":ruta,"hex":hex::encode(bytes)}));
        }
    }
    let ahora = "2030-01-01T00:00:00Z";
    let casos=["sin_consentimiento","calificado","no_calificado","registro_nuevo","telefono_corregido","pasado"]
        .map(|id|{
            let mut caso=json!({"id":id,"pagina":if id=="pasado"{"landing"}else{"registro"},
              "ahora":if id=="pasado"{"2032-01-01T00:00:00Z"}else{ahora},"simular_409":id=="registro_nuevo",
              "respuestas":{"00000000-0000-4000-8000-000000000001":"Persona de prueba","00000000-0000-4000-8000-000000000002":"999999999",
               "00000000-0000-4000-8000-000000000003":if id=="no_calificado"{"No"}else{"Sí"}}});
            if id=="telefono_corregido"{caso["telefono_corregido"]=json!("988888888");}
            caso
        });
    let solicitud = json!({"ronda":"sitio038","base":c["base"],"archivos":archivos,"casos":casos,"ahora":ahora,
        "vistas":[{"ancho":390,"alto":844},{"ancho":1440,"alto":900}]});
    std::fs::write(dir.join("sondear.json"), serde_json::to_vec(&solicitud)?)?;
    Ok(())
}

/// Sirve a 036 dos casos de un solo paso con un enlace de pago ficticio que nunca se sigue.
#[test]
fn formulario_corto_con_pago_para_navegador() -> Result<(), Box<dyn std::error::Error>> {
    // Aceptación: 038-S4
    let mut c = ejemplo();
    c["registro"] = json!("formulario");
    c["link_pago"] = json!("https://pago.example/entrada");
    c["precio"] = json!("PEN 50.00");
    c["sesiones"] = json!([{"inicia_en":"2031-08-15T15:00:00Z","termina_en":"2031-08-15T18:00:00Z","lugar":"Aula de ensayo"}]);
    let sitio = renderizar(&c, &BTreeMap::new())?;
    assert!(!sitio.contains_key("registro/index.html"));
    let gracias = std::str::from_utf8(&sitio["gracias/index.html"])?;
    assert_eq!(gracias.matches("<h1 ").count(), 1);
    assert!(gracias.contains("Tu registro está pendiente de revisión"));
    assert!(gracias.contains("data-rn-clic=\"pago\""));
    let archivos = sitio
        .into_iter()
        .map(|(ruta, bytes)| json!({"ruta":ruta,"hex":hex::encode(bytes)}))
        .collect::<Vec<_>>();
    let ahora = "2030-01-01T00:00:00Z";
    let casos = ["sin_consentimiento", "corto", "pago"].map(|id| {
        json!({
            "id":id,"pagina":"landing","ahora":ahora,"simular_409":false,
            "respuestas":{"1":"Persona de prueba","2":"999999999"}
        })
    });
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../target/ensayo-038");
    std::fs::create_dir_all(&dir)?;
    let pedido = json!({"ronda":"corto038","base":c["base"],"archivos":archivos,"casos":casos,"ahora":ahora,
        "vistas":[{"ancho":390,"alto":844},{"ancho":1440,"alto":900}]});
    std::fs::write(dir.join("corto.json"), serde_json::to_vec(&pedido)?)?;
    Ok(())
}

/// Una foto usada en la cabecera y en la ficha ocupa dos veces su tamaño en la copia autónoma.
#[test]
fn el_tope_privado_se_aplica_despues_de_repetir_la_foto() -> Result<(), String> {
    // Aceptación: 038-S3
    let mut c = ejemplo();
    c["ponentes"] = json!([{"id":"a","nombre":"Ada","fotos":[{"src":"foto.webp","alt":"Ada","webp":"%AB".repeat(800*1024/3)}]}]);
    let archivos = BTreeMap::new();
    let previa = componer(&c, &archivos, true)?;
    let html = String::from_utf8_lossy(&previa["index.html"]);
    assert_eq!(html.matches("data:image/webp,").count(), 2);
    assert!(html.len() > crate::paquete::limite_vista("index.html"));
    assert!(vistas(&c, &archivos).is_err());
    c["ponentes"][0]["fotos"][0]["webp"] = json!("%AB".repeat(300 * 1024 / 3));
    assert!(vistas(&c, &archivos).is_ok());
    Ok(())
}
