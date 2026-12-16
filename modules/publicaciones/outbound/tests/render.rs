//! El adaptador de `render` contra un servidor falso de Axum en `127.0.0.1` que habla el contrato real de `server.cjs` y
//! `cards.cjs`: 200 correcto, 200 con problemas (`ok: false`), 503 con reintento, 504, 400, lento y JSON roto. Cada regla tiene
//! también su camino que falla. Sin red real y sin gastar nada (spec 012, T6).
#![allow(clippy::unwrap_used)]

use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::post;
use axum::{Json, Router};
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use plataforma::cliente_http::{ClienteHttp, TopesHttp};
use publicaciones_application::ports::outbound::{
    AspectoFlyer, DatoFlyer, ErrorRender, FotoAutorizada, LaminaFlyer, Paleta, PedidoFlyer, PedidoLaminas,
    Render,
};
use publicaciones_outbound::{ReintentoRender, RenderHttp};
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// Un PNG mínimo con su firma, lo único que el adaptador comprueba.
const PNG: &[u8] = b"\x89PNG\r\n\x1a\n0123456789";

/// Qué responde el servicio falso.
#[derive(Clone)]
enum Modo {
    Correcto,
    ConProblemas,
    OcupadoAntesDeResponder(usize),
    SiempreOcupado,
    Tiempo504,
    Rechazo400,
    Falla500,
    Lento,
    JsonRoto,
    PngInvalido,
    UnaLaminaDeMenos,
}

/// El servicio falso: su modo, los cuerpos que recibió y cuántas veces lo llamaron.
#[derive(Clone)]
struct Falso {
    modo: Modo,
    cuerpos: Arc<Mutex<Vec<Value>>>,
}

/// El PNG en base64, como lo devuelve el servicio.
fn png_b64() -> String {
    STANDARD.encode(PNG)
}

/// La respuesta de `/render` con `n` láminas, como la arma `server.cjs:handleRender`.
fn respuesta_render(n: usize, modo: &Modo) -> Response {
    let slides: Vec<Value> = (1..=n)
        .map(|i| json!({"n": i, "png_base64": png_b64(), "font_adjustments": [], "overflow": [], "ms": 5}))
        .collect();
    let (ok, issues) = match modo {
        Modo::ConProblemas => (
            false,
            json!([{"campaign": "c1", "slide": 2, "overflow": [{"text": "Un titular larguísimo", "reason": "El texto supera su espacio"}],
                    "resources": [{"url": "http://plantillas.local/x.png", "reason": "HTTP 404"}],
                    "fonts": {"reason": "La tipografía RenaserSans no se cargó", "faces": []}}]),
        ),
        _ => (true, json!([])),
    };
    Json(json!({"ok": ok, "width": 1080, "height": 1350, "slides": slides, "issues": issues, "elapsed_ms": 12})).into_response()
}

/// La respuesta de `/cards` con `n` láminas, como la arma `cards.cjs:render`.
fn respuesta_cards(n: usize, modo: &Modo) -> Response {
    let slides: Vec<Value> = (1..=n)
        .map(|i| {
            let alto = if i == 2 { 1920 } else { 1350 };
            let ok = !matches!(modo, Modo::ConProblemas) || i != 2;
            json!({"n": i, "width": 1080, "height": alto, "png_base64": png_b64(), "ok": ok, "overflow": [], "flags": [], "text_matches": true})
        })
        .collect();
    let issues = match modo {
        Modo::ConProblemas => {
            json!([{"n": 2, "overflow": ["Texto o foto fuera de la zona segura"], "flags": ["falta_foto_autorizada"]}])
        }
        _ => json!([]),
    };
    Json(json!({"ok": issues == json!([]), "slides": slides, "issues": issues})).into_response()
}

