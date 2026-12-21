//! El contrato OpenAPI (`docs/api/openapi.json`) y el código no se separan (specs/005-openapi-swagger-zap, requisitos
//! 2 y 3): cada operación del contrato existe en el servicio, cada `.route(` del código está en el contrato y
//! `GET /openapi.json` sirve el mismo archivo sin token. Las que piden el servicio usan la base de prueba como
//! `http.rs` (sin ella se saltan, salvo con `EXIGIR_BD=1`).
#![allow(clippy::unwrap_used)]

mod comun;

use axum::body::Body;
use axum::http::{Method, Request, StatusCode, header};
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use tower::ServiceExt;

/// Un método HTTP en mayúsculas y la ruta tal como se escribe en el contrato y en el código (`/v1/empresas/{id}`).
type Operacion = (String, String);

/// Los métodos que Axum y OpenAPI comparten y que el código de esta API usa.
const METODOS: [&str; 5] = ["get", "post", "put", "patch", "delete"];

/// Un id que no existe: sirve para llenar los `{parametros}` de la ruta sin tocar datos.
const ID_NULO: &str = "00000000-0000-0000-0000-000000000000";

/// Carpeta raíz del repositorio (dos niveles arriba de `apps/api`).
fn raiz() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// El texto de `docs/api/openapi.json`, tal como está en el disco.
fn texto_del_contrato() -> String {
    std::fs::read_to_string(raiz().join("docs/api/openapi.json")).unwrap()
}

/// Las operaciones (método y ruta) que declara el contrato, leídas de su objeto `paths`.
fn operaciones_del_contrato(doc: &Value) -> BTreeSet<Operacion> {
    let mut ops = BTreeSet::new();
    for (ruta, item) in doc["paths"].as_object().unwrap() {
        for metodo in METODOS {
            if item.get(metodo).is_some() {
                ops.insert((metodo.to_uppercase(), ruta.clone()));
            }
        }
    }
    ops
}

/// Las operaciones que declara el código fuente `fuente`: cada `.route("ruta", get(..).post(..))` antes de su bloque de
/// pruebas, sin contar los comentarios. La expresión del método se lee entre los paréntesis de `.route(`.
fn operaciones_del_codigo(fuente: &str) -> BTreeSet<Operacion> {
    let codigo: String = fuente
        .split("#[cfg(test)]")
        .next()
        .unwrap()
        .lines()
        .filter(|l| !l.trim_start().starts_with("//"))
        .collect::<Vec<_>>()
        .join("\n");
    let mut ops = BTreeSet::new();
    let mut resto = codigo.as_str();
    while let Some(i) = resto.find(".route(") {
        let tras = &resto[i + ".route(".len()..];
        let ruta_ini = tras.find('"').unwrap() + 1;
        let ruta_fin = ruta_ini + tras[ruta_ini..].find('"').unwrap();
        let ruta = &tras[ruta_ini..ruta_fin];
        let expresion = &tras[ruta_fin + 1..];
        let fin = cierre_del_parentesis(expresion).unwrap();
        for metodo in METODOS {
            if llama_a(&expresion[..fin], metodo) {
                // En OpenAPI el parámetro conserva el nombre sin el asterisco de captura de Axum.
                ops.insert((metodo.to_uppercase(), ruta.replace("{*", "{")));
            }
        }
        resto = &tras[ruta_fin..];
    }
    ops
}

/// Posición del `)` que cierra el `(` de `.route(`, contando los paréntesis anidados de `texto`.
fn cierre_del_parentesis(texto: &str) -> Option<usize> {
    let mut nivel = 1;
    for (i, c) in texto.char_indices() {
        match c {
            '(' => nivel += 1,
            ')' => {
                nivel -= 1;
                if nivel == 0 {
                    return Some(i);
                }
            }
            _ => {}
        }
    }
    None
}

/// Si `texto` llama a `metodo(`: el nombre completo, no el final de otro (`forget(` no es `get(`).
fn llama_a(texto: &str, metodo: &str) -> bool {
    let patron = format!("{metodo}(");
    texto.match_indices(&patron).any(|(i, _)| {
        texto[..i]
            .chars()
            .next_back()
            .is_none_or(|c| !(c.is_alphanumeric() || c == '_'))
    })
}

