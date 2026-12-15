//! Pruebas del adaptador del puente de imágenes, sin red real: un servidor falso de Axum en `127.0.0.1` que habla el
//! contrato del puente `chatgpt` (200 con PNG, 429, 503, 401, respuesta lenta, JSON roto). Cada regla tiene también su
//! camino que falla, y el token no puede aparecer en ningún error.

use axum::Router;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::post;
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use ia_api::{ImagenEntrada, PedidoImagen};
use ia_application::{Destino, ErrorProveedor, ProveedorImagen};
use ia_outbound::{ErrorArmado, PuenteImagen};
use plataforma::cliente_http::{ClienteHttp, TopesHttp};
use std::sync::{Arc, Mutex};
use std::time::Duration;

type Resultado = Result<(), Box<dyn std::error::Error>>;

/// Token que el servidor falso espera.
const TOKEN: &str = "puente-secreto-5d2e7b";
/// Un PNG mínimo válido para el puente (firma y más de 24 bytes).
const PNG: &[u8] = b"\x89PNG\r\n\x1a\n0123456789abcdef0123456789";

/// Qué responde el puente falso.
#[derive(Clone, Copy)]
enum Modo {
    Exito,
    SinCupo,
    SesionDeImagenes,
    SinLogin,
    SinCuentaConectada,
    FallaDeGeneracion,
    Lento,
    JsonRoto,
    SinImagen,
    NoEsPng,
    ErrorSinCuerpoJson,
}

/// Lo que el puente falso vio.
#[derive(Clone, Debug)]
struct Visto {
    token: Option<String>,
    cuerpo: serde_json::Value,
}

#[derive(Clone)]
struct Falso {
    modo: Modo,
    vistos: Arc<Mutex<Vec<Visto>>>,
}

/// Un error del puente como lo arma `server.cjs:154`.
fn error(estado: StatusCode, codigo: &str) -> Response {
    (
        estado,
        serde_json::json!({"error": {"code": codigo, "message": "texto del puente"}}).to_string(),
    )
        .into_response()
}

/// El puente falso: comprueba el token (401 como `server.cjs:84`), anota el cuerpo y responde según el modo.
async fn manejar(State(falso): State<Falso>, cabeceras: HeaderMap, cuerpo: String) -> Response {
    let token = cabeceras
        .get("x-renaser-token")
        .and_then(|v| v.to_str().ok())
        .map(str::to_owned);
    if let Ok(mut vistos) = falso.vistos.lock() {
        vistos.push(Visto {
            token: token.clone(),
            cuerpo: serde_json::from_str(&cuerpo).unwrap_or_default(),
        });
    }
    if token.as_deref() != Some(TOKEN) {
        return error(StatusCode::UNAUTHORIZED, "unauthorized");
    }
    match falso.modo {
        Modo::Exito => serde_json::json!({
            "object": "response", "status": "completed", "model": "gpt-image-2",
            "output": [{"type": "image_generation_call", "status": "completed", "result": STANDARD.encode(PNG)}],
            "usage": {"input_tokens": 40, "output_tokens": 1500}
        })
        .to_string()
        .into_response(),
        Modo::SinCupo => error(StatusCode::TOO_MANY_REQUESTS, "image_plan_limit"),
        Modo::SesionDeImagenes => error(StatusCode::SERVICE_UNAVAILABLE, "images_reauthorize"),
        Modo::SinLogin => error(StatusCode::SERVICE_UNAVAILABLE, "chatgpt_login_required"),
        Modo::SinCuentaConectada => error(StatusCode::SERVICE_UNAVAILABLE, "images_off"),
        Modo::FallaDeGeneracion => error(StatusCode::SERVICE_UNAVAILABLE, "image_generation_failed"),
        Modo::Lento => {
            tokio::time::sleep(Duration::from_secs(5)).await;
            StatusCode::OK.into_response()
        }
        Modo::JsonRoto => "{ esto no es json".into_response(),
        Modo::SinImagen => serde_json::json!({"output": []}).to_string().into_response(),
        Modo::NoEsPng => serde_json::json!({
            "output": [{"type": "image_generation_call", "result": STANDARD.encode(b"esto no es un png, aunque es largo")}]
        })
        .to_string()
        .into_response(),
        Modo::ErrorSinCuerpoJson => (StatusCode::SERVICE_UNAVAILABLE, "<html>caído</html>").into_response(),
    }
}

