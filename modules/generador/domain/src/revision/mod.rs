//! Controles de una sola propuesta. Una observación visual nunca sustituye un bloqueo funcional.
mod seleccion;
pub use seleccion::{clave_valida, validar_seleccion};
mod visual;
use serde::{Deserialize, Serialize};
use serde_json::Value;
pub use visual::{comparar_molde, parecido};

#[derive(Serialize, Debug)]
pub struct Control {
    pub id: &'static str,
    pub pagina: String,
    pub bloquea: bool,
    pub ok: bool,
    pub detalle: &'static str,
}

#[derive(Default)]
pub struct Revision(pub Vec<Control>);

impl Revision {
    /// Añade una condición obligatoria al informe que se valida antes de empaquetar.
    pub fn exigir(&mut self, id: &'static str, pagina: &str, ok: bool, detalle: &'static str) {
        self.0.push(Control {
            id,
            pagina: pagina.into(),
            bloquea: true,
            ok,
            detalle: if ok { "" } else { detalle },
        });
    }

    /// Registra una advertencia que puede motivar una corrección posterior del diseñador.
    pub fn observar(&mut self, id: &'static str, pagina: &str, ok: bool, detalle: &'static str) {
        self.0.push(Control {
            id,
            pagina: pagina.into(),
            bloquea: false,
            ok,
            detalle: if ok { "" } else { detalle },
        });
    }

    /// Rechaza el primer bloqueo y conserva el resto para el informe.
    pub fn bloqueo(&self) -> Option<&'static str> {
        self.0.iter().find(|c| c.bloquea && !c.ok).map(|c| c.detalle)
    }
}

#[derive(Deserialize)]
pub struct Medida {
    pub pagina: String,
    pub ancho_documento: u32,
    pub cta: Option<Rectangulo>,
    pub errores: Vec<String>,
    pub dominios: Vec<String>,
    pub bytes: u64,
    pub bytes_js: u64,
    pub eventos: Vec<Evento>,
    pub ocultos_sin_js: Option<u32>,
    pub contraste: Option<u32>,
    pub visuales: visual::Visuales,
    pub secciones: Vec<String>,
    pub ajustes_sin_destino: Vec<String>,
    pub eventos_seccion: Vec<Evento>,
    pub avisos: Vec<String>,
}

#[derive(Deserialize)]
pub struct Evento {
    pub nombre: String,
    pub id: Option<String>,
}

#[derive(Deserialize)]
pub struct Rectangulo {
    x: f64,
    y: f64,
    ancho: f64,
    alto: f64,
}

const PERMITIDOS: &[&str] = &[
    "connect.facebook.net",
    "www.facebook.com",
    "fonts.googleapis.com",
    "fonts.gstatic.com",
    "maps.google.com",
    "www.google.com",
    "maps.googleapis.com",
    "maps.gstatic.com",
];

