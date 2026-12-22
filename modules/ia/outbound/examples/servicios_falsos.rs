//! Los servicios de afuera que usa la IA, en falso, para el E2E (spec 012, T10, y spec 025): el puente de imágenes de
//! ChatGPT, `render`, el backend de texto de ChatGPT/Codex que usa Rig y los embeddings de OpenAI. Escuchan en `127.0.0.1` y en puertos libres
//! al azar; **no hay red externa ni cuota**. Solo para pruebas locales: nunca se despliegan.
//!
//! Uso: `FALSO_PUENTE_TOKEN=<token> [FALSO_PUENTE_MODO=SIN-CUPO] servicios_falsos`. Imprime cuatro líneas (`puente=http://…`, `render=http://…`,
//! `texto=http://…` y `embeddings=http://…`) y atiende hasta que lo detengan. Cada servicio cuenta lo que recibe y lo entrega en `GET /_resumen`
//! (un JSON `{clave: cuántas}`), para que el E2E compruebe qué llamó el servicio de verdad.
//!
//! - **Puente** (`POST /v1/images/responses`): exige la cabecera `x-renaser-token`, revisa que el pedido tenga la forma
//!   que el puente real exige (una herramienta `image_generation`, `gpt-image-2`, `size` `NNNxNNNN`) y devuelve un PNG
//!   válido distinto cada vez (contrato en `src/puente.rs`). Con `FALSO_PUENTE_MODO=SIN-CUPO` (spec 022) responde, a todo pedido
//!   bien formado, `429 {"error":{"code":"image_plan_limit"}}`, el cupo agotado del puente real (`server.cjs:154`).
//! - **Render** (`POST /render` y `POST /cards`, `GET /health`): una lámina por lámina pedida, del tamaño de su aspecto.
//! - **Texto** (cualquier ruta, SSE con `response.completed` como Codex): reconoce el prompt por el esquema JSON que Rig
//!   le agrega a las instrucciones y responde un JSON que lo cumple, armado con lo que trae el encargo (el fragmento de la
//!   biblioteca, los topes de hashtags, el evento del flyer). Un tema con `QA-RECHAZO` hace que el juez reprueba la lámina 2
//!   del carrusel siempre (también en el reintento), para probar el aviso de calidad.
//! - **Embeddings** (`POST /v1/embeddings`, spec 025): responde como OpenAI, un vector de 1536 valores por texto (cada palabra
//!   suma 1 en la dimensión de su hash, así los textos parecidos quedan cerca) y su `usage`. Con `FALSO_EMBEDDINGS_CLAVE`
//!   exige `Authorization: Bearer <clave>` (si no, 401); nunca llama a OpenAI.

#[path = "../../tests/apoyo/vectores.rs"]
mod vectores;
use vectores::vector_de;

use axum::Router;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use serde_json::{Map, Value, json};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

/// Un PNG de 1x1 píxel: la base de todas las imágenes falsas.
const PNG_1X1: [u8; 69] = [
    0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48, 0x44, 0x52, 0x00,
    0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x02, 0x00, 0x00, 0x00, 0x90, 0x77, 0x53, 0xde, 0x00,
    0x00, 0x00, 0x0c, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9c, 0x63, 0x38, 0x21, 0xa0, 0x07, 0x00, 0x02, 0xaa,
    0x01, 0x07, 0x82, 0x25, 0x9a, 0xee, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4e, 0x44, 0xae, 0x42, 0x60,
    0x82,
];
/// Lo que mide el cierre de un PNG (el bloque `IEND`: largo, nombre y CRC).
const BLOQUE_IEND: usize = 12;
/// Lo que mide cada lámina según su aspecto: (aspecto, ancho, alto).
const MEDIDAS: [(&str, u32, u32); 2] = [("4:5", 1080, 1350), ("9:16", 1080, 1920)];
/// El tema que hace reprobar la lámina 2 del carrusel al juez falso.
const TEMA_DE_RECHAZO: &str = "QA-RECHAZO";
/// La palabra que lleva el titular de la lámina que el juez rechaza.
const PALABRA_DE_RECHAZO: &str = "RECHAZAR";
/// El valor de `FALSO_PUENTE_MODO` que hace que el puente responda siempre «sin cupo».
const MODO_SIN_CUPO: &str = "SIN-CUPO";
/// El texto que cierra las instrucciones de Rig antes del esquema (`prompted_augmentation`, rig-core 0.47.2
/// `src/structured_output.rs:33`).
const ANTES_DEL_ESQUEMA: &str = "fences.\n";

