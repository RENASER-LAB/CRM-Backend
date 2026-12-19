//! Compara los datos y estados de las páginas secundarias de la 033 con el HTML entregado.
use super::{original::ejemplo, renderizar};
use scraper::{Html, Selector};
use serde_json::Value;

/// Lee del sitio real una página para consultar su DOM, igual que en la revisión de la 033.
fn pagina(c: &Value, ruta: &str) -> Result<Html, String> {
    let sitio = renderizar(c, &Default::default())?;
    let bytes = sitio.get(ruta).ok_or("Falta la página del ejemplo")?;
    Ok(Html::parse_document(
        std::str::from_utf8(bytes).map_err(|e| e.to_string())?,
    ))
}

/// Cuenta coincidencias del componente, incluso si JavaScript oculta el estado inicialmente.
fn cantidad(doc: &Html, css: &str) -> usize {
    doc.select(&Selector::parse(css).expect("selector de prueba"))
        .count()
}

/// Lee el texto de un componente, incluidos los enlaces dentro del consentimiento.
fn texto(doc: &Html, css: &str) -> String {
    doc.select(&Selector::parse(css).expect("selector de prueba"))
        .flat_map(|n| n.text())
        .collect::<String>()
        .trim()
        .to_owned()
}

// Aceptación: 033-R2, 033-R11. Compara el primer paso, la introducción, las ayudas y los controles con el ejemplo.
#[test]
fn cuestionario_del_ejemplo() -> Result<(), String> {
    let c = ejemplo();
    let doc = pagina(&c, "registro/index.html")?;
    assert_eq!(texto(&doc, "h1"), "Solicita tu acceso");
    assert_eq!(
        texto(&doc, ".cab__evento"),
        "Alquimia para Crear Riqueza · sáb 14 nov · Arequipa"
    );
    assert_eq!(cantidad(&doc, "details[open] .cab__texto p"), 3);
    assert!(texto(&doc, ".cab__texto").contains("Fecha: sábado 14 de noviembre"));
    assert_eq!(texto(&doc, "[data-rn-paso-titulo]"), "Queremos saber de ti");
    assert_eq!(cantidad(&doc, "[data-rn-paso]"), 9);
    assert_eq!(cantidad(&doc, "[data-rn-paso][disabled][hidden]"), 8);
    assert_eq!(
        cantidad(
            &doc,
            "[data-rn-paso='0'] input[name=acepta_privacidad][required]:not([checked])"
        ),
        1
    );
    assert_eq!(cantidad(&doc, "[name=acepta_privacidad]"), 1);
    assert_eq!(
        texto(&doc, "label[for=rn-acepta] span"),
        c["consentimiento"]["texto"]
    );
    assert_eq!(
        cantidad(&doc, "[data-tipo=nombre] input[placeholder='Nombre y apellido']"),
        1
    );
    assert_eq!(cantidad(&doc, "[data-descalifica]"), 3);
    assert_eq!(cantidad(&doc, "textarea[rows='4']"), 2);
    assert_eq!(cantidad(&doc, "input[autocapitalize=characters]"), 1);
    Ok(())
}

// Aceptación: 033-R11. El cambio de cabecera reutiliza el contacto y actualiza los datos de la sesión.
#[test]
fn cabecera_base_del_cuestionario() -> Result<(), String> {
    let mut c = ejemplo();
    c["original"]["cuestionario"]["base"] = true.into();
    c["sesiones"][0]["ciudad"] = "Lima".into();
    c["consentimiento"]["texto"] = "Acepto el aviso".into();
    let doc = pagina(&c, "registro/index.html")?;
    assert_eq!(texto(&doc, ".rn-cab-etiqueta"), "Registro oficial · Lima");
    assert_eq!(cantidad(&doc, ".rn-cab-intro p"), 3);
    assert!(texto(&doc, ".rn-cab-intro").contains("Teatro Fénix, Lima"));
    assert_eq!(texto(&doc, "[data-rn-paso-texto]"), "Paso 1 de 9");
    assert_eq!(texto(&doc, "label[for=rn-acepta] span"), "Acepto el aviso");
    Ok(())
}

