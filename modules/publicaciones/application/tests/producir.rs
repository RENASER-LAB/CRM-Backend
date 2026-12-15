//! El arnés de punta a punta con dobles en memoria de todos los puertos (sin red ni cuota): los tres formatos hasta
//! «por aprobar», y cada camino que debe fallar o esperar. Aceptación de la spec 012: requisitos 3, 4, 6, 7 y 8.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod doble;

use doble::*;
use publicaciones_application::ports::outbound::{
    AspectoFlyer, ClavePrompt, ErrorModelo, ErrorRender, ProblemaRender,
};
use publicaciones_application::use_cases::{ErrorProducir, ProducirPublicacion, Tope};
use publicaciones_domain::{Estado, Formato};

/// Carga el guion de un carrusel de `n` láminas que pasan el juez a la primera.
fn guion_carrusel(b: &Banco, n: usize) {
    b.modelo
        .redactar(ClavePrompt::FuenteDeInvestigacion, Ok(&json_fuente(FRAGMENTO)))
        .redactar(ClavePrompt::CarruselEditorial, Ok(&json_carrusel(n)));
    for i in 0..n {
        b.modelo
            .pintar(Ok(vec![i as u8 + 1]))
            .juzgar(ClavePrompt::LaminaQa, Ok(juez_pasa()));
    }
}

async fn producir(
    b: &Banco,
    formato: &str,
) -> Result<publicaciones_application::use_cases::Producida, ErrorProducir> {
    b.productor().producir(EMPRESA, &entrada(formato)).await
}

#[tokio::test]
async fn el_carrusel_llega_por_aprobar_con_sus_laminas_hashtags_y_auditoria_de_la_ia() {
    let b = Banco::nuevo();
    guion_carrusel(&b, 3);
    let hecho = producir(&b, "carrusel").await.unwrap();
    assert_eq!((hecho.formato, hecho.laminas), (Formato::Carrusel, 3));
    let pubs = b.escritura.publicaciones();
    assert_eq!(pubs.len(), 1);
    let p = &pubs[0];
    // El agente deja por aprobar y nada más: nunca aprueba ni publica.
    assert_eq!(p.estado, Estado::PorAprobar);
    assert_eq!(p.archivos.len(), 3);
    assert_eq!(b.archivos.guardados(), 3);
    assert_eq!(p.nueva.autor, PERSONA);
    // El hashtag de la marca va primero y el repetido y el inválido no entran.
    let tags: Vec<_> = p
        .nueva
        .publicacion
        .hashtags()
        .iter()
        .map(|h| h.como_texto().to_owned())
        .collect();
    assert_eq!(tags, ["#EscuelaRenaser", "#Precios", "#gestion"]);
    let texto = p.nueva.publicacion.texto();
    assert!(texto.starts_with("Tu precio habla"), "{texto}");
    assert!(texto.ends_with("#EscuelaRenaser #Precios #gestion"), "{texto}");
    assert_eq!(p.nueva.publicacion.titulo(), "Título 1");
    // Cada guardado lleva a la IA como actor, a nombre de quien pidió, con su paso y el id del pedido.
    let auditorias = b.escritura.auditorias();
    let pasos: Vec<_> = auditorias
        .iter()
        .map(|a| a.herramienta.clone().unwrap())
        .collect();
    assert_eq!(
        pasos,
        [
            "redactar",
            "generar_imagen",
            "generar_imagen",
            "generar_imagen",
            "dejar_por_aprobar"
        ]
    );
    assert!(auditorias.iter().all(|a| {
        a.actor == publicaciones_application::ports::outbound::ActorAuditoria::Ia
            && a.usuario == Some(PERSONA)
            && a.id_pedido.as_deref() == Some("pedido-1")
    }));
    // La primera lámina va sola; las demás llevan la primera de referencia.
    assert_eq!(b.modelo.referencias(), [0, 1, 1]);
    assert!(b.modelo.prompts_de_imagen()[1].contains("2/3"));
}