/// Levanta el puente falso y devuelve su dirección y lo que va viendo.
async fn servidor(modo: Modo) -> Result<(String, Arc<Mutex<Vec<Visto>>>), std::io::Error> {
    let vistos = Arc::new(Mutex::new(Vec::new()));
    let app = Router::new()
        .route("/v1/images/responses", post(manejar))
        .with_state(Falso {
            modo,
            vistos: vistos.clone(),
        });
    let escucha = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let direccion = format!("http://{}", escucha.local_addr()?);
    tokio::spawn(async move { axum::serve(escucha, app).await });
    Ok((direccion, vistos))
}

/// Un cliente con el tiempo y el tope de bytes dados.
fn cliente(tiempo: Duration, max_bytes: usize) -> Result<ClienteHttp, Box<dyn std::error::Error>> {
    Ok(ClienteHttp::nuevo(TopesHttp {
        a_la_vez: 2,
        tiempo,
        max_bytes,
    })?)
}

/// Un puente contra `direccion` con el token bueno.
fn puente(direccion: &str) -> Result<PuenteImagen, Box<dyn std::error::Error>> {
    Ok(PuenteImagen::nuevo(
        cliente(Duration::from_secs(10), 1 << 20)?,
        direccion,
        TOKEN,
    )?)
}

fn destino() -> Destino {
    Destino {
        modelo: "gpt-image-2".into(),
        referencia_secreto: "puente".into(),
    }
}

fn pedido() -> PedidoImagen {
    PedidoImagen {
        marca: None,
        prompt: "Un vaso de agua sobre una mesa".into(),
        referencias: Vec::new(),
        ancho: 1088,
        alto: 1360,
    }
}

#[tokio::test]
async fn devuelve_el_png_y_el_consumo() -> Resultado {
    let (direccion, _) = servidor(Modo::Exito).await?;
    let r = puente(&direccion)?.imagen(&destino(), &pedido()).await?;
    assert_eq!(r.png, PNG);
    assert_eq!((r.consumo.tokens_entrada, r.consumo.tokens_salida), (40, 1500));
    assert_eq!(r.consumo.costo_usd, None);
    Ok(())
}

#[tokio::test]
async fn el_cuerpo_cumple_el_contrato_del_puente() -> Resultado {
    let (direccion, vistos) = servidor(Modo::Exito).await?;
    let mut p = pedido();
    p.referencias = vec![ImagenEntrada {
        tipo_mime: "image/png".into(),
        bytes: PNG.to_vec(),
    }];
    puente(&direccion)?.imagen(&destino(), &p).await?;
    let vistos = vistos.lock().map_err(|_| "candado")?;
    let visto = vistos.first().ok_or("el puente no vio nada")?;
    assert_eq!(visto.token.as_deref(), Some(TOKEN));
    let herramientas = visto.cuerpo["tools"].as_array().ok_or("sin tools")?;
    assert_eq!(herramientas.len(), 1);
    assert_eq!(herramientas[0]["type"], "image_generation");
    assert_eq!(herramientas[0]["model"], "gpt-image-2");
    assert_eq!(herramientas[0]["size"], "1088x1360");
    assert_eq!(herramientas[0]["output_format"], "png");
    let partes = visto.cuerpo["input"][0]["content"]
        .as_array()
        .ok_or("sin content")?;
    assert_eq!(partes[0]["type"], "input_text");
    assert_eq!(partes[0]["text"], "Un vaso de agua sobre una mesa");
    assert_eq!(partes[1]["type"], "input_image");
    assert_eq!(
        partes[1]["image_url"],
        format!("data:image/png;base64,{}", STANDARD.encode(PNG))
    );
    Ok(())
}