// Aceptación: 033-R3, 033-R11. Solo la confirmación de éxito incluye el grupo, el pago y el boleto.
#[test]
fn gracias_del_ejemplo_y_revision_manual() -> Result<(), String> {
    let mut c = ejemplo();
    c["link_pago"] = "https://pago.test/entrada".into();
    let doc = pagina(&c, "gracias/index.html")?;
    assert_eq!(cantidad(&doc, "h1"), 1);
    assert_eq!(
        texto(&doc, "#revision > :first-child"),
        "Recibimos tus datos. Tu registro está pendiente de revisión"
    );
    assert_eq!(
        texto(&doc, "h1 [data-rn-gracias=nc]"),
        "Gracias por tu sinceridad."
    );
    assert_eq!(texto(&doc, "h1 [data-rn-gracias=ok] em"), "a bordo");
    for parte in [
        "[data-rn-clic=pago]",
        "[data-kit=whatsapp]",
        ".alq-boleto",
        "[data-kit=calendario]",
    ] {
        assert_eq!(cantidad(&doc, parte), 1);
        assert_eq!(
            cantidad(&doc, &format!("[data-kit=gracias] [data-rn-gracias=ok] {parte}")),
            1
        );
    }
    assert!(texto(&doc, ".alq-boleto").contains("Teatro Fénix, Arequipa"));
    Ok(())
}

// Aceptación: 033-R11. La variante de base admite un título y vídeo y omite el grupo sin enlace.
#[test]
fn gracias_base_sin_grupo() -> Result<(), String> {
    let mut c = ejemplo();
    c["original"]["gracias"] = serde_json::json!({"base":true, "titulo":"Nos vemos", "video":true});
    c["link_whatsapp"] = Value::Null;
    c["video_externo"] = "https://video.test/ejemplo".into();
    let doc = pagina(&c, "gracias/index.html")?;
    assert_eq!(texto(&doc, "h1 [data-rn-gracias=ok]"), "Nos vemos");
    assert_eq!(cantidad(&doc, "[data-kit=whatsapp]"), 0);
    assert_eq!(cantidad(&doc, "[data-rn-gracias=ok] [data-kit=video-externo]"), 1);
    Ok(())
}

// Aceptación: 033-R11. La base solo dibuja las redes autorizadas si el evento las solicita.
#[test]
fn redes_opcionales_en_gracias() -> Result<(), String> {
    let mut c = ejemplo();
    c["original"]["gracias"] = serde_json::json!({"base":true, "redes":true});
    c["redes"] = serde_json::json!([{"nombre":"Instagram", "url":"https://red.test/marca"}]);
    let doc = pagina(&c, "gracias/index.html")?;
    assert_eq!(texto(&doc, ".rn-gracias__redes a"), "Instagram");
    c["original"]["gracias"]["redes"] = false.into();
    let doc = pagina(&c, "gracias/index.html")?;
    assert_eq!(cantidad(&doc, ".rn-gracias__redes"), 0);
    Ok(())
}

// Aceptación: 033-R11. Mantiene el aviso de borrador y separa los párrafos del texto de la marca.
#[test]
fn politica_de_la_marca() -> Result<(), String> {
    let mut c = ejemplo();
    let doc = pagina(&c, "privacidad/index.html")?;
    assert_eq!(texto(&doc, "h1"), "Política de privacidad");
    assert_eq!(cantidad(&doc, ".rn-privacidad [role=note]"), 1);
    assert_eq!(cantidad(&doc, ".rn-privacidad p"), 5);
    c["original"]["borrador_privacidad"] = false.into();
    c["privacidad"] = "Uno\r\n\r\nDos".into();
    let doc = pagina(&c, "privacidad/index.html")?;
    assert_eq!(cantidad(&doc, ".rn-privacidad [role=note]"), 0);
    assert_eq!(cantidad(&doc, ".rn-privacidad p"), 3);
    assert_eq!(texto(&doc, ".rn-privacidad p:nth-of-type(2)"), "Dos");
    Ok(())
}