/// Atiende un pedido: guarda el cuerpo y responde según el modo, con tantas láminas como trae el cuerpo.
async fn atender(falso: Falso, cuerpo: Value, es_cards: bool) -> Response {
    let n = if es_cards {
        cuerpo["cards"].as_array().map_or(0, Vec::len)
    } else {
        cuerpo["campaign"]["slides"].as_array().map_or(0, Vec::len)
    };
    let vistos = {
        let mut v = falso.cuerpos.lock().unwrap();
        v.push(cuerpo);
        v.len()
    };
    let error = |estado: StatusCode, texto: &str| {
        (estado, Json(json!({"ok": false, "errors": [texto]}))).into_response()
    };
    match &falso.modo {
        Modo::OcupadoAntesDeResponder(veces) if vistos <= *veces => error(StatusCode::SERVICE_UNAVAILABLE, "Servicio ocupado."),
        Modo::SiempreOcupado => error(StatusCode::SERVICE_UNAVAILABLE, "Servicio ocupado."),
        Modo::Tiempo504 => error(StatusCode::GATEWAY_TIMEOUT, "La lámina superó el tiempo máximo de 30 s."),
        Modo::Rechazo400 => error(StatusCode::BAD_REQUEST, "Lámina 1 (level): falta \"text\" (texto)."),
        Modo::Falla500 => error(StatusCode::INTERNAL_SERVER_ERROR, "Error al renderizar"),
        Modo::Lento => {
            tokio::time::sleep(Duration::from_millis(700)).await;
            respuesta_render(n, &Modo::Correcto)
        }
        Modo::JsonRoto => (StatusCode::OK, "{esto no es json").into_response(),
        Modo::PngInvalido => Json(json!({"ok": true, "width": 1080, "height": 1350, "slides": [{"n": 1, "png_base64": STANDARD.encode(b"no soy un png")}], "issues": []})).into_response(),
        Modo::UnaLaminaDeMenos => if es_cards { respuesta_cards(n.saturating_sub(1), &Modo::Correcto) } else { respuesta_render(n.saturating_sub(1), &Modo::Correcto) },
        modo if es_cards => respuesta_cards(n, modo),
        modo => respuesta_render(n, modo),
    }
}

/// Levanta el servicio falso en un puerto libre de `127.0.0.1` y devuelve su dirección y lo que va recibiendo.
async fn servicio(modo: Modo) -> (String, Arc<Mutex<Vec<Value>>>) {
    let falso = Falso {
        modo,
        cuerpos: Arc::default(),
    };
    let cuerpos = Arc::clone(&falso.cuerpos);
    let rutas = Router::new()
        .route(
            "/render",
            post(|State(f): State<Falso>, Json(c): Json<Value>| atender(f, c, false)),
        )
        .route(
            "/cards",
            post(|State(f): State<Falso>, Json(c): Json<Value>| atender(f, c, true)),
        )
        .with_state(falso);
    let escucha = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let direccion = escucha.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(escucha, rutas).await });
    (format!("http://{direccion}"), cuerpos)
}

/// El adaptador apuntando a `base`, con el tiempo máximo y los reintentos que dicen los parámetros.
fn adaptador(base: &str, tiempo_ms: u64, intentos: u32) -> RenderHttp {
    let cliente = ClienteHttp::nuevo(TopesHttp {
        a_la_vez: 2,
        tiempo: Duration::from_millis(tiempo_ms),
        max_bytes: 4 * 1024 * 1024,
    })
    .unwrap();
    RenderHttp::nuevo(
        cliente,
        &format!("{base}/"),
        ReintentoRender {
            intentos,
            espera: Duration::from_millis(20),
        },
    )
}

/// Un pedido de dos láminas de plantilla.
fn pedido_laminas() -> PedidoLaminas {
    PedidoLaminas {
        id: "camp-1".into(),
        marca: "escuela".into(),
        familia: "niveles".into(),
        titulo: "Niveles de autonomía".into(),
        laminas: vec![
            json!({"type": "levels-cover", "title": "Niveles", "subtitle": "De 1 a 5"}).to_string(),
            json!({"type": "level", "number": 1, "text": "Haces lo que te dicen"}).to_string(),
        ],
        paleta: Some(Paleta {
            acento: Some("#00E98A".into()),
            ..Paleta::default()
        }),
    }
}

/// Un flyer de dos láminas: 4:5 con datos críticos y foto, y 9:16.
fn pedido_flyer() -> PedidoFlyer {
    let base = |aspecto, numero| LaminaFlyer {
        aspecto,
        numero,
        total: 2,
        antetitulo: Some("TALLER".into()),
        titular: "Fija tu precio".into(),
        apoyo: None,
        puntos: vec!["Costos".into(), "Margen".into()],
        datos: vec![DatoFlyer {
            campo: "Fecha".into(),
            valor: "Sábado 20".into(),
        }],
        llamada: Some("Inscríbete".into()),
        foto: None,
        requiere_persona: false,
        banderas: vec![],
    };
    let mut feed = base(AspectoFlyer::Feed4x5, 1);
    feed.foto = Some(FotoAutorizada {
        tipo_mime: "image/png".into(),
        bytes: PNG.to_vec(),
    });
    PedidoFlyer {
        marca: "escuela_renaser".into(),
        laminas: vec![feed, base(AspectoFlyer::Historia9x16, 2)],
        paleta: None,
    }
}

