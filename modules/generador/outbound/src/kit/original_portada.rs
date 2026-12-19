//! 033 T004. Compara la estructura del sitio generado con el ejemplo antes del ensayo visual.
use super::{original::ejemplo, renderizar};
use scraper::{Html, Selector};
use serde_json::Value;

/// Lee el documento público del mismo paquete que captura 036, con los datos que cambia cada prueba.
fn portada(datos: &Value) -> Result<Html, String> {
    let sitio = renderizar(datos, &Default::default())?;
    let principal = sitio.get("index.html").ok_or("Falta la portada")?;
    Ok(Html::parse_document(
        std::str::from_utf8(principal).map_err(|e| e.to_string())?,
    ))
}

/// Captura el texto de un elemento único y comprueba que la portada no haya duplicado la pieza.
fn texto(documento: &Html, consulta: &str) -> String {
    let selector = Selector::parse(consulta).unwrap();
    let mut piezas = documento.select(&selector);
    let pieza = piezas.next().unwrap();
    assert!(piezas.next().is_none(), "Se repite {consulta}");
    pieza.text().collect::<String>()
}

// Aceptación: 033-R11. La 024 exige paridad en A65. La composición conserva las once secciones y los datos del cartel.
#[test]
fn las_once_secciones_siguen_el_orden_del_ejemplo() -> Result<(), String> {
    let doc = portada(&ejemplo())?;
    let secciones = Selector::parse("main > section[data-seccion]").unwrap();
    let orden: Vec<_> = doc
        .select(&secciones)
        .filter_map(|s| s.attr("data-seccion"))
        .collect();
    assert_eq!(
        orden,
        [
            "portada",
            "problema",
            "para_quien",
            "metodo",
            "ponentes",
            "galeria",
            "video",
            "planes",
            "ubicacion",
            "preguntas",
            "registro"
        ]
    );
    assert_eq!(
        texto(&doc, "h1").split_whitespace().collect::<Vec<_>>(),
        ["Alquimia", "para", "Crear", "Riqueza"]
    );
    assert_eq!(
        texto(&doc, ".alq-boleto [data-kit-dato=fecha]"),
        "sábado 14 de noviembre"
    );
    assert_eq!(
        texto(&doc, ".alq-boleto [data-kit-dato=hora_registro]"),
        "5:30\u{a0}p.\u{a0}m."
    );
    assert_eq!(
        texto(&doc, ".ubicacion [data-kit-dato=hora_fin]"),
        "9:00\u{a0}p.\u{a0}m."
    );
    Ok(())
}

// Aceptación: 033-R11. Kit de la 024, R15. El retrato, la ficha, el mosaico y el póster se sirven desde el paquete.
#[test]
fn medios_adaptables_y_video_solo_por_enlace() -> Result<(), String> {
    let doc = portada(&ejemplo())?;
    for (consulta, total) in [
        ("main img[alt][srcset][sizes]", 8),
        (".portada__retrato img[loading=eager][fetchpriority=high]", 1),
        ("[data-kit=ponente] img[loading=lazy]", 2),
        (".galeria__mosaico figure", 4),
        (".rn-video__boton[rel~=noreferrer] img[alt='']", 1),
        ("iframe, video, main script, main img:not([src^='./'])", 0),
    ] {
        assert_eq!(
            doc.select(&Selector::parse(consulta).unwrap()).count(),
            total,
            "{consulta}"
        );
    }
    assert_eq!(texto(&doc, ".ponente--principal h3"), "Darren Supa");
    Ok(())
}

// Aceptación: 033-R11. El enlace de una sola entrada y los dos accesos llevan al cuestionario.
#[test]
fn acciones_y_estados_de_la_portada() -> Result<(), String> {
    let datos = ejemplo();
    let doc = portada(&datos)?;
    assert_eq!(texto(&doc, "[data-kit-dato=precio]"), datos["precio"]);
    assert_eq!(texto(&doc, ".entrada h3"), datos["producto"]);
    assert!(!texto(&doc, "main").contains("VIP"));
    for (consulta, total) in [
        ("main a[href='./registro/']", 3),
        ("main a[data-kit=plan][data-rn-registro]", 1),
        (
            "[data-kit=cta][data-rn-si=pasado], .cierre [data-rn-si=pasado]",
            2,
        ),
        ("[data-kit=calendario][data-inicio][data-fin][download]", 1),
        ("[role=timer][data-inicios] [data-u]", 4),
        (".preguntas details > summary", 2),
        (
            "a[href='#experiencia'], #experiencia, a[href='#entradas'], #entradas",
            4,
        ),
    ] {
        assert_eq!(
            doc.select(&Selector::parse(consulta).unwrap()).count(),
            total,
            "{consulta}"
        );
    }
    Ok(())
}

// Seguridad: 024-R15. El texto de campaña y los rótulos se escapan incluso en listas y atributos.
#[test]
fn el_contenido_no_puede_insertar_codigo_ni_otro_destino() -> Result<(), String> {
    let mut datos = ejemplo();
    let texto_ajeno = r#""><script>0</script><a href="https://invalido.example">otro</a>"#;
    datos["original"]["problema"]["enfasis"] = texto_ajeno.into();
    datos["original"]["metodo"]["lista"][0] = texto_ajeno.into();
    datos["ponentes"][0]["nombre"] = texto_ajeno.into();
    datos["precio"] = "PEN 32.50".into();
    datos["sesiones"][0]["ciudad"] = "Cusco".into();
    let doc = portada(&datos)?;
    for consulta in [
        ".problema strong",
        ".metodo li:first-child span",
        ".ponente--principal h3",
    ] {
        assert_eq!(texto(&doc, consulta), texto_ajeno);
    }
    assert_eq!(texto(&doc, "[data-kit-dato=precio]"), "PEN 32.50");
    assert_eq!(texto(&doc, ".alq-boleto [data-kit-dato=ciudad]"), "Cusco");
    let indebido = Selector::parse("main script, a[href*='invalido.example']").unwrap();
    assert_eq!(doc.select(&indebido).count(), 0);
    Ok(())
}