/// Lo que cuentan los tres servicios, el token que exige el puente y si el puente está sin cupo.
struct Registro {
    token: String,
    sin_cupo: bool,
    cuentas: Mutex<BTreeMap<String, u64>>,
}

impl Registro {
    /// Un registro vacío que exige `token` en el puente; con `sin_cupo` el puente niega toda imagen por cupo agotado.
    fn nuevo(token: String, sin_cupo: bool) -> Self {
        Self {
            token,
            sin_cupo,
            cuentas: Mutex::new(BTreeMap::new()),
        }
    }

    /// Suma `n` a la cuenta `clave` y devuelve el total. Un candado envenenado no impide contar.
    fn sumar(&self, clave: &str, n: u64) -> u64 {
        let mut cuentas = match self.cuentas.lock() {
            Ok(c) => c,
            Err(envenenado) => envenenado.into_inner(),
        };
        let total = cuentas.entry(clave.to_owned()).or_insert(0);
        *total += n;
        *total
    }

    /// Suma uno a la cuenta `clave`.
    fn contar(&self, clave: &str) -> u64 {
        self.sumar(clave, 1)
    }

    /// Las cuentas como JSON.
    fn resumen(&self) -> Value {
        let cuentas = match self.cuentas.lock() {
            Ok(c) => c,
            Err(envenenado) => envenenado.into_inner(),
        };
        json!(*cuentas)
    }

    /// Un PNG válido distinto en cada llamada: el de 1x1 con un bloque `tEXt` con el número de llamada antes del cierre.
    fn png_unico(&self) -> Vec<u8> {
        let numero = self.contar("png.generados");
        let mut dato = b"n\0".to_vec();
        dato.extend_from_slice(numero.to_string().as_bytes());
        let mut bloque = u32::try_from(dato.len()).unwrap_or(0).to_be_bytes().to_vec();
        bloque.extend_from_slice(b"tEXt");
        bloque.extend_from_slice(&dato);
        bloque.extend_from_slice(&crc32(&bloque[4..]).to_be_bytes());
        let corte = PNG_1X1.len() - BLOQUE_IEND;
        let mut png = PNG_1X1[..corte].to_vec();
        png.extend_from_slice(&bloque);
        png.extend_from_slice(&PNG_1X1[corte..]);
        png
    }

    /// Un PNG único en base64.
    fn png_en_base64(&self) -> String {
        STANDARD.encode(self.png_unico())
    }
}

/// El CRC-32 de un bloque PNG (polinomio reflejado `0xEDB88320`, como pide la especificación de PNG).
fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = u32::MAX;
    for byte in bytes {
        crc ^= u32::from(*byte);
        for _ in 0..8 {
            crc = if crc & 1 == 1 {
                (crc >> 1) ^ 0xEDB8_8320
            } else {
                crc >> 1
            };
        }
    }
    !crc
}

/// Una respuesta JSON con su estado.
fn json_con_estado(estado: StatusCode, cuerpo: &Value) -> Response {
    (estado, [("content-type", "application/json")], cuerpo.to_string()).into_response()
}

/// Un error del puente: `{"error":{"code","message"}}` (`server.cjs:154` del puente real).
fn error_del_puente(estado: StatusCode, codigo: &str) -> Response {
    json_con_estado(
        estado,
        &json!({"error": {"code": codigo, "message": "pedido falso rechazado"}}),
    )
}

/// `GET /_resumen` de cualquiera de los tres servicios.
async fn resumen(State(registro): State<Arc<Registro>>) -> Response {
    json_con_estado(StatusCode::OK, &registro.resumen())
}

