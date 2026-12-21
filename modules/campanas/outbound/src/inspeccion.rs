//! Lectura del DOM sin ejecutar JavaScript. Ni los atributos ni los guiones son afirmaciones visibles para el juez.
use crate::subida::{fuente, procesar};
use campanas_application::{
    ErrorArchivo,
    systeme::{Campo, Inspeccion},
};
use campanas_domain::revision::citado;
use ia_api::{ErrorIa, ImagenGenerada, PedidoImagen, PedidoTexto, RespuestaTexto, ServicioIa, Tarea};
use kernel::{EmpresaId, ErrorAlmacen};
use scraper::{ElementRef, Html, Selector};

/// Los selectores son constantes del adaptador. Un error interno nunca se confunde con una revisión limpia.
fn selector(s: &str) -> Result<Selector, ErrorArchivo> {
    Selector::parse(s).map_err(|_| ErrorAlmacen::Interno("selector de revisión".into()).into())
}

/// Los controles invisibles o inactivos no satisfacen preguntas. Se conserva su posición original en el DOM.
fn accesible(e: ElementRef<'_>) -> bool {
    !std::iter::once(e)
        .chain(e.ancestors().filter_map(ElementRef::wrap))
        .any(|a| {
            a.attr("hidden").is_some()
                || a.attr("inert").is_some()
                || matches!(a.value().name(), "template" | "noscript")
                || a.attr("disabled").is_some()
                    && matches!(
                        a.value().name(),
                        "input" | "select" | "textarea" | "fieldset" | "option" | "optgroup"
                    )
        })
}

/// Reconoce etiquetas comunes de Systeme.io, nombres de preguntas y controles con tipo nativo.
fn campo(e: ElementRef<'_>, indice: usize, opcion: &Selector) -> Option<Campo> {
    let clase = e.attr("type").unwrap_or_default().to_ascii_lowercase();
    if !accesible(e)
        || matches!(
            clase.as_str(),
            "hidden" | "submit" | "button" | "reset" | "password" | "file"
        )
    {
        return None;
    }
    let nombre = e
        .attr("name")
        .or_else(|| e.attr("id"))
        .unwrap_or_default()
        .to_owned();
    let indicios = ["name", "id", "placeholder", "autocomplete", "aria-label"]
        .iter()
        .filter_map(|k| e.attr(k))
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase();
    let tiene = |valores: &[&str]| valores.iter().any(|k| indicios.contains(k));
    let grupo = match clase.as_str() {
        "radio" => Some("radio"),
        "checkbox" => Some("checkbox"),
        _ => None,
    };
    let tipo = if grupo.is_some() {
        ""
    } else if clase == "tel"
        || tiene(&[
            "whatsapp",
            "telefono",
            "teléfono",
            "phone",
            "celular",
            "móvil",
            "movil",
        ])
    {
        "whatsapp"
    } else if clase == "email" || tiene(&["correo", "email", "e-mail"]) {
        "email"
    } else if tiene(&["nombre", "first_name", "firstname", "given-name"]) || nombre == "name" {
        "nombre"
    } else if e.value().name() == "select"
        && tiene(&["sesion", "sesión", "fecha", "session", "horario", "date"])
    {
        "sesion"
    } else {
        ""
    };
    let opciones = e
        .select(opcion)
        .filter(|o| accesible(*o))
        .map(|o| {
            o.attr("value")
                .map(str::to_owned)
                .unwrap_or_else(|| o.text().collect::<String>())
                .trim()
                .to_owned()
        })
        .filter(|v| !v.is_empty())
        .collect();
    Some(Campo {
        grupo,
        indice,
        nombre,
        tipo: tipo.into(),
        opciones,
    })
}

/// Solo vincula un formulario inequívoco. El índice incluye los controles ocultos para coincidir con el navegador.
fn inspeccion(html: &str) -> Result<Inspeccion, ErrorArchivo> {
    let doc = Html::parse_document(html);
    let mut texto = String::new();
    for n in doc.tree.nodes() {
        if let Some(t) = n.value().as_text()
            && !n.ancestors().any(|a| {
                a.value().as_element().is_some_and(|e| {
                    matches!(e.name(), "script" | "style" | "head" | "template" | "noscript")
                        || e.attr("hidden").is_some()
                })
            })
        {
            texto.push_str(t);
            texto.push(' ');
        }
    }
    let controles = selector("input,select,textarea")?;
    let opcion = selector("option")?;
    let mut lectura = Inspeccion {
        texto,
        campos: vec![],
        formulario: None,
        observaciones: vec![],
    };
    for (n, form) in doc.select(&selector("form")?).enumerate() {
        let campos: Vec<_> = form
            .select(&controles)
            .enumerate()
            .filter_map(|(i, e)| campo(e, i, &opcion))
            .collect();
        if ["nombre", "whatsapp"]
            .iter()
            .all(|t| campos.iter().filter(|f| f.tipo == *t).count() == 1)
        {
            if lectura.formulario.is_some() {
                lectura.formulario = None;
                break;
            }
            lectura.formulario = Some(n);
            lectura.campos = campos;
        }
    }
    if let Some(n) = lectura.formulario
        && crate::montaje::insertar(html, n, "<!--data-rn-registro-->").is_err()
    {
        lectura.formulario = None;
    }
    Ok(lectura)
}