/// Las medidas corresponden a una sola página. El alcance de cada control conserva la distinción móvil/escritorio.
pub fn evaluar(r: &mut Revision, m: &Medida, ancho: u32, c: &Value) {
    let p = &m.pagina;
    let portada = p == "landing";
    let vista = format!("{p}@{ancho}");
    let eventos = |nombre: &str| m.eventos.iter().any(|e| e.nombre == nombre);
    r.exigir(
        "peso",
        &vista,
        m.bytes <= if portada { 1536 * 1024 } else { 500 * 1024 } && m.bytes_js <= 250 * 1024,
        "La página o sus programas exceden el peso permitido.",
    );
    r.exigir(
        "dominios",
        &vista,
        m.dominios.iter().all(|d| PERMITIDOS.contains(&d.as_str())),
        "Se pidió un recurso fuera de los dominios permitidos.",
    );
    r.exigir(
        "consola",
        &vista,
        m.errores.is_empty(),
        "El navegador informó errores de carga o de ejecución.",
    );
    r.exigir(
        "pixel_carga",
        &vista,
        eventos("PageView") && (!portada || eventos("ViewContent")),
        "Falta el evento de carga del Pixel.",
    );
    r.observar(
        "contraste",
        &vista,
        m.contraste == Some(0),
        "Revisa el contraste de los textos o su medición.",
    );
    r.observar(
        "sin_js",
        &vista,
        m.ocultos_sin_js == Some(0),
        "Hay contenido sin verificar o invisible sin JavaScript.",
    );
    r.observar(
        "ajustes",
        &vista,
        m.ajustes_sin_destino.is_empty(),
        "Hay ajustes sin elemento en la página.",
    );
    r.observar(
        "medicion",
        &vista,
        m.avisos.is_empty(),
        "Hay mediciones visuales incompletas.",
    );
    if ancho == 390 {
        r.exigir(
            "movil_scroll",
            &vista,
            m.ancho_documento <= 390,
            "La página desborda la pantalla del celular.",
        );
        if portada {
            r.exigir(
                "cta_visible",
                &vista,
                m.cta.as_ref().is_some_and(|a| {
                    a.x >= 0.
                        && a.y >= 0.
                        && a.ancho > 0.
                        && a.alto > 0.
                        && a.x + a.ancho <= 390.
                        && a.y + a.alto <= 844.
                }),
                "El botón de registro no cabe en la primera pantalla del celular.",
            );
        }
    } else {
        r.observar(
            "escritorio_scroll",
            &vista,
            m.ancho_documento <= 1440,
            "Hay desplazamiento horizontal en escritorio.",
        );
    }
    if portada {
        let presente = |s: &str| m.secciones.iter().any(|p| p == s);
        let todas = c["secciones"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .all(presente);
        r.observar("secciones", &vista, todas, "Faltan secciones del pedido.");
        let etapas = c["etapas"].as_array().into_iter().flatten().filter_map(|e| {
            Some((
                e["disparador"].as_str()?.strip_prefix("seccion:")?,
                e["evento"].as_str()?,
            ))
        });
        r.observar(
            "embudo",
            &vista,
            etapas.clone().all(|(s, _)| presente(s)),
            "Falta la sección que activa una etapa.",
        );
        r.observar(
            "embudo_secciones",
            &vista,
            etapas
                .into_iter()
                .all(|(_, nombre)| m.eventos_seccion.iter().any(|e| e.nombre == nombre)),
            "Una etapa no se activó al bajar.",
        );
    }
    m.visuales.revisar(r, &vista);
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use serde_json::json;

    /// Los mismos defectos deben impedir la entrega en móvil y admitir avisos visuales en escritorio.
    #[test]
    fn controles_que_bloquean_y_avisos() -> Result<(), serde_json::Error> {
        // Aceptación: 033-R1
        let c = json!({"secciones":["inicio"],"etapas":[{"disparador":"seccion:inicio","evento":"Inicio"}]});
        let img = json!({"clave":"a","fondo":false,"copia":false,"h":160,"w":200,"nh":160,"nw":200,
            "ajuste":"cover","pos_y":{"valor":0.5,"px":false},"corte_px":0});
        let mut m = json!({"pagina":"landing","ancho_documento":390,"cta":{"x":1,"y":200,"ancho":50,"alto":42},
            "errores":[],"dominios":[],"bytes":1536*1024,"bytes_js":250*1024,"eventos":[{"nombre":"PageView"},{"nombre":"ViewContent"}],
            "ocultos_sin_js":0,"contraste":0,"visuales":{"secciones_vacias":[],"superposiciones":[],"animaciones_rotas":[],"imagenes":[img],"texto_cortado":[],"casillas":[{"dy":4,"alto":16}]},
            "secciones":["inicio"],"ajustes_sin_destino":[],"eventos_seccion":[{"nombre":"Inicio"}],"avisos":[]});
        let antes: Medida = serde_json::from_value(m.clone())?;
        let mut valido = Revision::default();
        for ancho in [390, 1440] {
            evaluar(&mut valido, &antes, ancho, &c);
        }
        assert!(valido.0.iter().all(|v| v.ok));
        m["cta"]["y"] = 839.into();
        m["ancho_documento"] = 1441.into();
        m["bytes_js"] = (250 * 1024 + 1).into();
        m["eventos"] = json!([]);
        m["errores"] = json!(["consola"]);
        m["dominios"] = json!(["otro.test"]);
        m["contraste"] = Value::Null;
        m["ocultos_sin_js"] = 1.into();
        m["ajustes_sin_destino"] = json!(["b"]);
        m["secciones"] = json!([]);
        m["eventos_seccion"] = json!([]);
        m["visuales"]["imagenes"] = json!([img, img]);
        m["visuales"]["imagenes"][1]["corte_px"] = 11.into();
        m["visuales"]["casillas"][0]["dy"] = 5.into();
        m["visuales"]["texto_cortado"] = json!(["a"]);
        for id in ["secciones_vacias", "superposiciones", "animaciones_rotas"] {
            m["visuales"][id] = json!(["ejemplo"]);
        }
        let despues: Medida = serde_json::from_value(m)?;
        let mut roto = Revision::default();
        for ancho in [390, 1440] {
            evaluar(&mut roto, &despues, ancho, &c);
        }
        assert_eq!(valido.0.len(), roto.0.len());
        for control in roto.0 {
            if control.id != "medicion" {
                assert!(!control.ok, "{}", control.id);
            }
            assert_eq!(
                control.bloquea,
                matches!(
                    control.id,
                    "peso" | "consola" | "dominios" | "pixel_carga" | "cta_visible" | "movil_scroll"
                )
            );
        }
        Ok(())
    }
}
