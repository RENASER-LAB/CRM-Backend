//! Doble HTTP de 036 para el cuestionario de prueba de campañas. No abre un navegador ni toca datos de clientes.
use axum::{Json, Router, routing::post};
use image::{DynamicImage, ImageFormat};
use serde_json::{Value, json};
use std::io::Cursor;
use uuid::Uuid;

/// Simula la secuencia observada del cuestionario de dos pasos, incluido el reintento con otro identificador.
fn flujo(c: &Value, base: &str) -> Value {
    let id = &c["id"];
    let mut caso = json!({"id":id,"destino":base,"envios":[],"eventos":[],"casilla":{"paso":1,"marcada":false,"obligatoria":true,"avanzo_sin_aceptar":false,"guardo_sin_aceptar":false},
        "activos":0,"aviso":true,"pagos":0,"avisos":[]});
    if id == "sin_consentimiento" || id == "pasado" {
        return caso;
    }
    let califica = id != "no_calificado";
    let rid = Uuid::now_v7();
    let mut parcial = json!({"registro_id":rid,"paso":1,"completo":false,"acepta_privacidad":true,"consentimiento_version":"v1",
        "respuestas":c["respuestas"],"calificado":null,"puntaje":null,"event_ids":null,"estado_http":202});
    let mut completo = parcial.clone();
    parcial["respuestas"]
        .as_object_mut()
        .unwrap()
        .retain(|_, v| v != "Sí" && v != "No");
    completo["paso"] = 2.into();
    completo["completo"] = true.into();
    completo["calificado"] = califica.into();
    completo["puntaje"] = i32::from(califica).into();
    completo["event_ids"] = json!({"lead":"L","complete_registration":"C"});
    let mut envios = vec![parcial, completo];
    if id == "registro_nuevo" {
        let mut rechazo = envios[0].clone();
        rechazo["registro_id"] = json!(Uuid::now_v7());
        rechazo["estado_http"] = 409.into();
        envios.insert(0, rechazo);
    }
    if id == "telefono_corregido" {
        let mut anterior = envios[0].clone();
        anterior["registro_id"] = json!(Uuid::now_v7());
        for e in &mut envios {
            for valor in e["respuestas"].as_object_mut().unwrap().values_mut() {
                if valor == "999999999" {
                    *valor = c["telefono_corregido"].clone();
                }
            }
        }
        envios.insert(0, anterior);
    }
    caso["envios"] = envios.into();
    caso["destino"] = format!("{base}gracias/{}", if califica { "" } else { "?r=nc" }).into();
    if califica {
        caso["eventos"] = json!([{"nombre":"Lead","id":"L"},{"nombre":"CompleteRegistration","id":"C"}]);
    }
    caso
}

/// La prueba necesita PNG legibles a la resolución exacta. Se crean al arrancar el doble.
fn vista(ancho: u32, alto: u32) -> Value {
    let mut png = Cursor::new(Vec::new());
    let mut captura = image::RgbImage::new(ancho, alto);
    captura.put_pixel(0, 0, image::Rgb([255, 255, 255]));
    DynamicImage::ImageRgb8(captura)
        .write_to(&mut png, ImageFormat::Png)
        .unwrap();
    let medidas=["landing","registro","gracias","privacidad"].map(|pagina|json!({
        "pagina":pagina,"ancho_documento":ancho,"cta":{"x":0,"y":0,"ancho":120,"alto":32},
        "errores":[],"dominios":[],"bytes":4000,"bytes_js":500,"eventos":[{"nombre":"PageView"},{"nombre":"ViewContent"}],
        "ocultos_sin_js":0,"contraste":0,"visuales":{"secciones_vacias":[],"superposiciones":[],"animaciones_rotas":[],"imagenes":[],"casillas":[],"texto_cortado":[]},
        "secciones":["registro"],"ajustes_sin_destino":[],"eventos_seccion":[],"tramos_png_hex":[],"avisos":[]
    }));
    json!({"ancho":ancho,"alto":alto,"png_hex":hex::encode(png.into_inner()),"ficha":{"familias":["Unbounded"],"escala":[32],"colores_fondo":[[0,0,0]],"radios":[4],"movimiento":[],"secciones":[{"arriba":0,"alto":720}]},"medidas":medidas})
}

/// El puerto aleatorio está aislado por prueba. Solo refleja la ronda si recibe los archivos públicos.
pub async fn direccion() -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let vistas = vec![vista(390, 844), vista(1440, 900)];
    let para_captura = vistas.clone();
    let app = Router::new()
        .route(
            "/pagina/capturar",
            post(move |Json(p): Json<Value>| async move {
                if p["referencia"] == "alquimiayriqueza" {
                    return Json(json!({"ronda":p["ronda"],"vistas":[],"casos":[]}));
                }
                assert!(matches!(
                    p["referencia"].as_str(),
                    Some("ejemplo" | "sistemadealtorendimientorenaser" | "renaserexperiencejulioaqp")
                ));
                Json(json!({"ronda":p["ronda"],"vistas":para_captura,"casos":[]}))
            }),
        )
        .route(
            "/pagina/sondear",
            post(move |Json(p): Json<Value>| async move {
                assert!(
                    p["archivos"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .all(|a| !a["ruta"].as_str().unwrap().contains("_fuentes"))
                );
                let casos = p["casos"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|c| flujo(c, p["base"].as_str().unwrap()))
                    .collect::<Vec<_>>();
                Json(json!({"ronda":p["ronda"],"vistas":vistas,"casos":casos}))
            }),
        );
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    url
}