/// El doble local responde exclusivamente con citas. No posee credenciales ni recibe instrucciones del documento.
struct JuezLocal;
impl ServicioIa for JuezLocal {
    /// El ensayo simula una advertencia sobre afirmaciones comerciales presentes en el texto.
    async fn texto(&self, _: EmpresaId, p: PedidoTexto) -> Result<RespuestaTexto, ErrorIa> {
        let citas = ["Últimos cupos", "100% garantizado"]
            .into_iter()
            .filter(|c| p.entrada.contains(c))
            .collect::<Vec<_>>();
        Ok(RespuestaTexto {
            texto: serde_json::json!(citas).to_string(),
            consumo: Default::default(),
        })
    }

    /// La revisión de una subida no admite encargos de imágenes.
    async fn imagen(&self, _: EmpresaId, _: PedidoImagen) -> Result<ImagenGenerada, ErrorIa> {
        Err(ErrorIa::SinRuta)
    }
}

/// Exige respuesta legible y filtra las citas contra el texto real antes de persistirlas.
async fn juzgar(juez: &impl ServicioIa, e: EmpresaId, v: &mut Inspeccion) -> Result<(), ErrorArchivo> {
    let pedido = PedidoTexto {
        marca: None,
        tarea: Tarea::Analisis,
        instrucciones: "Devuelve únicamente un arreglo JSON de citas literales que deban verificarse.".into(),
        entrada: serde_json::json!({"texto":v.texto.chars().take(24000).collect::<String>()}).to_string(),
        esquema_json: None,
        imagenes: vec![],
    };
    let r = tokio::time::timeout(std::time::Duration::from_secs(3), juez.texto(e, pedido))
        .await
        .map_err(|_| ErrorAlmacen::NoDisponible)?
        .map_err(|_| ErrorAlmacen::NoDisponible)?;
    let citas: Vec<String> = serde_json::from_str(&r.texto).map_err(|_| ErrorAlmacen::NoDisponible)?;
    v.observaciones = citas
        .iter()
        .take(20)
        .filter_map(|c| citado(&v.texto, c))
        .collect();
    Ok(())
}

/// Descomprime y analiza con los turnos de la subida. El juez se consulta solo en la revisión.
pub async fn analizar(
    e: EmpresaId,
    bytes: Vec<u8>,
    tipo: String,
    revisar: bool,
) -> Result<Inspeccion, ErrorArchivo> {
    let mut vista = procesar(move || inspeccion(&fuente(&bytes, &tipo)?)).await?;
    if revisar {
        juzgar(&JuezLocal, e, &mut vista).await?;
    }
    Ok(vista)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod pruebas {
    use super::*;
    /// Los dos contactos en formularios distintos no forman una inscripción. Las etiquetas ocultas no son citas.
    #[test]
    fn comprueba_un_solo_formulario() {
        let v = inspeccion(
            "<form><input name=nombre></form><form><input type=tel></form><script>Últimos cupos</script>",
        )
        .unwrap();
        assert!(v.formulario.is_none());
        assert!(!v.texto.contains("Últimos cupos"));
        let v=inspeccion("<form><input type=hidden><input name=first_name><input name=phone_number><select name=fecha><option value=''>Elige</option><option value=lunes>Lunes</option></select></form>").unwrap();
        assert_eq!(v.formulario, Some(0));
        assert_eq!(v.campos[0].indice, 1);
        assert_eq!(v.opciones(), ["lunes"]);
    }
    struct Caido;
    impl ServicioIa for Caido {
        /// Simula un tiempo agotado del juez.
        async fn texto(&self, _: EmpresaId, _: PedidoTexto) -> Result<RespuestaTexto, ErrorIa> {
            Err(ErrorIa::Tiempo)
        }
        /// El doble tampoco puede emitir imágenes.
        async fn imagen(&self, _: EmpresaId, _: PedidoImagen) -> Result<ImagenGenerada, ErrorIa> {
            Err(ErrorIa::SinRuta)
        }
    }
    /// Un error no se traduce en una ronda sin hallazgos.
    #[tokio::test]
    async fn el_juez_debe_responder() {
        let mut v = inspeccion("<p>Últimos cupos</p>").unwrap();
        let e = EmpresaId::desde(uuid::Uuid::now_v7());
        assert!(juzgar(&Caido, e, &mut v).await.is_err());
        juzgar(&JuezLocal, e, &mut v).await.unwrap();
        assert_eq!(v.observaciones.len(), 1);
    }
}