/// El puente de imágenes: comprueba el token y la forma del pedido y devuelve un PNG en `image_generation_call`. En modo
/// `SIN-CUPO` ([`MODO_SIN_CUPO`]) un pedido válido recibe `429 image_plan_limit` (el cliente de `src/puente.rs` lo traduce a
/// «sin cupo») y no se pinta nada; el token y la forma se revisan igual, como en el puente real.
async fn imagen_del_puente(
    State(registro): State<Arc<Registro>>,
    cabeceras: HeaderMap,
    cuerpo: String,
) -> Response {
    let token = cabeceras.get("x-renaser-token").and_then(|v| v.to_str().ok());
    if token != Some(registro.token.as_str()) {
        registro.contar("puente.sin_token");
        return error_del_puente(StatusCode::UNAUTHORIZED, "unauthorized");
    }
    let Ok(pedido) = serde_json::from_str::<Value>(&cuerpo) else {
        registro.contar("puente.mal_pedido");
        return error_del_puente(StatusCode::BAD_REQUEST, "invalid_request");
    };
    let herramienta = &pedido["tools"][0];
    let partes = pedido["input"][0]["content"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    let tamano = herramienta["size"].as_str().unwrap_or_default();
    let forma_ok = herramienta["type"] == "image_generation"
        && herramienta["model"] == "gpt-image-2"
        && herramienta["output_format"] == "png"
        && partes.first().is_some_and(|p| p["type"] == "input_text")
        && tamano
            .split_once('x')
            .is_some_and(|(a, b)| a.parse::<u32>().is_ok() && b.parse::<u32>().is_ok());
    if !forma_ok {
        registro.contar("puente.mal_pedido");
        return error_del_puente(StatusCode::BAD_REQUEST, "invalid_request");
    }
    if registro.sin_cupo {
        registro.contar("puente.sin_cupo");
        return error_del_puente(StatusCode::TOO_MANY_REQUESTS, "image_plan_limit");
    }
    registro.contar("puente.imagenes");
    registro.contar(&format!("puente.tamano.{tamano}"));
    if partes.iter().any(|p| p["type"] == "input_image") {
        registro.contar("puente.con_referencia");
    }
    json_con_estado(
        StatusCode::OK,
        &json!({
            "output": [{"type": "image_generation_call", "result": registro.png_en_base64()}],
            "usage": {"input_tokens": 12, "output_tokens": 34},
        }),
    )
}

/// `POST /render`: una lámina PNG por cada lámina de plantilla de la campaña (1080x1350).
async fn render_plantillas(State(registro): State<Arc<Registro>>, cuerpo: String) -> Response {
    let Ok(pedido) = serde_json::from_str::<Value>(&cuerpo) else {
        return json_con_estado(
            StatusCode::BAD_REQUEST,
            &json!({"ok": false, "errors": ["no es JSON"]}),
        );
    };
    let laminas = pedido["campaign"]["slides"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    if laminas.is_empty() || pedido["campaign"]["brand"].as_str().is_none() {
        return json_con_estado(
            StatusCode::BAD_REQUEST,
            &json!({"ok": false, "errors": ["la campaña necesita marca y láminas"]}),
        );
    }
    registro.contar("render.pedidos");
    registro.sumar("render.laminas", u64::try_from(laminas.len()).unwrap_or(0));
    let salida: Vec<Value> = (1..=laminas.len())
        .map(|n| json!({"n": n, "png_base64": registro.png_en_base64()}))
        .collect();
    json_con_estado(
        StatusCode::OK,
        &json!({"ok": true, "width": 1080, "height": 1350, "slides": salida, "issues": []}),
    )
}

/// `POST /cards`: una lámina por tarjeta del flyer, del tamaño de su aspecto (4:5 o 9:16). Exige los datos críticos.
async fn render_flyer(State(registro): State<Arc<Registro>>, cuerpo: String) -> Response {
    let Ok(pedido) = serde_json::from_str::<Value>(&cuerpo) else {
        return json_con_estado(
            StatusCode::BAD_REQUEST,
            &json!({"ok": false, "errors": ["no es JSON"]}),
        );
    };
    let tarjetas = pedido["cards"].as_array().cloned().unwrap_or_default();
    let medida = |t: &Value| MEDIDAS.iter().find(|(a, _, _)| t["aspect"] == *a);
    if tarjetas.is_empty() || tarjetas.iter().any(|t| medida(t).is_none()) {
        return json_con_estado(
            StatusCode::BAD_REQUEST,
            &json!({"ok": false, "errors": ["cada tarjeta necesita un aspecto 4:5 o 9:16"]}),
        );
    }
    registro.contar("cards.pedidos");
    let mut salida = Vec::new();
    for tarjeta in &tarjetas {
        let Some((aspecto, ancho, alto)) = medida(tarjeta) else {
            continue;
        };
        registro.contar(&format!("cards.{aspecto}"));
        if tarjeta["critical"].as_array().is_some_and(|d| !d.is_empty()) {
            registro.contar("cards.con_datos_criticos");
        }
        salida.push(json!({
            "n": tarjeta["n"], "width": ancho, "height": alto, "png_base64": registro.png_en_base64(), "ok": true,
        }));
    }
    json_con_estado(
        StatusCode::OK,
        &json!({"ok": true, "slides": salida, "issues": []}),
    )
}

/// Qué prompt del arnés es, reconocido por el esquema que Rig agrega a sus instrucciones.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Prompt {
    Fuente,
    Carrusel,
    Plantillas,
    Post,
    Flyer,
    JuezDeLamina,
    JuezDeFlyer,
    /// El plan de edición de un video de Studios (spec 041).
    PlanDeVideo,
}

impl Prompt {
    /// El nombre con el que se cuenta.
    fn nombre(self) -> &'static str {
        match self {
            Self::Fuente => "fuente",
            Self::Carrusel => "carrusel",
            Self::Plantillas => "plantillas",
            Self::Post => "post",
            Self::Flyer => "flyer",
            Self::JuezDeLamina => "juez_lamina",
            Self::JuezDeFlyer => "juez_flyer",
            Self::PlanDeVideo => "plan_video",
        }
    }

    /// Reconoce el prompt por las propiedades de su esquema; `None` si no es ninguno de los del arnés.
    fn reconocer(esquema: &Value) -> Option<Self> {
        let tiene = |v: &Value, clave: &str| v["properties"].get(clave).is_some();
        if tiene(esquema, "cortes") {
            Some(Self::PlanDeVideo)
        } else if tiene(esquema, "alternatives") {
            Some(Self::Fuente)
        } else if tiene(esquema, "transcription") {
            Some(Self::JuezDeLamina)
        } else if tiene(esquema, "safe_zone_ok") {
            Some(Self::JuezDeFlyer)
        } else if tiene(esquema, "family") {
            Some(Self::Plantillas)
        } else if tiene(esquema, "options") {
            Some(Self::Post)
        } else if tiene(esquema, "publications") {
            let publicacion = &esquema["properties"]["publications"]["items"];
            if tiene(publicacion, "slides") {
                Some(Self::Carrusel)
            } else if tiene(publicacion, "kicker") {
                Some(Self::Flyer)
            } else {
                None
            }
        } else {
            None
        }
    }
}