/// Todos los `.rs` de `carpeta`, también los de sus subcarpetas (un módulo puede montar sus rutas en un submódulo, como
/// las marcas de `empresas-inbound`).
fn archivos_rs(carpeta: &Path, dentro: &mut Vec<PathBuf>) {
    for entrada in std::fs::read_dir(carpeta).unwrap() {
        let ruta = entrada.unwrap().path();
        if ruta.is_dir() {
            archivos_rs(&ruta, dentro);
        } else if ruta.extension().is_some_and(|e| e == "rs") {
            dentro.push(ruta);
        }
    }
}

/// Las operaciones de todo el código que monta rutas: todo el `src` de los adaptadores de entrada de cada módulo,
/// `salud`/`listo` de plataforma y todo el `src` de `apps/api` (su raíz de composición y las rutas que monta ella misma,
/// como la auditoría, que junta a los módulos).
fn operaciones_de_todo_el_codigo() -> BTreeSet<Operacion> {
    let mut archivos = vec![raiz().join("platform/src/http.rs")];
    archivos_rs(&raiz().join("apps/api/src"), &mut archivos);
    for modulo in std::fs::read_dir(raiz().join("modules")).unwrap() {
        let src = modulo.unwrap().path().join("inbound/src");
        if src.exists() {
            archivos_rs(&src, &mut archivos);
        }
    }
    archivos
        .iter()
        .flat_map(|a| operaciones_del_codigo(&std::fs::read_to_string(a).unwrap()))
        .collect()
}

/// Las de `a` que no están en `b`, escritas para el mensaje de la falla.
fn sobran(a: &BTreeSet<Operacion>, b: &BTreeSet<Operacion>) -> Vec<String> {
    a.difference(b).map(|(m, r)| format!("{m} {r}")).collect()
}

/// La ruta con cada `{parametro}` reemplazado por [`ID_NULO`].
fn con_ids(ruta: &str) -> String {
    let mut fuera = String::new();
    let mut dentro = false;
    for c in ruta.chars() {
        match c {
            '{' => {
                dentro = true;
                fuera.push_str(ID_NULO);
            }
            '}' => dentro = false,
            _ if !dentro => fuera.push(c),
            _ => {}
        }
    }
    fuera
}

/// Los `$ref` del documento que no apuntan a nada, con su ruta de origen.
fn referencias_rotas(doc: &Value) -> Vec<String> {
    fn recorrer(doc: &Value, v: &Value, donde: &str, rotas: &mut Vec<String>) {
        match v {
            Value::Object(m) => {
                if let Some(Value::String(r)) = m.get("$ref")
                    && (!r.starts_with("#/") || doc.pointer(&r[1..]).is_none())
                {
                    rotas.push(format!("{donde}: {r}"));
                }
                for (k, h) in m {
                    recorrer(doc, h, &format!("{donde}/{k}"), rotas);
                }
            }
            Value::Array(a) => {
                for (i, h) in a.iter().enumerate() {
                    recorrer(doc, h, &format!("{donde}/{i}"), rotas);
                }
            }
            _ => {}
        }
    }
    let mut rotas = Vec::new();
    recorrer(doc, doc, "", &mut rotas);
    rotas
}

/// Los `{parametros}` de la ruta de cada operación que no están declarados como `in: path`, ni en la operación ni en la
/// ruta (resolviendo sus `$ref`).
fn parametros_sin_declarar(doc: &Value) -> Vec<String> {
    let nombres = |lista: Option<&Value>| -> Vec<String> {
        lista
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|p| {
                let p = match p["$ref"].as_str() {
                    Some(r) => doc.pointer(&r[1..])?,
                    None => p,
                };
                (p["in"] == "path").then(|| p["name"].as_str().unwrap().to_owned())
            })
            .collect()
    };
    let mut faltan = Vec::new();
    for (ruta, item) in doc["paths"].as_object().unwrap() {
        for metodo in METODOS {
            let Some(op) = item.get(metodo) else { continue };
            let mut declarados = nombres(op.get("parameters"));
            declarados.extend(nombres(item.get("parameters")));
            for tramo in ruta.split('/') {
                if let Some(n) = tramo.strip_prefix('{').and_then(|t| t.strip_suffix('}'))
                    && !declarados.iter().any(|d| d == n)
                {
                    faltan.push(format!("{} {ruta}: {{{n}}}", metodo.to_uppercase()));
                }
            }
        }
    }
    faltan
}

