//! Pruebas del adaptador de texto de Rig, sin red real: un modelo doble oficial de Rig (`MockCompletionModel`, feature
//! `test-utils`) para el pedido y la salida, y un servidor falso de Axum en `127.0.0.1` para la sesión de ChatGPT, los
//! encabezados, el cupo y el tiempo. Cada regla tiene también su camino que falla.

use axum::Router;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode, Uri};
use axum::response::{IntoResponse, Response};
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use ia_api::{ImagenEntrada, PedidoTexto, Tarea};
use ia_application::{Destino, ErrorProveedor, ProveedorTexto};
use ia_outbound::{ConectarModelo, RigTexto, SesionesChatgpt};
use rig_core::completion::Usage;
use rig_core::driver::DynModel;
use rig_core::message::{DocumentSourceKind, ImageMediaType, Message, UserContent};
use rig_core::operation::Completion;
use rig_core::test_utils::{MockCompletionModel, MockTurn};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use time::OffsetDateTime;

type Resultado = Result<(), Box<dyn std::error::Error>>;

/// Token de la sesión de prueba: ninguna salida de error puede contenerlo.
const TOKEN: &str = "tok-secreto-9f3a1c";
/// PNG mínimo (solo la firma): basta para el tipo de imagen.
const PNG: &[u8] = b"\x89PNG\r\n\x1a\nxxxx";

/// Conexión doble: siempre devuelve el mismo modelo de Rig.
struct Fijo(DynModel<Completion>);

impl ConectarModelo for Fijo {
    async fn conectar(&self, _destino: &Destino) -> Result<DynModel<Completion>, ErrorProveedor> {
        Ok(self.0.clone())
    }
}

/// Conexión doble lenta: tarda en entregar el modelo, como un refresco de token que no termina.
struct Lenta(DynModel<Completion>);

impl ConectarModelo for Lenta {
    async fn conectar(&self, _destino: &Destino) -> Result<DynModel<Completion>, ErrorProveedor> {
        tokio::time::sleep(Duration::from_secs(5)).await;
        Ok(self.0.clone())
    }
}

/// Un destino cualquiera: el doble lo ignora.
fn destino() -> Destino {
    Destino {
        modelo: "gpt-6.2-sol".into(),
        referencia_secreto: "conexion-1".into(),
    }
}

/// Un pedido de texto con esquema opcional y una imagen PNG.
fn pedido(esquema: Option<&str>, con_imagen: bool) -> PedidoTexto {
    PedidoTexto {
        marca: None,
        tarea: Tarea::Texto,
        instrucciones: "Eres un redactor.".into(),
        entrada: "{\"tema\":\"agua\"}".into(),
        esquema_json: esquema.map(str::to_owned),
        imagenes: if con_imagen {
            vec![ImagenEntrada {
                tipo_mime: "image/png".into(),
                bytes: PNG.to_vec(),
            }]
        } else {
            Vec::new()
        },
    }
}

const ESQUEMA: &str = r#"{"type":"object","properties":{"titulo":{"type":"string"}},"required":["titulo"],"additionalProperties":false}"#;

/// Proveedor sobre un modelo doble con los turnos dados; devuelve también el modelo para leer lo que recibió.
fn con_turnos(turnos: Vec<MockTurn>) -> (RigTexto<Fijo>, MockCompletionModel) {
    let modelo = MockCompletionModel::from_turns(turnos);
    let proveedor = RigTexto::nuevo(Fijo(modelo.clone().erase()), Duration::from_secs(5));
    (proveedor, modelo)
}

/// Un consumo de 11 tokens de entrada y 7 de salida.
fn uso() -> Usage {
    let mut uso = Usage::new();
    uso.input_tokens = Some(11);
    uso.output_tokens = Some(7);
    uso
}