/// La entrada del agente de Studios (el JSON con `materiales`) dentro de los textos del pedido; `None` si no viene.
fn entrada_de_video(textos: &[String]) -> Option<Value> {
    textos.iter().find_map(|t| {
        let (i, f) = (t.find('{')?, t.rfind('}')?);
        serde_json::from_str::<Value>(&t[i..=f])
            .ok()
            .filter(|v| v["materiales"].is_array())
    })
}

/// El plan de un video de Studios a partir de la entrada del agente: dos cortes del primer material, el gancho primero, que suman la
/// duración pedida si el material alcanza (con 5 segundos de salto entre los dos, o menos si no sobra); con subtítulos salvo que la orden diga `SIN-SUBTITULOS`. Sin entrada válida,
/// un plan vacío.
fn plan_de_video(entrada: Option<&Value>) -> Value {
    let Some(m) = entrada.and_then(|e| e["materiales"].get(0)) else {
        return json!({"titulo": "Sin material", "con_subtitulos": false, "cortes": []});
    };
    let duracion = m["duracion_ms"].as_u64().unwrap_or(0);
    let pedida = entrada.and_then(|e| e["duracion_ms"].as_u64()).unwrap_or(30_000);
    let mitad = pedida / 2;
    let salto = duracion.saturating_sub(pedida).min(5_000);
    let corte = |inicio: u64, fin: u64, gancho: bool| json!({"material": m["id"], "inicio_ms": inicio, "fin_ms": fin.min(duracion), "es_gancho": gancho});
    // Un material más corto que la mitad pedida solo da para el gancho.
    let mut cortes = vec![corte(0, mitad, true)];
    if mitad + salto < duracion {
        cortes.push(corte(mitad + salto, pedida + salto, false));
    }
    let con_subtitulos =
        !entrada.is_some_and(|e| e["orden"].as_str().is_some_and(|o| o.contains("SIN-SUBTITULOS")));
    json!({"titulo": "Plan de prueba E2E", "con_subtitulos": con_subtitulos, "cortes": cortes})
}

/// El esquema JSON que Rig agrega al final de las instrucciones (la última línea, después de [`ANTES_DEL_ESQUEMA`]).
fn esquema_de(instrucciones: &str) -> Option<Value> {
    let (_, esquema) = instrucciones.rsplit_once(ANTES_DEL_ESQUEMA)?;
    serde_json::from_str(esquema.trim()).ok()
}