#[tokio::test]
async fn las_laminas_de_plantilla_llegan_en_png_con_el_cuerpo_que_espera_el_servicio() {
    let (base, vistos) = servicio(Modo::Correcto).await;
    let r = adaptador(&base, 2000, 1)
        .laminas(&pedido_laminas())
        .await
        .unwrap();
    assert!(r.correcto && r.problemas.is_empty());
    assert_eq!(r.laminas.len(), 2);
    assert!(
        r.laminas
            .iter()
            .all(|l| l.png == PNG && l.correcta && (l.ancho, l.alto) == (1080, 1350))
    );
    assert_eq!(r.laminas.iter().map(|l| l.numero).collect::<Vec<_>>(), [1, 2]);

    let cuerpo = vistos.lock().unwrap()[0].clone();
    assert_eq!(cuerpo["campaign"]["brand"], "escuela");
    assert_eq!(cuerpo["campaign"]["family"], "niveles");
    assert_eq!(cuerpo["campaign"]["slides"][1]["type"], "level");
    assert_eq!(cuerpo["palette"], json!({"accent": "#00E98A"}));
}

#[tokio::test]
async fn con_ok_falso_las_imagenes_llegan_y_los_problemas_dicen_que_lamina_y_por_que() {
    let (base, _) = servicio(Modo::ConProblemas).await;
    let r = adaptador(&base, 2000, 1)
        .laminas(&pedido_laminas())
        .await
        .unwrap();
    assert!(!r.correcto);
    assert_eq!(r.laminas.len(), 2, "las imágenes igual vienen");
    assert_eq!((r.laminas[0].correcta, r.laminas[1].correcta), (true, false));
    assert_eq!(r.problemas.len(), 1);
    assert_eq!(r.problemas[0].numero, 2);
    let motivos = r.problemas[0].motivos.join(" | ");
    assert!(
        motivos.contains("El texto supera su espacio: «Un titular larguísimo»"),
        "{motivos}"
    );
    assert!(
        motivos.contains("HTTP 404") && motivos.contains("RenaserSans"),
        "{motivos}"
    );
}

#[tokio::test]
async fn el_flyer_trae_la_lamina_4x5_y_la_9x16_con_su_foto_y_sus_datos_exactos() {
    let (base, vistos) = servicio(Modo::Correcto).await;
    let r = adaptador(&base, 2000, 1).flyer(&pedido_flyer()).await.unwrap();
    assert!(r.correcto);
    assert_eq!(
        r.laminas.iter().map(|l| (l.ancho, l.alto)).collect::<Vec<_>>(),
        [(1080, 1350), (1080, 1920)]
    );

    let cuerpo = vistos.lock().unwrap()[0].clone();
    assert_eq!(cuerpo["brand"], "escuela_renaser");
    assert_eq!(cuerpo["cards"][0]["aspect"], "4:5");
    assert_eq!(cuerpo["cards"][1]["aspect"], "9:16");
    assert_eq!(
        cuerpo["cards"][0]["critical"],
        json!([{"field": "Fecha", "value": "Sábado 20"}])
    );
    assert_eq!(cuerpo["cards"][0]["headline"], "Fija tu precio");
    let foto = cuerpo["cards"][0]["person_photo"].as_str().unwrap();
    assert_eq!(foto, format!("data:image/png;base64,{}", png_b64()));
    assert!(cuerpo["cards"][1]["person_photo"].is_null());
    assert!(cuerpo.get("palette").is_none());
}

#[tokio::test]
async fn el_flyer_con_problemas_los_reporta_por_lamina() {
    let (base, _) = servicio(Modo::ConProblemas).await;
    let r = adaptador(&base, 2000, 1).flyer(&pedido_flyer()).await.unwrap();
    assert!(!r.correcto);
    assert_eq!((r.laminas[0].correcta, r.laminas[1].correcta), (true, false));
    assert_eq!(r.problemas[0].numero, 2);
    assert_eq!(
        r.problemas[0].motivos,
        ["Texto o foto fuera de la zona segura", "falta_foto_autorizada"]
    );
}