#[tokio::test]
async fn la_cita_que_no_esta_en_la_fuente_no_frena_pero_deja_aviso() {
    let b = Banco::nuevo();
    b.modelo.redactar(
        ClavePrompt::FuenteDeInvestigacion,
        Ok(&json_fuente(
            "Una frase inventada que no está en ninguna transcripción",
        )),
    );
    b.modelo
        .redactar(ClavePrompt::CarruselEditorial, Ok(&json_carrusel(3)));
    for _ in 0..3 {
        b.modelo
            .pintar(Ok(PNG_A.to_vec()))
            .juzgar(ClavePrompt::LaminaQa, Ok(juez_pasa()));
    }
    let hecho = producir(&b, "carrusel").await.unwrap();
    assert!(
        hecho.avisos.iter().any(|a| a.contains("transcripción")),
        "{:?}",
        hecho.avisos
    );
}

#[tokio::test]
async fn sin_fragmentos_en_la_biblioteca_falla_sin_gastar_el_modelo() {
    let mut b = Banco::nuevo();
    b.fuentes.0.clear();
    assert_eq!(
        producir(&b, "carrusel").await.unwrap_err(),
        ErrorProducir::SinFuentes
    );
    assert_eq!(b.modelo.total_de_llamadas(), 0);
}

#[tokio::test]
async fn sin_regla_de_red_falla_con_motivo_y_antes_de_llamar_a_la_ia() {
    let mut b = Banco::nuevo();
    b.reglas = ReglasMem::default();
    assert_eq!(
        producir(&b, "carrusel").await.unwrap_err(),
        ErrorProducir::SinReglaDeRed
    );
    assert_eq!(b.modelo.total_de_llamadas(), 0);
    assert!(b.escritura.publicaciones().is_empty());
}

#[tokio::test]
async fn una_marca_archivada_no_se_produce() {
    let mut b = Banco::nuevo();
    b.marcas.marca.as_mut().unwrap().activa = false;
    assert_eq!(
        producir(&b, "imagen").await.unwrap_err(),
        ErrorProducir::MarcaNoDisponible
    );
}

#[tokio::test]
async fn un_json_invalido_se_reintenta_una_vez_y_luego_sigue() {
    let b = Banco::nuevo();
    b.modelo
        .redactar(ClavePrompt::FuenteDeInvestigacion, Ok(&json_fuente(FRAGMENTO)))
        .redactar(ClavePrompt::CarruselEditorial, Ok("esto no es json"))
        .redactar(ClavePrompt::CarruselEditorial, Ok(&json_carrusel(3)));
    for _ in 0..3 {
        b.modelo
            .pintar(Ok(PNG_A.to_vec()))
            .juzgar(ClavePrompt::LaminaQa, Ok(juez_pasa()));
    }
    producir(&b, "carrusel").await.unwrap();
    assert_eq!(b.modelo.llamadas_de(ClavePrompt::CarruselEditorial), 2);
}