/// Reúne los textos de entrada (`input_text`) de un pedido de Codex.
fn textos_de_entrada(valor: &Value, salida: &mut Vec<String>) {
    match valor {
        Value::Object(o) => {
            if o.get("type").and_then(Value::as_str) == Some("input_text")
                && let Some(t) = o.get("text").and_then(Value::as_str)
            {
                salida.push(t.to_owned());
            }
            o.values().for_each(|v| textos_de_entrada(v, salida));
        }
        Value::Array(a) => a.iter().for_each(|v| textos_de_entrada(v, salida)),
        _ => {}
    }
}

/// El JSON que va entre `<etiqueta>` y `</etiqueta>` en los textos de entrada, con la primera de las `etiquetas` que esté (el
/// arnés usa `encargo` para redactar, `investigacion` para elegir la fuente y `esperado` para el juez); `Null` si ninguna.
fn encargo_de(textos: &[String], etiquetas: &[&str]) -> Value {
    etiquetas
        .iter()
        .find_map(|nombre| {
            let (abre, cierra) = (format!("<{nombre}>"), format!("</{nombre}>"));
            textos.iter().find_map(|t| {
                let (_, resto) = t.split_once(&abre)?;
                let (json, _) = resto.split_once(&cierra)?;
                serde_json::from_str(json.trim()).ok()
            })
        })
        .unwrap_or(Value::Null)
}

/// Un valor de un tipo JSON sencillo para rellenar lo que el patrón no dice: texto vacío, 0, `false`, lista vacía.
fn rellenar(esquema: &Value, dado: Option<&Value>) -> Value {
    if let Some(opciones) = esquema.get("enum").and_then(Value::as_array) {
        return dado
            .filter(|d| opciones.contains(d))
            .or(opciones.first())
            .cloned()
            .unwrap_or(Value::Null);
    }
    match esquema.get("type") {
        Some(Value::Array(_)) => dado.cloned().unwrap_or(Value::Null),
        Some(Value::String(tipo)) => match tipo.as_str() {
            "object" => {
                let mut salida = Map::new();
                if let Some(propiedades) = esquema.get("properties").and_then(Value::as_object) {
                    for (nombre, sub) in propiedades {
                        salida.insert(nombre.clone(), rellenar(sub, dado.and_then(|d| d.get(nombre))));
                    }
                }
                Value::Object(salida)
            }
            "array" => match (dado, esquema.get("items")) {
                (Some(Value::Array(elementos)), Some(items)) => {
                    Value::Array(elementos.iter().map(|e| rellenar(items, Some(e))).collect())
                }
                _ => json!([]),
            },
            "string" => dado
                .filter(|d| d.is_string())
                .cloned()
                .unwrap_or_else(|| json!("")),
            "integer" | "number" => dado
                .filter(|d| d.is_number())
                .cloned()
                .unwrap_or_else(|| json!(0)),
            "boolean" => dado
                .filter(|d| d.is_boolean())
                .cloned()
                .unwrap_or(Value::Bool(false)),
            _ => Value::Null,
        },
        _ => dado.cloned().unwrap_or(Value::Null),
    }
}

/// Un texto del encargo, o vacío.
fn texto_de<'a>(v: &'a Value, clave: &str) -> &'a str {
    v.get(clave).and_then(Value::as_str).unwrap_or_default()
}

/// Los hashtags del modelo: uno de relleno, el de la marca repetido en minúsculas (para que el código lo deduplique) y
/// cuatro más de los que caben, así el tope de la red tiene que cortar.
fn hashtags_del_modelo(encargo: &Value) -> Vec<String> {
    let tope = encargo["tope_de_hashtags"].as_u64().unwrap_or(5);
    let mut lista = vec![
        "#Precios".to_owned(),
        texto_de(encargo, "hashtag_de_la_marca").to_lowercase(),
    ];
    lista.extend((1..=tope + 4).map(|i| format!("#Etiqueta{i}")));
    lista
}

/// La primera frase de un pasaje (o sus primeros 120 caracteres si no tiene punto): una cita literal que sí está en él.
fn primera_frase(texto: &str) -> String {
    let frase = texto.split('.').next().unwrap_or(texto).trim();
    let largo = frase.chars().count();
    if largo > 20 {
        frase.to_owned()
    } else {
        texto.chars().take(120).collect()
    }
}

