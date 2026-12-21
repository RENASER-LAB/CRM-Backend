//! Selección opcional del diseño de once secciones desde las indicaciones de Campañas.
use generador_application::Error;
use serde_json::Value;

/// Solo una portada explícita aporta redacción pública. El texto libre y la línea de estilos quedan privados.
pub(crate) fn aplicar(c: &mut Value, indicaciones: &str, anio: i32) -> Result<(), Error> {
    let texto = indicaciones
        .strip_prefix("Estilos: ")
        .and_then(|s| s.split_once('\n'))
        .map_or(indicaciones, |(_, t)| t)
        .trim();
    if !texto.starts_with('{') {
        return Ok(());
    }
    let Ok(mut documento) = serde_json::from_str::<Value>(texto) else {
        return Ok(());
    };
    if documento.get("portada").is_none() {
        return Ok(());
    }
    const ERROR: Error = Error::Dato(
        "indicaciones",
        "Revisa los textos de la portada. Usa solo las secciones del diseño original.",
    );
    let mut portada = documento["portada"].take();
    let campos = portada.as_object().ok_or(ERROR)?;
    let modelo = [
        ("pregunta", ""),
        ("problema", "titulo texto antes enfasis despues destacado"),
        ("publico", "titulo para exclusion excepto"),
        ("metodo", "titulo texto lista"),
        ("ponentes", ""),
        ("galeria", "titulo rotulos"),
        ("video", "titulo texto"),
        ("entrada", "titulo texto incluye"),
        ("preguntas", "titulo reserva respuesta llegada indicacion"),
        ("cierre", "titulo texto"),
    ];
    if campos
        .keys()
        .any(|clave| !modelo.iter().any(|(nombre, _)| clave == nombre))
        || !modelo
            .into_iter()
            .all(|(nombre, claves)| match campos.get(nombre) {
                Some(datos) => seccion(datos, claves),
                None => matches!(nombre, "ponentes" | "galeria" | "video"),
            })
    {
        return Err(ERROR);
    }
    portada["anio"] = anio.into();
    c["original"] = portada;
    Ok(())
}

/// Solo admite frases y listas de frases. El kit fija los campos de campaña y la disposición.
fn seccion(valor: &Value, claves: &str) -> bool {
    let frase = |s: &Value| s.as_str().is_some_and(|t| !t.trim().is_empty());
    if claves.is_empty() {
        return frase(valor);
    }
    let Some(datos) = valor.as_object() else {
        return false;
    };
    datos
        .keys()
        .all(|k| claves.split_whitespace().any(|clave| k == clave))
        && claves.split_whitespace().all(|clave| match clave {
            "incluye" if !datos.contains_key(clave) => true,
            "para" | "excepto" | "lista" | "rotulos" | "incluye" => {
                valor[clave].as_array().is_some_and(|elementos| {
                    (clave == "incluye" || !elementos.is_empty()) && elementos.iter().all(frase)
                })
            }
            _ => frase(&valor[clave]),
        })
}

/// Solo la composición larga asigna las fotos ya autorizadas a sus fichas. Conserva el orden dentro de cada grupo.
pub(crate) fn organizar_fotos(c: &mut Value) -> Result<(), Error> {
    if !c["original"].is_object() {
        return Ok(());
    }
    let fotos = c["fotos"].take();
    let mut galeria = Vec::new();
    for foto in fotos.as_array().into_iter().flatten() {
        if foto["ponente"].is_null() {
            galeria.push(foto.clone());
        } else {
            let destino = c["ponentes"]
                .as_array_mut()
                .into_iter()
                .flatten()
                .find(|p| p["id"] == foto["ponente"])
                .and_then(|p| p["fotos"].as_array_mut())
                .ok_or(Error::Dato("fotos", "Revisa la selección de fotos del ponente."))?;
            destino.push(foto.clone());
        }
    }
    c["fotos"] = galeria.into();
    Ok(())
}