#[tokio::test]
async fn cada_error_del_puente_se_clasifica() -> Resultado {
    let casos = [
        (Modo::SinCupo, ErrorProveedor::SinCupo { vuelve_en: None }),
        (Modo::SesionDeImagenes, ErrorProveedor::SesionVencida),
        (Modo::SinLogin, ErrorProveedor::SesionVencida),
        (Modo::SinCuentaConectada, ErrorProveedor::SesionVencida),
        (Modo::FallaDeGeneracion, ErrorProveedor::Proveedor),
        (Modo::ErrorSinCuerpoJson, ErrorProveedor::Proveedor),
        (Modo::JsonRoto, ErrorProveedor::SalidaInvalida),
        (Modo::SinImagen, ErrorProveedor::SalidaInvalida),
        (Modo::NoEsPng, ErrorProveedor::SalidaInvalida),
    ];
    for (modo, esperado) in casos {
        let (direccion, _) = servidor(modo).await?;
        let r = puente(&direccion)?.imagen(&destino(), &pedido()).await;
        assert_eq!(r.map(|i| i.png.len()), Err(esperado));
    }
    Ok(())
}

#[tokio::test]
async fn un_token_equivocado_es_un_fallo_de_configuracion_del_proveedor() -> Resultado {
    let (direccion, _) = servidor(Modo::Exito).await?;
    let malo = PuenteImagen::nuevo(
        cliente(Duration::from_secs(10), 1 << 20)?,
        &direccion,
        "otro-token",
    )?;
    let r = malo.imagen(&destino(), &pedido()).await;
    assert_eq!(r.map(|i| i.png.len()), Err(ErrorProveedor::Proveedor));
    Ok(())
}

#[tokio::test]
async fn una_respuesta_lenta_es_tiempo() -> Resultado {
    let (direccion, _) = servidor(Modo::Lento).await?;
    let lento = PuenteImagen::nuevo(cliente(Duration::from_millis(300), 1 << 20)?, &direccion, TOKEN)?;
    let r = lento.imagen(&destino(), &pedido()).await;
    assert_eq!(r.map(|i| i.png.len()), Err(ErrorProveedor::Tiempo));
    Ok(())
}

#[tokio::test]
async fn una_respuesta_mas_grande_que_el_tope_es_del_proveedor() -> Resultado {
    let (direccion, _) = servidor(Modo::Exito).await?;
    let chico = PuenteImagen::nuevo(cliente(Duration::from_secs(10), 16)?, &direccion, TOKEN)?;
    let r = chico.imagen(&destino(), &pedido()).await;
    assert_eq!(r.map(|i| i.png.len()), Err(ErrorProveedor::Proveedor));
    Ok(())
}

#[tokio::test]
async fn sin_puente_escuchando_es_del_proveedor() -> Resultado {
    let escucha = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let direccion = format!("http://{}", escucha.local_addr()?);
    drop(escucha);
    let r = puente(&direccion)?.imagen(&destino(), &pedido()).await;
    assert_eq!(r.map(|i| i.png.len()), Err(ErrorProveedor::Proveedor));
    Ok(())
}

#[tokio::test]
async fn un_pedido_que_el_puente_rechazaria_no_sale() -> Resultado {
    let (direccion, vistos) = servidor(Modo::Exito).await?;
    let puente = puente(&direccion)?;
    let imagen_ok = ImagenEntrada {
        tipo_mime: "image/png".into(),
        bytes: PNG.to_vec(),
    };
    let malos = vec![
        PedidoImagen {
            prompt: "   ".into(),
            ..pedido()
        },
        PedidoImagen {
            prompt: "a".repeat(100_001),
            ..pedido()
        },
        PedidoImagen {
            ancho: 50,
            ..pedido()
        },
        PedidoImagen {
            alto: 10_000,
            ..pedido()
        },
        PedidoImagen {
            referencias: vec![imagen_ok.clone(); 17],
            ..pedido()
        },
        PedidoImagen {
            referencias: vec![ImagenEntrada {
                tipo_mime: "image/png".into(),
                bytes: b"no es una imagen".to_vec(),
            }],
            ..pedido()
        },
    ];
    for malo in malos {
        let r = puente.imagen(&destino(), &malo).await;
        assert_eq!(r.map(|i| i.png.len()), Err(ErrorProveedor::Proveedor));
    }
    assert!(
        vistos.lock().map_err(|_| "candado")?.is_empty(),
        "no debía llegar nada al puente"
    );
    Ok(())
}