#[tokio::test]
async fn un_503_se_reintenta_con_limite_y_despues_responde_ocupado() {
    let (base, vistos) = servicio(Modo::OcupadoAntesDeResponder(2)).await;
    let r = adaptador(&base, 2000, 3)
        .laminas(&pedido_laminas())
        .await
        .unwrap();
    assert!(r.correcto);
    assert_eq!(vistos.lock().unwrap().len(), 3, "dos 503 y el tercero bueno");

    let (base, vistos) = servicio(Modo::SiempreOcupado).await;
    let e = adaptador(&base, 2000, 3)
        .flyer(&pedido_flyer())
        .await
        .unwrap_err();
    assert_eq!(e, ErrorRender::Ocupado);
    assert_eq!(vistos.lock().unwrap().len(), 3, "no pasa del tope de intentos");

    let (base, vistos) = servicio(Modo::SiempreOcupado).await;
    assert_eq!(
        adaptador(&base, 2000, 1)
            .laminas(&pedido_laminas())
            .await
            .unwrap_err(),
        ErrorRender::Ocupado
    );
    assert_eq!(
        vistos.lock().unwrap().len(),
        1,
        "con un solo intento no reintenta"
    );
}

#[tokio::test]
async fn el_504_el_tiempo_vencido_y_el_servicio_caido_son_errores_distintos() {
    let (base, vistos) = servicio(Modo::Tiempo504).await;
    assert_eq!(
        adaptador(&base, 2000, 3)
            .laminas(&pedido_laminas())
            .await
            .unwrap_err(),
        ErrorRender::Tiempo
    );
    assert_eq!(vistos.lock().unwrap().len(), 1, "un 504 no se reintenta");

    let (base, _) = servicio(Modo::Lento).await;
    assert_eq!(
        adaptador(&base, 150, 3)
            .laminas(&pedido_laminas())
            .await
            .unwrap_err(),
        ErrorRender::Tiempo
    );

    let (base, _) = servicio(Modo::Falla500).await;
    assert_eq!(
        adaptador(&base, 2000, 3)
            .laminas(&pedido_laminas())
            .await
            .unwrap_err(),
        ErrorRender::NoDisponible
    );

    let escucha = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let apagado = format!("http://{}", escucha.local_addr().unwrap());
    drop(escucha);
    assert_eq!(
        adaptador(&apagado, 2000, 3)
            .laminas(&pedido_laminas())
            .await
            .unwrap_err(),
        ErrorRender::NoDisponible
    );
}

#[tokio::test]
async fn un_400_trae_los_motivos_del_servicio_y_no_se_reintenta() {
    let (base, vistos) = servicio(Modo::Rechazo400).await;
    let e = adaptador(&base, 2000, 3)
        .laminas(&pedido_laminas())
        .await
        .unwrap_err();
    assert_eq!(
        e,
        ErrorRender::Invalido(vec!["Lámina 1 (level): falta \"text\" (texto).".into()])
    );
    assert_eq!(vistos.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn lo_que_no_cumple_el_contrato_es_una_respuesta_invalida() {
    for modo in [Modo::JsonRoto, Modo::PngInvalido, Modo::UnaLaminaDeMenos] {
        let (base, _) = servicio(modo).await;
        let e = adaptador(&base, 2000, 1)
            .laminas(&pedido_laminas())
            .await
            .unwrap_err();
        assert_eq!(e, ErrorRender::RespuestaInvalida);
    }
    let (base, _) = servicio(Modo::UnaLaminaDeMenos).await;
    assert_eq!(
        adaptador(&base, 2000, 1)
            .flyer(&pedido_flyer())
            .await
            .unwrap_err(),
        ErrorRender::RespuestaInvalida
    );
}

#[tokio::test]
async fn un_pedido_que_no_se_puede_armar_se_rechaza_sin_llamar_al_servicio() {
    let (base, vistos) = servicio(Modo::Correcto).await;
    let render = adaptador(&base, 2000, 1);
    let mut p = pedido_laminas();
    p.laminas.push("[1, 2]".into());
    assert!(
        matches!(render.laminas(&p).await.unwrap_err(), ErrorRender::Invalido(m) if m[0].contains("Lámina 3"))
    );
    let mut f = pedido_flyer();
    f.laminas[0].foto = Some(FotoAutorizada {
        tipo_mime: "image/svg+xml".into(),
        bytes: b"<svg/>".to_vec(),
    });
    assert!(
        matches!(render.flyer(&f).await.unwrap_err(), ErrorRender::Invalido(m) if m[0].contains("PNG, JPEG o WebP"))
    );
    assert!(vistos.lock().unwrap().is_empty(), "no llegó nada al servicio");
}

#[tokio::test]
async fn los_errores_no_llevan_la_direccion_del_servicio() {
    let escucha = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let apagado = format!("http://{}", escucha.local_addr().unwrap());
    drop(escucha);
    let e = adaptador(&apagado, 500, 1)
        .laminas(&pedido_laminas())
        .await
        .unwrap_err();
    assert!(!format!("{e} {e:?}").contains("127.0.0.1"));
}