/// La cita de la fuente que dice usar el redactor, copiada tal cual de la investigación del encargo.
fn fuente_citada(encargo: &Value) -> Value {
    let inv = &encargo["investigacion"];
    json!({
        "source_id": inv["fuente"]["source_id"], "title": inv["fuente"]["titulo"],
        "fragment": inv["fragmento_literal"], "use": "cita_literal",
    })
}

/// Lo que dice el modelo según el prompt: solo los campos que importan; el resto lo rellena [`rellenar`].
fn respuesta_de(prompt: Prompt, encargo: &Value, esperado: &Value) -> Value {
    let tema = texto_de(encargo, "tema");
    let hashtags = hashtags_del_modelo(encargo);
    match prompt {
        Prompt::Fuente => {
            let f = &encargo["fragmentos"][0];
            json!({
                "idea": "Fijar el precio por el valor que entregas", "why": "Responde la duda del tema",
                "source_id": f["source_id"], "fragment": primera_frase(texto_de(f, "texto")),
                "coverage": "alta", "angles": ["Precio y valor"], "course_phase": "inicio",
            })
        }
        Prompt::Carrusel => {
            let rechazo = tema.contains(TEMA_DE_RECHAZO);
            let laminas: Vec<Value> = (1..=4)
                .map(|n| {
                    let titular = if rechazo && n == 2 {
                        format!("{PALABRA_DE_RECHAZO} esta lámina de prueba")
                    } else {
                        format!("Idea {n} para fijar tu precio")
                    };
                    json!({"n": n, "headline": titular, "support": "Cobra por el valor, no por las horas",
                        "visual": "Escena ilustrada de una mesa de trabajo", "with_person": false})
                })
                .collect();
            json!({"publications": [{
                "label": "A", "hook": "Tu precio dice quién eres", "cta": "Guárdalo para tu próxima propuesta",
                "caption": format!("Cuatro ideas para fijar tu precio con seguridad. {tema}"),
                "hashtags": hashtags, "slides": laminas, "source": fuente_citada(encargo),
            }]})
        }
        Prompt::Plantillas => {
            let mut laminas =
                vec![json!({"type": "levels-cover", "title": tema, "subtitle": "Tres niveles de precio"})];
            laminas.extend((1..=3).map(|n| {
                json!({"type": "level", "number": n, "text": format!("Nivel {n}"), "detail": "Qué cambia en tu oferta"})
            }));
            json!({
                "family": "niveles", "title": tema, "slides": laminas, "hook": "Tu precio dice quién eres",
                "cta": "Guárdalo", "caption": format!("Tres niveles para ordenar tu oferta. {tema}"),
                "hashtags": hashtags, "source": fuente_citada(encargo),
            })
        }
        Prompt::Post => json!({"options": [{
            "label": "A", "concept": tema, "visual_brief": "Una mesa de trabajo con luz cálida y una libreta",
            "variants": [{
                "platform": encargo["platforms"][0], "hook": "Tu precio dice quién eres", "cta": "Cuéntanos tu caso",
                "caption": format!("Un precio claro vale más que un descuento. {tema}"), "hashtags": hashtags,
            }],
        }]}),
        Prompt::Flyer => {
            let e = &encargo["evento"];
            let caption = format!(
                "{}. {} a las {} en {}. Precio: {}.",
                texto_de(e, "titulo"),
                texto_de(e, "fecha"),
                texto_de(e, "hora"),
                texto_de(e, "lugar"),
                texto_de(e, "precio"),
            );
            json!({"publications": [{
                "label": "A", "kicker": "Taller en vivo", "subtitle": "Aprende a fijar tu precio",
                "bullets": ["Modelo de costos", "Casos reales", "Plantilla incluida"], "cta_text": "Inscríbete",
                "visual": "Una sala de taller luminosa", "hook": "Cupos limitados", "cta": "Reserva tu lugar",
                "caption": caption, "hashtags": hashtags,
            }]})
        }
        Prompt::JuezDeLamina => {
            let rechaza = texto_de(esperado, "titular").contains(PALABRA_DE_RECHAZO);
            if rechaza {
                json!({"transcription": texto_de(esperado, "titular"), "text_matches": false,
                    "spelling_errors": ["ortografía del titular"], "numbering_ok": true, "palette_ok": true,
                    "verdict": "fail", "fix_instructions": "Corrige la ortografía del titular.",
                    "identity_match": "no_aplica", "design_match": "no_aplica"})
            } else {
                json!({"transcription": texto_de(esperado, "titular"), "text_matches": true, "numbering_ok": true,
                    "palette_ok": true, "verdict": "pass", "identity_match": "no_aplica", "design_match": "no_aplica"})
            }
        }
        Prompt::PlanDeVideo => encargo.clone(),
        Prompt::JuezDeFlyer => {
            let leidos: Vec<Value> = esperado["datos_criticos"]
                .as_array()
                .map(|d| {
                    d.iter()
                        .map(|x| json!({"field": x["field"], "found": x["value"]}))
                        .collect()
                })
                .unwrap_or_default();
            json!({"critical_data": leidos, "texts_ok": true, "safe_zone_ok": true, "palette_ok": true,
                "verdict": "pass", "identity_match": "no_aplica"})
        }
    }
}