#[tokio::test]
async fn el_tipo_de_la_referencia_sale_de_sus_bytes() -> Resultado {
    let (direccion, vistos) = servidor(Modo::Exito).await?;
    let mut p = pedido();
    p.referencias = vec![ImagenEntrada {
        // El tipo declarado miente: los bytes son de un JPEG.
        tipo_mime: "image/png".into(),
        bytes: b"\xff\xd8\xff\xe0jpegjpegjpeg".to_vec(),
    }];
    puente(&direccion)?.imagen(&destino(), &p).await?;
    let vistos = vistos.lock().map_err(|_| "candado")?;
    let url = vistos[0].cuerpo["input"][0]["content"][1]["image_url"]
        .as_str()
        .ok_or("sin image_url")?
        .to_owned();
    assert!(url.starts_with("data:image/jpeg;base64,"), "{url}");
    Ok(())
}

#[test]
fn el_constructor_rechaza_token_vacio_y_direccion_mala() -> Resultado {
    let c = cliente(Duration::from_secs(1), 1024)?;
    assert_eq!(
        PuenteImagen::nuevo(c.clone(), "http://127.0.0.1:8791", "  ").err(),
        Some(ErrorArmado::TokenVacio)
    );
    for mala in [
        "",
        "127.0.0.1:8791",
        "ftp://x",
        "http://a b",
        "https://127.0.0.1:8791",
        "HTTPS://puente.example.com",
    ] {
        assert_eq!(
            PuenteImagen::nuevo(c.clone(), mala, "t").err(),
            Some(ErrorArmado::DireccionInvalida),
            "{mala:?}"
        );
    }
    Ok(())
}

#[tokio::test]
async fn la_barra_final_de_la_base_no_duplica_la_ruta() -> Resultado {
    let (direccion, _) = servidor(Modo::Exito).await?;
    let con_barra = format!("{direccion}/");
    let r = puente(&con_barra)?.imagen(&destino(), &pedido()).await?;
    assert_eq!(r.png, PNG);
    Ok(())
}

#[tokio::test]
async fn el_token_no_aparece_en_ningun_error_ni_en_el_debug() -> Resultado {
    let modos = [
        Modo::SinCupo,
        Modo::SesionDeImagenes,
        Modo::FallaDeGeneracion,
        Modo::Lento,
        Modo::JsonRoto,
    ];
    for modo in modos {
        let (direccion, _) = servidor(modo).await?;
        let p = PuenteImagen::nuevo(cliente(Duration::from_millis(300), 1 << 20)?, &direccion, TOKEN)?;
        let error = p
            .imagen(&destino(), &pedido())
            .await
            .err()
            .ok_or("debía fallar")?;
        let texto = format!("{error:?} {error}");
        assert!(!texto.contains(TOKEN), "{texto}");
        assert!(!format!("{p:?}").contains(TOKEN));
    }
    let e = ErrorArmado::DireccionInvalida;
    assert!(!format!("{e:?} {e}").contains(TOKEN));
    Ok(())
}

#[test]
fn la_red_interna_de_docker_si_se_acepta_pero_https_no() -> Resultado {
    let c = cliente(Duration::from_secs(1), 1024)?;
    assert!(PuenteImagen::nuevo(c.clone(), "http://chatgpt:8791", "t").is_ok());
    assert!(PuenteImagen::nuevo(c.clone(), "http://127.0.0.1:8791/", "t").is_ok());
    assert_eq!(
        PuenteImagen::nuevo(c, "https://chatgpt:8791", "t").err(),
        Some(ErrorArmado::DireccionInvalida)
    );
    Ok(())
}