/// Un pedido sin token a la aplicación: su estado y su cuerpo en bytes.
async fn pedir_sin_token(
    app: &axum::Router,
    metodo: &str,
    ruta: &str,
) -> (StatusCode, Option<String>, Vec<u8>) {
    let req = Request::builder()
        .method(Method::from_bytes(metodo.as_bytes()).unwrap())
        .uri(ruta)
        .body(Body::empty())
        .unwrap();
    let r = app.clone().oneshot(req).await.unwrap();
    let estado = r.status();
    let tipo = r
        .headers()
        .get(header::CONTENT_TYPE)
        .map(|v| v.to_str().unwrap().to_owned());
    let cuerpo = axum::body::to_bytes(r.into_body(), 1 << 20).await.unwrap();
    (estado, tipo, cuerpo.to_vec())
}

#[test]
fn el_contrato_es_openapi_3_1_con_referencias_y_parametros_completos() {
    let doc: Value = serde_json::from_str(&texto_del_contrato()).unwrap();
    assert_eq!(doc["openapi"], "3.1.0");
    assert_eq!(referencias_rotas(&doc), Vec::<String>::new());
    assert_eq!(parametros_sin_declarar(&doc), Vec::<String>::new());
    // Cada operación tiene un operationId y no se repite.
    let ids: Vec<&str> = doc["paths"]
        .as_object()
        .unwrap()
        .values()
        .flat_map(|item| METODOS.iter().filter_map(|m| item.get(m)))
        .map(|op| op["operationId"].as_str().unwrap())
        .collect();
    assert_eq!(ids.iter().collect::<BTreeSet<_>>().len(), ids.len());
}

#[test]
fn cada_ruta_del_codigo_esta_en_el_contrato_y_al_reves() {
    let doc: Value = serde_json::from_str(&texto_del_contrato()).unwrap();
    let contrato = operaciones_del_contrato(&doc);
    let codigo = operaciones_de_todo_el_codigo();
    assert!(
        codigo.len() >= 16,
        "se esperaban 16 operaciones y se leyeron {codigo:?}"
    );
    assert_eq!(
        sobran(&codigo, &contrato),
        Vec::<String>::new(),
        "rutas del código que faltan en el contrato"
    );
    assert_eq!(
        sobran(&contrato, &codigo),
        Vec::<String>::new(),
        "operaciones del contrato que el código no monta"
    );
}

#[test]
fn el_lector_de_rutas_ve_los_metodos_y_se_entera_de_lo_que_falta() {
    let fuente = r#"
        // .route("/comentario", get(x))
        Router::new()
            .route("/a/{id}", post(crear::<C>).get(ver::<C>))
            .route("/b", forget(x).patch(|| async { (1, 2) }))
        #[cfg(test)]
        .route("/de-prueba", get(x))"#;
    let ops = operaciones_del_codigo(fuente);
    let esperadas: BTreeSet<Operacion> = [("POST", "/a/{id}"), ("GET", "/a/{id}"), ("PATCH", "/b")]
        .into_iter()
        .map(|(m, r)| (m.to_owned(), r.to_owned()))
        .collect();
    assert_eq!(ops, esperadas);
    // Un contrato al que le falta una operación se nota.
    let mut contrato = esperadas.clone();
    contrato.remove(&("PATCH".to_owned(), "/b".to_owned()));
    assert_eq!(sobran(&ops, &contrato), vec!["PATCH /b".to_owned()]);
}