/// La respuesta de Codex: un flujo SSE con un solo `response.completed` que lleva `texto` (formato de la prueba de
/// `ia-outbound/tests/rig_texto.rs`).
fn sse_completado(texto: &str) -> Response {
    let respuesta = json!({
        "id": "resp_falsa", "object": "response", "created_at": 0, "status": "completed", "model": "gpt-6.2-sol",
        "output": [{"type": "message", "id": "msg_falso", "role": "assistant", "status": "completed",
            "content": [{"type": "output_text", "text": texto, "annotations": []}]}],
        "usage": {"input_tokens": 100, "output_tokens": 50, "total_tokens": 150},
    });
    let evento = json!({"type": "response.completed", "sequence_number": 1, "response": respuesta});
    (
        [("content-type", "text/event-stream")],
        format!("event: response.completed\ndata: {evento}\n\n"),
    )
        .into_response()
}

/// El backend de texto: reconoce el prompt, arma su JSON con [`respuesta_de`], lo completa con [`rellenar`] y lo entrega.
/// Un pedido que no es de ningún prompt del arnés es un 400 que queda contado en `texto.desconocido`.
async fn texto(State(registro): State<Arc<Registro>>, cuerpo: String) -> Response {
    let pedido: Value = serde_json::from_str(&cuerpo).unwrap_or(Value::Null);
    let esquema = esquema_de(pedido["instructions"].as_str().unwrap_or_default());
    let Some((prompt, esquema)) = esquema.and_then(|e| Prompt::reconocer(&e).map(|p| (p, e))) else {
        registro.contar("texto.desconocido");
        return json_con_estado(
            StatusCode::BAD_REQUEST,
            &json!({"error": {"message": "prompt desconocido"}}),
        );
    };
    let mut entradas = Vec::new();
    textos_de_entrada(&pedido["input"], &mut entradas);
    let encargo = if prompt == Prompt::PlanDeVideo {
        let entrada = entrada_de_video(&entradas);
        // Lo que la persona escribió al devolver llega como `correccion`: se cuenta por su texto para que el E2E lo compruebe.
        if let Some(nota) = entrada.as_ref().and_then(|e| e["correccion"].as_str()) {
            registro.contar(&format!("texto.plan_video.correccion={nota}"));
        }
        plan_de_video(entrada.as_ref())
    } else {
        encargo_de(&entradas, &["encargo", "investigacion"])
    };
    let esperado = encargo_de(&entradas, &["esperado"]);
    let respuesta = respuesta_de(prompt, &encargo, &esperado);
    registro.contar(&format!("texto.{}", prompt.nombre()));
    // Solo cuenta las marcas de las fuentes de prueba. Nunca guarda el texto recibido.
    if prompt == Prompt::Fuente {
        for (marca, contador) in [
            ("e2e:privada-", "texto.con_fuente_privada"),
            ("e2e:permitida-", "texto.con_fuente_permitida"),
        ] {
            if entradas.iter().any(|entrada| entrada.contains(marca)) {
                registro.contar(contador);
            }
        }
    }
    if prompt == Prompt::JuezDeLamina && respuesta["verdict"] == "fail" {
        registro.contar("texto.juez_lamina.rechazos");
    }
    sse_completado(&rellenar(&esquema, Some(&respuesta)).to_string())
}