#[tokio::test]
async fn un_json_invalido_dos_veces_falla_y_no_guarda_nada() {
    let b = Banco::nuevo();
    b.modelo
        .redactar(ClavePrompt::FuenteDeInvestigacion, Ok(&json_fuente(FRAGMENTO)))
        .redactar(ClavePrompt::CarruselEditorial, Ok("{}"))
        .redactar(ClavePrompt::CarruselEditorial, Ok(r#"{"publications": []}"#));
    let e = producir(&b, "carrusel").await.unwrap_err();
    assert!(
        matches!(e, ErrorProducir::SalidaInvalida { paso: "redactar", .. }),
        "{e:?}"
    );
    assert_eq!(b.modelo.llamadas_de(ClavePrompt::CarruselEditorial), 2);
    assert!(b.escritura.publicaciones().is_empty());
    assert_eq!(b.archivos.guardados(), 0);
}

#[tokio::test]
async fn menos_laminas_que_el_minimo_cuenta_como_salida_invalida() {
    let b = Banco::nuevo();
    b.modelo
        .redactar(ClavePrompt::FuenteDeInvestigacion, Ok(&json_fuente(FRAGMENTO)));
    b.modelo
        .redactar(ClavePrompt::CarruselEditorial, Ok(&json_carrusel(2)));
    b.modelo
        .redactar(ClavePrompt::CarruselEditorial, Ok(&json_carrusel(2)));
    let e = producir(&b, "carrusel").await.unwrap_err();
    assert!(matches!(e, ErrorProducir::SalidaInvalida { .. }), "{e:?}");
}

#[tokio::test]
async fn una_cantidad_pedida_fuera_del_rango_de_la_cuenta_no_se_produce() {
    let b = Banco::nuevo();
    let mut e = entrada("carrusel");
    e.laminas = Some(12);
    let r = b.productor().producir(EMPRESA, &e).await.unwrap_err();
    assert!(matches!(r, ErrorProducir::PedidoIncompleto(_)), "{r:?}");
    assert_eq!(b.modelo.total_de_llamadas(), 0);
}

#[tokio::test]
async fn el_juez_reprueba_y_se_reintenta_una_sola_vez_con_sus_correcciones() {
    let b = Banco::nuevo();
    b.modelo
        .redactar(ClavePrompt::FuenteDeInvestigacion, Ok(&json_fuente(FRAGMENTO)))
        .redactar(ClavePrompt::CarruselEditorial, Ok(&json_carrusel(3)));
    // Lámina 1: falla y pasa al reintento; láminas 2 y 3 pasan.
    b.modelo
        .pintar(Ok(vec![1]))
        .juzgar(
            ClavePrompt::LaminaQa,
            Ok(&juez_falla("Corrige la tilde del titular")),
        )
        .pintar(Ok(vec![2]))
        .juzgar(ClavePrompt::LaminaQa, Ok(juez_pasa()));
    for _ in 0..2 {
        b.modelo
            .pintar(Ok(vec![3]))
            .juzgar(ClavePrompt::LaminaQa, Ok(juez_pasa()));
    }
    producir(&b, "carrusel").await.unwrap();
    let prompts = b.modelo.prompts_de_imagen();
    assert_eq!(prompts.len(), 4);
    assert!(!prompts[0].contains("CORRECCIONES"));
    assert!(
        prompts[1].contains("CORRECCIONES OBLIGATORIAS") && prompts[1].contains("tilde del titular"),
        "{}",
        prompts[1]
    );
}

#[tokio::test]
async fn si_tampoco_pasa_en_el_reintento_falla_y_no_se_entrega_nada() {
    let b = Banco::nuevo();
    b.modelo
        .redactar(ClavePrompt::FuenteDeInvestigacion, Ok(&json_fuente(FRAGMENTO)))
        .redactar(ClavePrompt::CarruselEditorial, Ok(&json_carrusel(3)));
    for _ in 0..2 {
        b.modelo
            .pintar(Ok(vec![1]))
            .juzgar(ClavePrompt::LaminaQa, Ok(&juez_falla("Arregla")));
    }
    let e = producir(&b, "carrusel").await.unwrap_err();
    assert!(
        matches!(e, ErrorProducir::ControlDeCalidad { lamina: 1, .. }),
        "{e:?}"
    );
    // Solo hubo un reintento: dos imágenes, no tres.
    assert_eq!(b.modelo.prompts_de_imagen().len(), 2);
    assert!(b.escritura.publicaciones().is_empty());
}

#[tokio::test]
async fn un_personaje_con_derechos_no_pasa_aunque_el_juez_diga_pass() {
    let b = Banco::nuevo();
    b.modelo
        .redactar(ClavePrompt::FuenteDeInvestigacion, Ok(&json_fuente(FRAGMENTO)))
        .redactar(ClavePrompt::CarruselEditorial, Ok(&json_carrusel(3)));
    let con_personaje = r#"{"verdict":"pass","protected_characters":["Mickey Mouse"]}"#;
    for _ in 0..2 {
        b.modelo
            .pintar(Ok(vec![1]))
            .juzgar(ClavePrompt::LaminaQa, Ok(con_personaje));
    }
    let e = producir(&b, "carrusel").await.unwrap_err();
    assert!(
        matches!(e, ErrorProducir::ControlDeCalidad { lamina: 1, .. }),
        "{e:?}"
    );
}

#[tokio::test]
async fn un_juez_caido_cuenta_como_no_pasa_y_gasta_el_reintento() {
    let b = Banco::nuevo();
    b.modelo
        .redactar(ClavePrompt::FuenteDeInvestigacion, Ok(&json_fuente(FRAGMENTO)))
        .redactar(ClavePrompt::CarruselEditorial, Ok(&json_carrusel(3)));
    b.modelo
        .pintar(Ok(vec![1]))
        .juzgar(ClavePrompt::LaminaQa, Err(ErrorModelo::Tiempo));
    b.modelo
        .pintar(Ok(vec![1]))
        .juzgar(ClavePrompt::LaminaQa, Ok("no es json"));
    let e = producir(&b, "carrusel").await.unwrap_err();
    assert!(
        matches!(e, ErrorProducir::ControlDeCalidad { lamina: 1, .. }),
        "{e:?}"
    );
}

#[tokio::test]
async fn sin_cupo_el_trabajo_espera_y_no_hace_mas_llamadas() {
    let b = Banco::nuevo();
    b.modelo
        .redactar(ClavePrompt::FuenteDeInvestigacion, Ok(&json_fuente(FRAGMENTO)))
        .redactar(ClavePrompt::CarruselEditorial, Ok(&json_carrusel(3)));
    let vuelve = time::OffsetDateTime::UNIX_EPOCH + time::Duration::days(30_000);
    b.modelo.pintar(Err(ErrorModelo::SinCupo {
        vuelve_en: Some(vuelve),
    }));
    let e = producir(&b, "carrusel").await.unwrap_err();
    assert_eq!(
        e,
        ErrorProducir::SinCupo {
            vuelve_en: Some(vuelve)
        }
    );
    // Redactó dos veces y pidió una imagen: nada después del 429.
    assert_eq!(b.modelo.total_de_llamadas(), 3);
    assert!(b.escritura.publicaciones().is_empty());
}

#[tokio::test]
async fn la_sesion_vencida_del_juez_se_devuelve_tal_cual() {
    let b = Banco::nuevo();
    b.modelo
        .redactar(ClavePrompt::FuenteDeInvestigacion, Ok(&json_fuente(FRAGMENTO)))
        .redactar(ClavePrompt::CarruselEditorial, Ok(&json_carrusel(3)));
    b.modelo
        .pintar(Ok(vec![1]))
        .juzgar(ClavePrompt::LaminaQa, Err(ErrorModelo::SesionVencida));
    assert_eq!(
        producir(&b, "carrusel").await.unwrap_err(),
        ErrorProducir::SesionVencida
    );
}

#[tokio::test]
async fn el_tope_de_pasos_detiene_el_trabajo() {
    let mut b = Banco::nuevo();
    b.topes.pasos = 3;
    guion_carrusel(&b, 3);
    assert_eq!(
        producir(&b, "carrusel").await.unwrap_err(),
        ErrorProducir::TopeSuperado(Tope::Pasos)
    );
    assert!(b.escritura.publicaciones().is_empty());
}

#[tokio::test]
async fn el_tope_de_imagenes_detiene_el_trabajo() {
    let mut b = Banco::nuevo();
    b.topes.imagenes = 2;
    guion_carrusel(&b, 3);
    assert_eq!(
        producir(&b, "carrusel").await.unwrap_err(),
        ErrorProducir::TopeSuperado(Tope::Imagenes)
    );
    assert_eq!(b.modelo.prompts_de_imagen().len(), 2);
}

#[tokio::test]
async fn el_tope_de_tiempo_detiene_el_trabajo() {
    let mut b = Banco::nuevo();
    // Cada lectura del reloj avanza dos horas y el tope es de una.
    b.entorno = EntornoDoble::nuevo(7200);
    guion_carrusel(&b, 3);
    assert_eq!(
        producir(&b, "carrusel").await.unwrap_err(),
        ErrorProducir::TopeSuperado(Tope::Tiempo)
    );
}

#[tokio::test]
async fn el_carrusel_con_plantilla_usa_render_sin_pintar_ni_juzgar() {
    let mut b = Banco::nuevo();
    b.marcas.marca.as_mut().unwrap().plantilla_render = Some("escuela_renaser".into());
    b.render = RenderDoble::default().con_laminas(Ok(render_ok(3)));
    b.modelo
        .redactar(ClavePrompt::FuenteDeInvestigacion, Ok(&json_fuente(FRAGMENTO)))
        .redactar(ClavePrompt::CarruselPlantillas, Ok(&json_plantillas(3)));
    let hecho = producir(&b, "carrusel").await.unwrap();
    assert_eq!(hecho.laminas, 3);
    assert_eq!(hecho.imagenes, 0);
    assert!(b.modelo.prompts_de_imagen().is_empty());
    let pedidos = b.render.pedidos_laminas.lock().unwrap();
    assert_eq!(pedidos.len(), 1);
    assert_eq!(
        (pedidos[0].marca.as_str(), pedidos[0].familia.as_str()),
        ("escuela_renaser", "niveles")
    );
    assert_eq!(pedidos[0].laminas.len(), 3);
    // Solo quedan los campos del tipo de lámina, y el título sin marcas de negrita.
    assert!(pedidos[0].laminas[0].contains("levels-cover") && !pedidos[0].laminas[0].contains("rows"));
    drop(pedidos);
    assert_eq!(b.escritura.publicaciones()[0].estado, Estado::PorAprobar);
    assert_eq!(
        b.escritura.publicaciones()[0].nueva.publicacion.titulo(),
        "Portada clave"
    );
}

#[tokio::test]
async fn una_lamina_de_plantilla_incorrecta_no_se_entrega() {
    let mut b = Banco::nuevo();
    b.marcas.marca.as_mut().unwrap().plantilla_render = Some("escuela_renaser".into());
    let mut malo = render_ok(3);
    malo.correcto = false;
    malo.problemas = vec![ProblemaRender {
        numero: 2,
        motivos: vec!["el texto no cabe".into()],
    }];
    b.render = RenderDoble::default().con_laminas(Ok(malo));
    b.modelo
        .redactar(ClavePrompt::FuenteDeInvestigacion, Ok(&json_fuente(FRAGMENTO)))
        .redactar(ClavePrompt::CarruselPlantillas, Ok(&json_plantillas(3)));
    let e = producir(&b, "carrusel").await.unwrap_err();
    assert!(
        matches!(e, ErrorProducir::ControlDeCalidad { lamina: 2, .. }),
        "{e:?}"
    );
    assert!(b.escritura.publicaciones().is_empty());
}

#[tokio::test]
async fn si_render_no_responde_el_trabajo_falla_con_ese_error() {
    let mut b = Banco::nuevo();
    b.marcas.marca.as_mut().unwrap().plantilla_render = Some("escuela_renaser".into());
    b.render = RenderDoble::default().con_laminas(Err(ErrorRender::Ocupado));
    b.modelo
        .redactar(ClavePrompt::FuenteDeInvestigacion, Ok(&json_fuente(FRAGMENTO)))
        .redactar(ClavePrompt::CarruselPlantillas, Ok(&json_plantillas(3)));
    assert_eq!(
        producir(&b, "carrusel").await.unwrap_err(),
        ErrorProducir::Render(ErrorRender::Ocupado)
    );
}

#[tokio::test]
async fn el_post_llega_por_aprobar_con_una_imagen_sin_texto() {
    let b = Banco::nuevo();
    b.modelo
        .redactar(ClavePrompt::PostCreativo, Ok(&json_post("instagram")))
        .pintar(Ok(PNG_A.to_vec()))
        .juzgar(ClavePrompt::LaminaQa, Ok(juez_pasa()));
    let hecho = producir(&b, "imagen").await.unwrap();
    assert_eq!((hecho.formato, hecho.laminas), (Formato::Imagen, 1));
    let p = &b.escritura.publicaciones()[0];
    assert_eq!(p.estado, Estado::PorAprobar);
    assert_eq!(p.nueva.publicacion.titulo(), "Precio justo");
    assert!(b.modelo.prompts_de_imagen()[0].contains("balanza"));
}

#[tokio::test]
async fn un_post_sin_la_variante_de_la_red_pedida_se_rechaza() {
    let b = Banco::nuevo();
    b.modelo
        .redactar(ClavePrompt::PostCreativo, Ok(&json_post("tiktok")))
        .redactar(ClavePrompt::PostCreativo, Ok(&json_post("facebook")));
    let e = producir(&b, "imagen").await.unwrap_err();
    assert!(matches!(e, ErrorProducir::SalidaInvalida { .. }), "{e:?}");
}

/// Carga el guion de un flyer cuyas dos láminas pasan el juez.
fn guion_flyer(b: &Banco) {
    b.modelo.redactar(ClavePrompt::FlyerEditorial, Ok(&json_flyer()));
    for _ in 0..2 {
        b.modelo.pintar(Ok(PNG_A.to_vec())).juzgar(
            ClavePrompt::FlyerQa,
            Ok(&juez_flyer("pass", "Sábado 20 de enero", "")),
        );
    }
}

#[tokio::test]
async fn el_flyer_son_dos_laminas_4x5_y_9x16_con_los_datos_del_sistema() {
    let b = Banco::nuevo();
    guion_flyer(&b);
    let hecho = producir(&b, "flyer").await.unwrap();
    assert_eq!((hecho.formato, hecho.laminas), (Formato::Flyer, 2));
    let p = &b.escritura.publicaciones()[0];
    assert_eq!(p.estado, Estado::PorAprobar);
    assert_eq!(p.nueva.publicacion.titulo(), "Taller de precios");
    let titulos: Vec<_> = p
        .nueva
        .publicacion
        .laminas()
        .iter()
        .map(|l| l.titulo().unwrap().to_owned())
        .collect();
    assert_eq!(titulos, ["Feed 4:5", "Historia 9:16"]);
    let prompts = b.modelo.prompts_de_imagen();
    assert!(
        prompts[0].contains("4:5") && !prompts[0].contains("14%"),
        "{}",
        prompts[0]
    );
    assert!(
        prompts[1].contains("9:16") && prompts[1].contains("14%"),
        "{}",
        prompts[1]
    );
    // Los datos críticos salen tal cual los escribió el equipo, no los reescribe el modelo.
    assert!(prompts[0].contains("Fecha: \"Sábado 20 de enero\"") && prompts[0].contains("Precio: \"S/ 50\""));
}

#[tokio::test]
async fn el_codigo_manda_sobre_el_juez_un_dato_mal_leido_reprueba_aunque_diga_pass() {
    let b = Banco::nuevo();
    b.modelo.redactar(ClavePrompt::FlyerEditorial, Ok(&json_flyer()));
    // Lámina 1: dice pass pero leyó mal la fecha; el reintento edita la imagen anterior y pasa.
    b.modelo
        .pintar(Ok(PNG_A.to_vec()))
        .juzgar(
            ClavePrompt::FlyerQa,
            Ok(&juez_flyer("pass", "Sabado 21 de enero", "")),
        )
        .pintar(Ok(PNG_B.to_vec()))
        .juzgar(
            ClavePrompt::FlyerQa,
            Ok(&juez_flyer("pass", "Sábado 20 de enero", "")),
        );
    b.modelo.pintar(Ok(PNG_A.to_vec())).juzgar(
        ClavePrompt::FlyerQa,
        Ok(&juez_flyer("pass", "Sábado 20 de enero", "")),
    );
    producir(&b, "flyer").await.unwrap();
    let prompts = b.modelo.prompts_de_imagen();
    assert_eq!(prompts.len(), 3);
    assert!(
        prompts[1].contains("Fecha debe decir exactamente \"Sábado 20 de enero\""),
        "{}",
        prompts[1]
    );
    assert!(prompts[1].contains("Edita la imagen adjunta"));
    // El reintento lleva la imagen anterior como referencia.
    assert_eq!(b.modelo.referencias(), [0, 1, 0]);
}

#[tokio::test]
async fn el_flyer_que_no_pasa_ni_en_el_reintento_falla() {
    let b = Banco::nuevo();
    b.modelo.redactar(ClavePrompt::FlyerEditorial, Ok(&json_flyer()));
    for _ in 0..2 {
        b.modelo
            .pintar(Ok(PNG_A.to_vec()))
            .juzgar(ClavePrompt::FlyerQa, Ok(&juez_flyer("pass", "Otro día", "")));
    }
    let e = producir(&b, "flyer").await.unwrap_err();
    assert!(
        matches!(e, ErrorProducir::ControlDeCalidad { lamina: 1, .. }),
        "{e:?}"
    );
    assert!(b.escritura.publicaciones().is_empty());
}

#[tokio::test]
async fn el_flyer_con_plantilla_se_dibuja_en_render_con_las_dos_medidas() {
    let mut b = Banco::nuevo();
    b.marcas.marca.as_mut().unwrap().plantilla_render = Some("escuela_renaser".into());
    let mut r = render_ok(2);
    r.laminas[1].alto = 1920;
    b.render = RenderDoble::default().con_flyer(Ok(r));
    b.modelo.redactar(ClavePrompt::FlyerEditorial, Ok(&json_flyer()));
    let hecho = producir(&b, "flyer").await.unwrap();
    assert_eq!((hecho.laminas, hecho.imagenes), (2, 0));
    let pedidos = b.render.pedidos_flyer.lock().unwrap();
    let aspectos: Vec<_> = pedidos[0].laminas.iter().map(|l| l.aspecto).collect();
    assert_eq!(aspectos, [AspectoFlyer::Feed4x5, AspectoFlyer::Historia9x16]);
    assert!(
        pedidos[0].laminas[0]
            .datos
            .iter()
            .any(|d| d.campo == "Fecha" && d.valor == "Sábado 20 de enero")
    );
    assert!(pedidos[0].laminas[0].datos.iter().all(|d| d.campo != "Título"));
    assert_eq!(pedidos[0].laminas[0].titular, "Taller de precios");
    assert!(b.modelo.prompts_de_imagen().is_empty());
}

#[tokio::test]
async fn un_flyer_sin_evento_no_se_produce() {
    let b = Banco::nuevo();
    let mut e = entrada("flyer");
    e.evento = None;
    let r = b.productor().producir(EMPRESA, &e).await.unwrap_err();
    assert!(matches!(r, ErrorProducir::PedidoIncompleto(_)), "{r:?}");
}

#[tokio::test]
async fn un_dato_largo_o_un_caption_sin_los_datos_exactos_dejan_aviso() {
    let b = Banco::nuevo();
    let mut flyer = serde_json::from_str::<serde_json::Value>(&json_flyer()).unwrap();
    flyer["publications"][0]["caption"] = "Te esperamos pronto.".into();
    b.modelo
        .redactar(ClavePrompt::FlyerEditorial, Ok(&flyer.to_string()));
    for _ in 0..2 {
        b.modelo.pintar(Ok(PNG_A.to_vec())).juzgar(
            ClavePrompt::FlyerQa,
            Ok(&juez_flyer("pass", "Sábado 20 de enero", "")),
        );
    }
    let hecho = producir(&b, "flyer").await.unwrap();
    assert!(
        hecho.avisos.iter().any(|a| a.contains("exactos")),
        "{:?}",
        hecho.avisos
    );
}

#[tokio::test]
async fn un_caption_mas_largo_que_el_tope_de_la_red_deja_aviso_sin_cortarlo() {
    let mut b = Banco::nuevo();
    b.reglas = ReglasMem::instagram(10, 30);
    b.modelo
        .redactar(ClavePrompt::PostCreativo, Ok(&json_post("instagram")))
        .pintar(Ok(PNG_A.to_vec()))
        .juzgar(ClavePrompt::LaminaQa, Ok(juez_pasa()));
    let hecho = producir(&b, "imagen").await.unwrap();
    assert!(
        hecho.avisos.iter().any(|a| a.contains("30")),
        "{:?}",
        hecho.avisos
    );
}

#[tokio::test]
async fn reanudar_un_pedido_ya_entregado_no_duplica_ni_falla() {
    let b = Banco::nuevo();
    guion_carrusel(&b, 3);
    producir(&b, "carrusel").await.unwrap();
    // El mismo trabajo vuelve a correr (por ejemplo, cayó antes de cerrarse): la publicación ya está por aprobar.
    guion_carrusel(&b, 3);
    producir(&b, "carrusel").await.unwrap();
    assert_eq!(b.escritura.publicaciones().len(), 1);
    assert_eq!(b.escritura.publicaciones()[0].estado, Estado::PorAprobar);
}

#[tokio::test]
async fn un_borrador_viejo_con_otro_texto_no_se_mezcla_con_imagenes_nuevas() {
    let b = Banco::nuevo();
    guion_carrusel(&b, 3);
    producir(&b, "carrusel").await.unwrap();
    // Dejamos el borrador como si el intento anterior se hubiera caído antes de terminar, con otro texto.
    let mut guardada = b.escritura.publicaciones().remove(0);
    guardada.nueva.publicacion = publicaciones_domain::Publicacion::reconstruir(
        Formato::Carrusel,
        publicaciones_domain::Proporcion::Retrato,
        "Otro título".into(),
        "Otro texto".into(),
        guardada.nueva.publicacion.hashtags().clone(),
        guardada.nueva.publicacion.laminas().clone(),
        Estado::Borrador,
    );
    let b2 = Banco::nuevo();
    b2.escritura.sembrar(guardada.nueva, Estado::Borrador);
    guion_carrusel(&b2, 3);
    let e = producir(&b2, "carrusel").await.unwrap_err();
    assert!(matches!(e, ErrorProducir::Guardado(_)), "{e:?}");
}