#[tokio::test]
async fn devuelve_el_texto_y_el_consumo_sin_costo() -> Resultado {
    let (proveedor, _) = con_turnos(vec![MockTurn::text("hola mundo").with_usage(uso())]);
    let r = proveedor.texto(&destino(), &pedido(None, false)).await?;
    assert_eq!(r.texto, "hola mundo");
    assert_eq!(r.consumo.tokens_entrada, 11);
    assert_eq!(r.consumo.tokens_salida, 7);
    assert_eq!(r.consumo.costo_usd, None);
    Ok(())
}

#[tokio::test]
async fn el_pedido_lleva_instrucciones_esquema_entrada_e_imagen() -> Resultado {
    let (proveedor, modelo) = con_turnos(vec![MockTurn::text(r#"{"titulo":"Agua"}"#)]);
    proveedor.texto(&destino(), &pedido(Some(ESQUEMA), true)).await?;
    let enviados = modelo.requests();
    let historia = &enviados.first().ok_or("sin pedido")?.chat_history;
    let Message::System { content: sistema } = historia.first().ok_or("sin sistema")?.as_ref() else {
        return Err("el primer mensaje no es de sistema".into());
    };
    assert!(sistema.starts_with("Eres un redactor."), "{sistema}");
    assert!(
        sistema.contains("JSON Schema") && sistema.contains("titulo"),
        "{sistema}"
    );
    let Message::User { content } = historia.last().ok_or("sin usuario")?.as_ref() else {
        return Err("el último mensaje no es del usuario".into());
    };
    assert_eq!(
        content.first().and_then(UserContent::as_text),
        Some("{\"tema\":\"agua\"}")
    );
    let Some(UserContent::Image(imagen)) = content.get(1) else {
        return Err("falta la imagen".into());
    };
    // Rig pasa los bytes a base64 al armar el pedido (`completion/history.rs:1783`).
    assert_eq!(imagen.data, DocumentSourceKind::Base64(STANDARD.encode(PNG)));
    assert_eq!(imagen.media_type, Some(ImageMediaType::PNG));
    Ok(())
}

#[tokio::test]
async fn sin_esquema_no_se_pide_json() -> Resultado {
    let (proveedor, modelo) = con_turnos(vec![MockTurn::text("ok")]);
    proveedor.texto(&destino(), &pedido(None, false)).await?;
    let enviados = modelo.requests();
    let historia = &enviados.first().ok_or("sin pedido")?.chat_history;
    let Message::System { content: sistema } = historia.first().ok_or("sin sistema")?.as_ref() else {
        return Err("el primer mensaje no es de sistema".into());
    };
    assert_eq!(sistema, "Eres un redactor.");
    Ok(())
}

#[tokio::test]
async fn con_esquema_acepta_json_valido_y_lo_limpia_de_su_envoltorio() -> Resultado {
    let (proveedor, _) = con_turnos(vec![
        MockTurn::text("{ \"titulo\" : \"Agua\" }"),
        MockTurn::text("Claro:\n```json\n{\"titulo\":\"Sol\"}\n```"),
    ]);
    let a = proveedor.texto(&destino(), &pedido(Some(ESQUEMA), false)).await?;
    assert_eq!(a.texto, r#"{"titulo":"Agua"}"#);
    let b = proveedor.texto(&destino(), &pedido(Some(ESQUEMA), false)).await?;
    assert_eq!(b.texto, r#"{"titulo":"Sol"}"#);
    Ok(())
}

#[tokio::test]
async fn con_esquema_rechaza_lo_que_no_lo_cumple() {
    for malo in [
        "no es json",
        r#"{"otro":1}"#,
        r#"{"titulo":5}"#,
        r#"{"titulo":"a","extra":1}"#,
        "",
    ] {
        let (proveedor, _) = con_turnos(vec![MockTurn::text(malo)]);
        let r = proveedor.texto(&destino(), &pedido(Some(ESQUEMA), false)).await;
        assert_eq!(r, Err(ErrorProveedor::SalidaInvalida), "{malo}");
    }
}

#[tokio::test]
async fn sin_esquema_un_texto_vacio_es_salida_invalida() {
    let (proveedor, _) = con_turnos(vec![MockTurn::text("   ")]);
    let r = proveedor.texto(&destino(), &pedido(None, false)).await;
    assert_eq!(r, Err(ErrorProveedor::SalidaInvalida));
}

#[tokio::test]
async fn un_pedido_mal_armado_no_llega_al_modelo() {
    let mut malo = pedido(Some("esto no es json"), false);
    let (proveedor, modelo) = con_turnos(vec![MockTurn::text("x")]);
    assert_eq!(
        proveedor.texto(&destino(), &malo).await,
        Err(ErrorProveedor::Proveedor)
    );
    malo = pedido(None, true);
    malo.imagenes = vec![ImagenEntrada {
        tipo_mime: "application/x-raro".into(),
        bytes: b"no es una imagen".to_vec(),
    }];
    assert_eq!(
        proveedor.texto(&destino(), &malo).await,
        Err(ErrorProveedor::Proveedor)
    );
    assert_eq!(modelo.request_count(), 0);
}

#[tokio::test]
async fn el_tipo_de_imagen_se_adivina_por_los_bytes_si_el_mime_no_sirve() -> Resultado {
    let mut p = pedido(None, true);
    p.imagenes[0].tipo_mime = "application/octet-stream".into();
    let (proveedor, modelo) = con_turnos(vec![MockTurn::text("ok")]);
    proveedor.texto(&destino(), &p).await?;
    let enviados = modelo.requests();
    let historia = &enviados.first().ok_or("sin pedido")?.chat_history;
    let Message::User { content } = historia.last().ok_or("sin usuario")?.as_ref() else {
        return Err("el último mensaje no es del usuario".into());
    };
    let Some(UserContent::Image(imagen)) = content.get(1) else {
        return Err("falta la imagen".into());
    };
    assert_eq!(imagen.media_type, Some(ImageMediaType::PNG));
    Ok(())
}

#[tokio::test]
async fn cada_fallo_del_proveedor_se_clasifica() {
    let casos = [
        (
            429,
            r#"{"error":{"code":"rate_limit_exceeded","message":"x"}}"#,
            ErrorProveedor::SinCupo { vuelve_en: None },
        ),
        (
            429,
            r#"{"error":{"type":"usage_limit_reached","message":"x"}}"#,
            ErrorProveedor::SinCupo { vuelve_en: None },
        ),
        (
            400,
            r#"{"error":{"code":"insufficient_quota","message":"x"}}"#,
            ErrorProveedor::SinCupo { vuelve_en: None },
        ),
        (401, r#"{"error":{"message":"x"}}"#, ErrorProveedor::SesionVencida),
        (403, r#"{"error":{"message":"x"}}"#, ErrorProveedor::SesionVencida),
        (500, r#"{"error":{"message":"x"}}"#, ErrorProveedor::Proveedor),
        (400, r#"{"error":{"message":"x"}}"#, ErrorProveedor::Proveedor),
    ];
    for (estado, cuerpo, esperado) in casos {
        let turno = MockTurn::provider_response_error(
            StatusCode::from_u16(estado).unwrap_or_default(),
            cuerpo,
            "req-1",
        );
        let (proveedor, _) = con_turnos(vec![turno]);
        let r = proveedor.texto(&destino(), &pedido(None, false)).await;
        assert_eq!(r, Err(esperado), "{estado} {cuerpo}");
    }
}

#[tokio::test]
async fn un_error_sin_respuesta_del_proveedor_es_proveedor() {
    let (proveedor, _) = con_turnos(vec![MockTurn::error("se cayó")]);
    let r = proveedor.texto(&destino(), &pedido(None, false)).await;
    assert_eq!(r, Err(ErrorProveedor::Proveedor));
}

// ---------------------------------------------------------------------------------------------------------------
// Sesión de ChatGPT contra un servidor falso.
// ---------------------------------------------------------------------------------------------------------------

/// Qué responde el servidor falso.
#[derive(Clone, Copy)]
enum Modo {
    Exito,
    Cupo,
    SinPermiso,
    Lento,
}

/// Lo que el servidor falso vio de un pedido.
#[derive(Clone, Debug)]
struct Visto {
    ruta: String,
    cabeceras: Vec<(String, String)>,
    cuerpo: String,
}

#[derive(Clone)]
struct Falso {
    modo: Modo,
    vistos: Arc<Mutex<Vec<Visto>>>,
}

/// Responde según el modo y anota el pedido. El éxito es un flujo SSE con el `response.completed` de Codex.
async fn manejar(State(falso): State<Falso>, uri: Uri, cabeceras: HeaderMap, cuerpo: String) -> Response {
    if let Ok(mut vistos) = falso.vistos.lock() {
        vistos.push(Visto {
            ruta: uri.path().to_owned(),
            cabeceras: cabeceras
                .iter()
                .map(|(k, v)| (k.as_str().to_owned(), v.to_str().unwrap_or_default().to_owned()))
                .collect(),
            cuerpo,
        });
    }
    match falso.modo {
        Modo::Cupo => (
            StatusCode::TOO_MANY_REQUESTS,
            [("retry-after", "120")],
            r#"{"error":{"type":"usage_limit_reached","message":"límite"}}"#,
        )
            .into_response(),
        Modo::SinPermiso => (StatusCode::UNAUTHORIZED, r#"{"error":{"message":"no"}}"#).into_response(),
        Modo::Lento => {
            tokio::time::sleep(Duration::from_secs(5)).await;
            StatusCode::OK.into_response()
        }
        Modo::Exito => {
            let respuesta = serde_json::json!({
                "id": "resp_1", "object": "response", "created_at": 0, "status": "completed", "model": "gpt-6.2-sol",
                "output": [{"type": "message", "id": "msg_1", "role": "assistant", "status": "completed",
                    "content": [{"type": "output_text", "text": "{\"titulo\":\"Agua\"}", "annotations": []}]}],
                "usage": {"input_tokens": 21, "output_tokens": 5, "total_tokens": 26}
            });
            let evento = serde_json::json!({"type": "response.completed", "sequence_number": 1, "response": respuesta});
            (
                [("content-type", "text/event-stream")],
                format!("event: response.completed\ndata: {evento}\n\n"),
            )
                .into_response()
        }
    }
}

/// Levanta el servidor falso y devuelve su dirección y lo que va viendo.
async fn servidor(modo: Modo) -> Result<(String, Arc<Mutex<Vec<Visto>>>), std::io::Error> {
    let vistos = Arc::new(Mutex::new(Vec::new()));
    let app = Router::new().fallback(manejar).with_state(Falso {
        modo,
        vistos: vistos.clone(),
    });
    let escucha = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let direccion = format!("http://{}", escucha.local_addr()?);
    tokio::spawn(async move { axum::serve(escucha, app).await });
    Ok((direccion, vistos))
}

/// Una carpeta de sesiones nueva en el directorio temporal.
fn carpeta() -> PathBuf {
    std::env::temp_dir().join(format!("ia-outbound-sesiones-{}", uuid::Uuid::new_v4()))
}

/// Guarda una sesión vigente (`chatgpt.json`) para la conexión `referencia`, como la deja el inicio de sesión de Rig.
fn guardar_sesion(raiz: &std::path::Path, referencia: &str) -> Resultado {
    let dir = raiz.join(referencia);
    std::fs::create_dir_all(&dir)?;
    let vence = OffsetDateTime::now_utc().unix_timestamp() + 3600;
    let registro = serde_json::json!({
        "access_token": TOKEN, "refresh_token": "ref-secreto", "expires_at": vence, "account_id": "cuenta-77"
    });
    std::fs::write(dir.join("chatgpt.json"), registro.to_string())?;
    Ok(())
}

/// Un proveedor con la sesión de ChatGPT apuntando al servidor falso.
fn con_sesiones(
    raiz: &std::path::Path,
    direccion: &str,
    tiempo: Duration,
) -> Result<RigTexto<SesionesChatgpt>, Box<dyn std::error::Error>> {
    let sesiones = SesionesChatgpt::nuevo(raiz)?.con_direccion(direccion);
    Ok(RigTexto::nuevo(sesiones, tiempo))
}

#[tokio::test]
async fn con_sesion_valida_llama_con_token_cuenta_y_cuerpo_de_codex() -> Resultado {
    let raiz = carpeta();
    guardar_sesion(&raiz, "conexion-1")?;
    let (direccion, vistos) = servidor(Modo::Exito).await?;
    let proveedor = con_sesiones(&raiz, &direccion, Duration::from_secs(10))?;
    let r = proveedor.texto(&destino(), &pedido(Some(ESQUEMA), true)).await?;
    assert_eq!(r.texto, r#"{"titulo":"Agua"}"#);
    assert_eq!((r.consumo.tokens_entrada, r.consumo.tokens_salida), (21, 5));
    let vistos = vistos.lock().map_err(|_| "candado")?;
    let visto = vistos.first().ok_or("el servidor no vio nada")?;
    assert!(visto.ruta.ends_with("/responses"), "{}", visto.ruta);
    let cab = |nombre: &str| {
        visto
            .cabeceras
            .iter()
            .find(|(k, _)| k == nombre)
            .map(|(_, v)| v.as_str())
    };
    assert_eq!(cab("authorization"), Some(format!("Bearer {TOKEN}").as_str()));
    assert_eq!(cab("chatgpt-account-id"), Some("cuenta-77"));
    let cuerpo: serde_json::Value = serde_json::from_str(&visto.cuerpo)?;
    assert_eq!(cuerpo["model"], "gpt-6.2-sol");
    assert!(
        cuerpo["instructions"]
            .as_str()
            .is_some_and(|i| i.contains("Eres un redactor.") && i.contains("JSON Schema"))
    );
    assert!(visto.cuerpo.contains("input_image") && visto.cuerpo.contains("data:image/png;base64,"));
    // Codex no recibe esquema nativo ni temperatura: el JSON se pidió por prompt.
    assert!(cuerpo.get("text").is_none() && cuerpo.get("temperature").is_none());
    let _ = std::fs::remove_dir_all(&raiz);
    Ok(())
}

#[tokio::test]
async fn sin_sesion_guardada_es_sesion_vencida_y_no_llama() -> Resultado {
    let raiz = carpeta();
    let (direccion, vistos) = servidor(Modo::Exito).await?;
    let proveedor = con_sesiones(&raiz, &direccion, Duration::from_secs(10))?;
    let r = proveedor.texto(&destino(), &pedido(None, false)).await;
    assert_eq!(r, Err(ErrorProveedor::SesionVencida));
    assert!(vistos.lock().map_err(|_| "candado")?.is_empty());
    Ok(())
}

#[tokio::test]
async fn un_registro_de_sesion_roto_es_sesion_vencida() -> Resultado {
    let raiz = carpeta();
    let dir = raiz.join("conexion-1");
    std::fs::create_dir_all(&dir)?;
    std::fs::write(dir.join("chatgpt.json"), "{ esto no es json")?;
    let (direccion, _) = servidor(Modo::Exito).await?;
    let proveedor = con_sesiones(&raiz, &direccion, Duration::from_secs(10))?;
    let r = proveedor.texto(&destino(), &pedido(None, false)).await;
    assert_eq!(r, Err(ErrorProveedor::SesionVencida));
    let _ = std::fs::remove_dir_all(&raiz);
    Ok(())
}

#[tokio::test]
async fn una_referencia_que_sale_de_la_carpeta_se_rechaza() -> Resultado {
    let raiz = carpeta();
    let (direccion, vistos) = servidor(Modo::Exito).await?;
    let proveedor = con_sesiones(&raiz, &direccion, Duration::from_secs(10))?;
    for referencia in ["../otra", "a/b", "", "..", ".", "a\\b"] {
        let d = Destino {
            modelo: "gpt-6.2-sol".into(),
            referencia_secreto: referencia.into(),
        };
        let r = proveedor.texto(&d, &pedido(None, false)).await;
        assert_eq!(r, Err(ErrorProveedor::Proveedor), "{referencia:?}");
    }
    assert!(vistos.lock().map_err(|_| "candado")?.is_empty());
    Ok(())
}

#[tokio::test]
async fn el_cupo_agotado_trae_la_hora_de_vuelta_de_retry_after() -> Resultado {
    let raiz = carpeta();
    guardar_sesion(&raiz, "conexion-1")?;
    let (direccion, _) = servidor(Modo::Cupo).await?;
    let antes = OffsetDateTime::now_utc();
    let proveedor = con_sesiones(&raiz, &direccion, Duration::from_secs(10))?;
    let r = proveedor.texto(&destino(), &pedido(None, false)).await;
    let Err(ErrorProveedor::SinCupo {
        vuelve_en: Some(hora),
    }) = r
    else {
        return Err(format!("se esperaba sin cupo con hora, llegó {r:?}").into());
    };
    let espera = hora - antes;
    assert!(
        espera >= time::Duration::seconds(119) && espera <= time::Duration::seconds(125),
        "{espera}"
    );
    let _ = std::fs::remove_dir_all(&raiz);
    Ok(())
}

#[tokio::test]
async fn un_401_del_proveedor_es_sesion_vencida() -> Resultado {
    let raiz = carpeta();
    guardar_sesion(&raiz, "conexion-1")?;
    let (direccion, _) = servidor(Modo::SinPermiso).await?;
    let proveedor = con_sesiones(&raiz, &direccion, Duration::from_secs(10))?;
    let r = proveedor.texto(&destino(), &pedido(None, false)).await;
    assert_eq!(r, Err(ErrorProveedor::SesionVencida));
    let _ = std::fs::remove_dir_all(&raiz);
    Ok(())
}

#[tokio::test]
async fn una_respuesta_lenta_corta_por_tiempo() -> Resultado {
    let raiz = carpeta();
    guardar_sesion(&raiz, "conexion-1")?;
    let (direccion, _) = servidor(Modo::Lento).await?;
    let proveedor = con_sesiones(&raiz, &direccion, Duration::from_millis(300))?;
    let r = proveedor.texto(&destino(), &pedido(None, false)).await;
    assert_eq!(r, Err(ErrorProveedor::Tiempo));
    let _ = std::fs::remove_dir_all(&raiz);
    Ok(())
}

#[tokio::test]
async fn el_token_no_aparece_en_ningun_error() -> Resultado {
    let raiz = carpeta();
    guardar_sesion(&raiz, "conexion-1")?;
    for modo in [Modo::Cupo, Modo::SinPermiso, Modo::Lento] {
        let (direccion, _) = servidor(modo).await?;
        let proveedor = con_sesiones(&raiz, &direccion, Duration::from_millis(300))?;
        let error = proveedor
            .texto(&destino(), &pedido(None, false))
            .await
            .err()
            .ok_or("debía fallar")?;
        let texto = format!("{error:?} {error}");
        assert!(
            !texto.contains(TOKEN) && !texto.contains("ref-secreto") && !texto.contains("cuenta-77"),
            "{texto}"
        );
    }
    let _ = std::fs::remove_dir_all(&raiz);
    Ok(())
}

#[tokio::test]
async fn una_conexion_lenta_tambien_corta_por_tiempo() {
    let modelo = MockCompletionModel::from_turns(vec![MockTurn::text("tarde")]);
    let proveedor = RigTexto::nuevo(Lenta(modelo.clone().erase()), Duration::from_millis(200));
    let r = proveedor.texto(&destino(), &pedido(None, false)).await;
    assert_eq!(r, Err(ErrorProveedor::Tiempo));
    assert_eq!(modelo.request_count(), 0, "no debía llegar al modelo");
}