/// `POST /v1/embeddings`: si `FALSO_EMBEDDINGS_CLAVE` está puesta, exige esa clave; responde un vector por texto de `input`
/// con su `usage`, como OpenAI. Cuenta los pedidos y los textos.
async fn embeddings(State(registro): State<Arc<Registro>>, cabeceras: HeaderMap, cuerpo: String) -> Response {
    let esperada = std::env::var("FALSO_EMBEDDINGS_CLAVE").unwrap_or_default();
    let dada = cabeceras
        .get("authorization")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .unwrap_or_default();
    if dada.is_empty() || (!esperada.is_empty() && dada != esperada) {
        registro.contar("embeddings.sin_clave");
        return json_con_estado(
            StatusCode::UNAUTHORIZED,
            &json!({"error": {"message": "clave inválida", "code": "invalid_api_key"}}),
        );
    }
    let Ok(pedido) = serde_json::from_str::<Value>(&cuerpo) else {
        registro.contar("embeddings.mal_pedido");
        return json_con_estado(
            StatusCode::BAD_REQUEST,
            &json!({"error": {"message": "JSON roto"}}),
        );
    };
    let textos: Vec<String> = pedido["input"]
        .as_array()
        .map(|a| a.iter().filter_map(|t| t.as_str().map(str::to_owned)).collect())
        .unwrap_or_default();
    registro.contar("embeddings.pedidos");
    registro.sumar(
        "embeddings.textos",
        u64::try_from(textos.len()).unwrap_or(u64::MAX),
    );
    let datos: Vec<Value> = textos
        .iter()
        .enumerate()
        .map(|(i, t)| json!({"object": "embedding", "index": i, "embedding": vector_de(t).valores()}))
        .collect();
    let tokens = textos.iter().map(|t| t.split_whitespace().count()).sum::<usize>();
    json_con_estado(
        StatusCode::OK,
        &json!({"object": "list", "data": datos, "model": pedido["model"],
                "usage": {"prompt_tokens": tokens, "total_tokens": tokens}}),
    )
}

/// Un servicio con sus rutas y su `GET /_resumen`.
fn con_resumen(rutas: Router<Arc<Registro>>, registro: &Arc<Registro>) -> Router {
    rutas
        .route("/_resumen", get(resumen))
        .with_state(Arc::clone(registro))
}

/// Abre un puerto libre en `127.0.0.1`.
async fn puerto() -> Result<tokio::net::TcpListener, std::io::Error> {
    tokio::net::TcpListener::bind("127.0.0.1:0").await
}

/// Levanta los cuatro servicios, imprime sus direcciones y atiende hasta que el proceso termine. El token del puente viene de
/// `FALSO_PUENTE_TOKEN`: el E2E lo genera y es el mismo que le da al servicio real. `FALSO_PUENTE_MODO` es opcional: vacío es
/// el puente normal, `SIN-CUPO` lo deja sin cupo (ver [`imagen_del_puente`]) y cualquier otro valor es un error.
#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let token = std::env::var("FALSO_PUENTE_TOKEN").unwrap_or_default();
    if token.trim().is_empty() {
        return Err("falta FALSO_PUENTE_TOKEN".into());
    }
    let modo = std::env::var("FALSO_PUENTE_MODO").unwrap_or_default();
    if !modo.is_empty() && modo != MODO_SIN_CUPO {
        return Err(format!("FALSO_PUENTE_MODO desconocido: «{modo}» (solo vale {MODO_SIN_CUPO})").into());
    }
    let registro = Arc::new(Registro::nuevo(token, modo == MODO_SIN_CUPO));
    let puente = con_resumen(
        Router::new().route("/v1/images/responses", post(imagen_del_puente)),
        &registro,
    );
    let render = con_resumen(
        Router::new()
            .route("/render", post(render_plantillas))
            .route("/cards", post(render_flyer))
            .route("/health", get(|| async { StatusCode::OK })),
        &registro,
    );
    let texto = con_resumen(Router::new().fallback(texto), &registro);
    let vectores = con_resumen(Router::new().route("/v1/embeddings", post(embeddings)), &registro);
    let (a, b, c, d) = (puerto().await?, puerto().await?, puerto().await?, puerto().await?);
    println!("puente=http://{}", a.local_addr()?);
    println!("render=http://{}", b.local_addr()?);
    println!("texto=http://{}", c.local_addr()?);
    println!("embeddings=http://{}", d.local_addr()?);
    tokio::try_join!(
        async move { axum::serve(a, puente).await },
        async move { axum::serve(b, render).await },
        async move { axum::serve(c, texto).await },
        async move { axum::serve(d, vectores).await },
    )?;
    Ok(())
}