#[test]
fn una_referencia_rota_o_un_parametro_sin_declarar_se_detectan() {
    let doc = json!({
        "paths": {"/x/{id}": {"get": {"responses": {"404": {"$ref": "#/components/responses/NoHay"}}}}},
        "components": {"responses": {}}
    });
    assert_eq!(referencias_rotas(&doc).len(), 1);
    assert_eq!(
        parametros_sin_declarar(&doc),
        vec!["GET /x/{id}: {id}".to_owned()]
    );
}

#[tokio::test]
async fn cada_operacion_del_contrato_existe_en_el_servicio() {
    let Some((app, _)) = comun::app().await else {
        return;
    };
    let doc: Value = serde_json::from_str(&texto_del_contrato()).unwrap();
    for (metodo, ruta) in operaciones_del_contrato(&doc) {
        let op = &doc["paths"][&ruta][metodo.to_lowercase()];
        // `security: []` en la operación = no pide token; si no, hereda la del documento (bearer).
        let publica = op["security"].as_array().is_some_and(Vec::is_empty);
        let (estado, _, _) = pedir_sin_token(&app, &metodo, &con_ids(&ruta)).await;
        if ruta == "/webhooks/meta" {
            // La ruta no usa Keycloak. Sin reto o firma propios del proveedor debe rechazar la petición.
            assert!(publica && op["responses"].get(estado.as_str()).is_some());
            let rechazo = if metodo == "GET" {
                StatusCode::FORBIDDEN
            } else {
                StatusCode::UNAUTHORIZED
            };
            assert_eq!(estado, rechazo, "{metodo} {ruta} sin credencial del proveedor");
        } else if publica {
            // Las públicas de la landing (spec 024) y de la página de pago (spec 029) responden 404 a un código que no existe (el id nulo no es un código):
            // basta que el estado esté declarado y no sea 401. Las demás públicas responden 2xx.
            let con_codigo = ruta.starts_with("/l/") || ruta.starts_with("/v1/pagar/");
            assert!(
                op["responses"].get(estado.as_str()).is_some()
                    && (estado.is_success() || (con_codigo && estado != StatusCode::UNAUTHORIZED)),
                "{metodo} {ruta} sin token respondió {estado}: el contrato la declara pública"
            );
        } else {
            assert_eq!(estado, StatusCode::UNAUTHORIZED, "{metodo} {ruta} sin token");
        }
    }
}

#[tokio::test]
async fn openapi_json_se_sirve_sin_token_y_es_el_mismo_archivo() {
    let Some((app, _)) = comun::app().await else {
        return;
    };
    let (estado, tipo, cuerpo) = pedir_sin_token(&app, "GET", "/openapi.json").await;
    assert_eq!(estado, StatusCode::OK);
    assert_eq!(tipo.as_deref(), Some("application/json"));
    assert_eq!(String::from_utf8(cuerpo).unwrap(), texto_del_contrato());
}

/// Los métodos que el preflight de CORS permite a un origen de la lista, con un router vacío (no hace falta la base).
async fn metodos_permitidos_por_cors() -> BTreeSet<String> {
    let origen = "http://localhost:3000";
    let app = plataforma::http::con_cors(axum::Router::new(), &[origen.parse().unwrap()]);
    let pedido = Request::builder()
        .method(Method::OPTIONS)
        .uri("/v1/yo")
        .header(header::ORIGIN, origen)
        .header(header::ACCESS_CONTROL_REQUEST_METHOD, "GET")
        .body(Body::empty())
        .unwrap();
    let r = app.oneshot(pedido).await.unwrap();
    r.headers()[header::ACCESS_CONTROL_ALLOW_METHODS]
        .to_str()
        .unwrap()
        .split(',')
        .map(|m| m.trim().to_owned())
        .collect()
}

// Aceptación: 008-R1 — el navegador puede usar todos los métodos del contrato (issue #57).
// Seguridad: y ninguno más: CORS no abre un método que la API no tiene.
#[tokio::test]
async fn cors_permite_justo_los_metodos_del_contrato() {
    let doc: Value = serde_json::from_str(&texto_del_contrato()).unwrap();
    let del_contrato: BTreeSet<String> = operaciones_del_contrato(&doc)
        .into_iter()
        .map(|(m, _)| m)
        .collect();
    assert_eq!(metodos_permitidos_por_cors().await, del_contrato);
}
