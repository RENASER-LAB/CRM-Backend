//! Pruebas del procesador del trabajador con dobles: el recorrido pedir → procesar → revisión, la transcripción única (041-R6),
//! las correcciones y los topes (R9), el permiso de uso en cada paso (R5), el retomar y el arriendo perdido (R11), el perfil
//! de marca (R12), la skill usada (R13) y la auditoría (R14).

#![allow(clippy::unwrap_used)]

mod doble;

use doble::*;
use std::time::Duration;
use studios_application::ports::outbound::{ColaProducciones, ErrorPaso};
use studios_application::use_cases::{Limites, Procesador, ResultadoProcesar};
use studios_domain::{Estado, Etapa};

type Proc = Procesador<Mundo, Mundo, Mundo, Mundo, Mundo, Pasos, Pasos, Pasos, Mundo, Mundo>;

/// El procesador sobre un mundo y un guion de pasos.
fn procesador(m: &Mundo, p: &Pasos, limites: Limites) -> Proc {
    Procesador::nuevo(
        m.clone(),
        m.clone(),
        m.clone(),
        m.clone(),
        m.clone(),
        p.clone(),
        p.clone(),
        p.clone(),
        m.clone(),
        m.clone(),
        limites,
    )
}

/// Un guion con esos planes y controles.
fn guion(planes: Vec<Result<Vec<studios_domain::Corte>, ErrorPaso>>, controles: Vec<Vec<String>>) -> Pasos {
    let p = Pasos::default();
    {
        let mut g = p.0.lock().unwrap();
        g.planes = planes;
        g.controles = controles;
    }
    p
}

#[tokio::test]
async fn una_produccion_va_de_pendiente_a_revision_con_su_video_y_su_skill() {
    // Aceptación: 041-R3
    // Aceptación: 041-R13
    let m = Mundo::con_material();
    let pasos = guion(vec![Ok(plan_bueno())], vec![vec![]]);
    let id = m.producir("Reel de bienvenida", 30_000);
    let r = procesador(&m, &pasos, Limites::default())
        .procesar_siguiente()
        .await
        .unwrap();
    assert_eq!(r, ResultadoProcesar::Revision(id));
    let p = m.produccion(id);
    assert_eq!((p.estado(), p.etapa()), (Estado::Revision, Etapa::Revision));
    assert!(p.ruta_video().unwrap().ends_with(".mp4"));
    assert_eq!(p.guardada().skill, Some(("reels".into(), "1".into())));
    assert_eq!(
        m.auditorias("enviar_a_revision"),
        1,
        "041-R14: el cambio de estado del sistema deja rastro"
    );
    assert_eq!(
        procesador(&m, &pasos, Limites::default())
            .procesar_siguiente()
            .await
            .unwrap(),
        ResultadoProcesar::SinTrabajo
    );
}

#[tokio::test]
async fn la_transcripcion_se_guarda_una_sola_vez_aunque_haya_dos_producciones() {
    // Aceptación: 041-R6
    let m = Mundo::con_material();
    let pasos = guion(vec![Ok(plan_bueno())], vec![vec![]]);
    m.producir("uno", 30_000);
    m.producir("dos", 30_000);
    let proc = procesador(&m, &pasos, Limites::default());
    proc.procesar_siguiente().await.unwrap();
    proc.procesar_siguiente().await.unwrap();
    assert_eq!(pasos.0.lock().unwrap().llamadas_transcribir, 1);
    assert_eq!(m.0.lock().unwrap().transcripciones.len(), 1);
}

#[tokio::test]
async fn un_plan_que_no_cumple_se_corrige_y_nunca_se_monta_hasta_que_cumple() {
    // Aceptación: 041-R9
    let m = Mundo::con_material();
    let pasos = guion(vec![Ok(plan_corto()), Ok(plan_bueno())], vec![vec![]]);
    let id = m.producir("orden", 30_000);
    let r = procesador(&m, &pasos, Limites::default())
        .procesar_siguiente()
        .await
        .unwrap();
    assert_eq!(r, ResultadoProcesar::Revision(id));
    let g = pasos.0.lock().unwrap();
    assert_eq!(
        (g.llamadas_planear, g.llamadas_montar),
        (2, 1),
        "el plan corto no se montó"
    );
    assert!(
        g.ultimo_encargo
            .as_ref()
            .unwrap()
            .correccion
            .as_deref()
            .unwrap()
            .contains("plan dura")
    );
    drop(g);
    assert_eq!(m.produccion(id).correcciones(), 1);
    let planes = &m.0.lock().unwrap().planes;
    assert_eq!(planes[0].2.resultado, "plan_invalido");
}

#[tokio::test]
async fn con_dos_correcciones_gastadas_la_tercera_falla_con_motivo() {
    // Aceptación: 041-R9
    let m = Mundo::con_material();
    let pasos = guion(vec![Ok(plan_corto())], vec![vec![]]);
    let id = m.producir("orden", 30_000);
    let r = procesador(&m, &pasos, Limites::default())
        .procesar_siguiente()
        .await
        .unwrap();
    assert_eq!(r, ResultadoProcesar::Fallida(id));
    let p = m.produccion(id);
    assert_eq!(p.estado(), Estado::Fallida);
    assert!(p.motivo_fallo().unwrap().contains("correcciones"));
    assert_eq!(
        pasos.0.lock().unwrap().llamadas_planear,
        3,
        "el original y dos correcciones"
    );
    assert_eq!(pasos.0.lock().unwrap().llamadas_montar, 0);
}

#[tokio::test]
async fn un_control_de_calidad_que_falla_gasta_una_correccion() {
    // Aceptación: 041-R9
    let m = Mundo::con_material();
    let pasos = guion(
        vec![Ok(plan_bueno())],
        vec![vec!["sin pista de audio".into()], vec![]],
    );
    let id = m.producir("orden", 30_000);
    assert_eq!(
        procesador(&m, &pasos, Limites::default())
            .procesar_siguiente()
            .await
            .unwrap(),
        ResultadoProcesar::Revision(id)
    );
    assert_eq!(m.produccion(id).correcciones(), 1);
    assert_eq!(pasos.0.lock().unwrap().llamadas_montar, 2);
}

#[tokio::test]
async fn sin_cupo_de_ia_espera_sin_gastar_correcciones_y_luego_sigue() {
    // Aceptación: 041-R9
    let m = Mundo::con_material();
    let pasos = guion(vec![Err(ErrorPaso::SinIa), Ok(plan_bueno())], vec![vec![]]);
    let id = m.producir("orden", 30_000);
    let proc = procesador(&m, &pasos, Limites::default());
    assert_eq!(
        proc.procesar_siguiente().await.unwrap(),
        ResultadoProcesar::Esperando(id)
    );
    let p = m.produccion(id);
    assert_eq!(
        (p.estado(), p.correcciones(), p.etapa()),
        (Estado::Pendiente, 0, Etapa::Planear)
    );
    // La espera sin IA no se acaba sola en el mismo instante: mientras dura, la cola no la ofrece.
    assert_eq!(
        proc.procesar_siguiente().await.unwrap(),
        ResultadoProcesar::SinTrabajo
    );
    m.0.lock().unwrap().ahora = Some(hora() + time::Duration::hours(1));
    assert_eq!(
        proc.procesar_siguiente().await.unwrap(),
        ResultadoProcesar::Revision(id)
    );
    assert_eq!(
        pasos.0.lock().unwrap().llamadas_transcribir,
        1,
        "no se vuelve a transcribir"
    );
}

#[tokio::test]
async fn el_tope_de_pasos_y_el_de_tiempo_hacen_fallar_con_motivo() {
    // Aceptación: 041-R9
    let m = Mundo::con_material();
    let pasos = guion(vec![Ok(plan_bueno())], vec![vec![]]);
    let id = m.producir("orden", 30_000);
    let corto = Limites {
        max_pasos: 2,
        ..Limites::default()
    };
    assert_eq!(
        procesador(&m, &pasos, corto).procesar_siguiente().await.unwrap(),
        ResultadoProcesar::Fallida(id)
    );
    assert!(m.produccion(id).motivo_fallo().unwrap().contains("pasos"));

    let m = Mundo::con_material();
    let pasos = guion(vec![Ok(plan_bueno())], vec![vec![]]);
    let id = m.producir("orden", 30_000);
    let reloj = m.clone();
    pasos.0.lock().unwrap().al_planear = Some(Box::new(move || {
        reloj.0.lock().unwrap().ahora = Some(hora() + time::Duration::hours(3));
    }));
    let r = procesador(
        &m,
        &pasos,
        Limites {
            max_tiempo: Duration::from_secs(60),
            ..Limites::default()
        },
    )
    .procesar_siguiente()
    .await
    .unwrap();
    assert_eq!(r, ResultadoProcesar::Fallida(id));
    assert!(m.produccion(id).motivo_fallo().unwrap().contains("tiempo"));
    assert_eq!(pasos.0.lock().unwrap().llamadas_montar, 0);
}

#[tokio::test]
async fn sin_permiso_de_uso_vigente_no_se_envia_a_la_ia_ni_se_monta() {
    // Aceptación: 041-R5
    // Seguridad: el permiso de uso se comprueba otra vez en el trabajador, no solo al pedir
    let m = Mundo::con_material();
    let pasos = guion(vec![Ok(plan_bueno())], vec![vec![]]);
    let id = m.producir("orden", 30_000);
    m.cambiar_permiso(MATERIAL, true, Some(hora() - time::Duration::hours(1)));
    assert_eq!(
        procesador(&m, &pasos, Limites::default())
            .procesar_siguiente()
            .await
            .unwrap(),
        ResultadoProcesar::Fallida(id)
    );
    let g = pasos.0.lock().unwrap();
    assert_eq!(
        (g.llamadas_planear, g.llamadas_montar, g.llamadas_transcribir),
        (0, 0, 0)
    );
    assert!(
        m.produccion(id)
            .motivo_fallo()
            .unwrap()
            .contains("permiso de uso")
    );
}

#[tokio::test]
async fn si_el_permiso_vence_mientras_el_agente_planea_no_se_monta() {
    // Aceptación: 041-R5
    // Seguridad: el permiso que vence después de pedir y de planear tampoco se monta
    let m = Mundo::con_material();
    let pasos = guion(vec![Ok(plan_bueno())], vec![vec![]]);
    let id = m.producir("orden", 30_000);
    let mundo = m.clone();
    pasos.0.lock().unwrap().al_planear = Some(Box::new(move || mundo.cambiar_permiso(MATERIAL, false, None)));
    assert_eq!(
        procesador(&m, &pasos, Limites::default())
            .procesar_siguiente()
            .await
            .unwrap(),
        ResultadoProcesar::Fallida(id)
    );
    let g = pasos.0.lock().unwrap();
    assert_eq!((g.llamadas_planear, g.llamadas_montar), (1, 0));
}

#[tokio::test]
async fn tras_un_reinicio_se_retoma_en_la_etapa_guardada_sin_repetir_lo_hecho() {
    // Aceptación: 041-R11
    let m = Mundo::con_material();
    let pasos = guion(vec![Ok(plan_bueno())], vec![vec![]]);
    let primera = procesador(&m, &pasos, Limites::default());
    let id = m.producir("orden", 30_000);
    // Se cortó justo al empezar a montar: etapa «montar», plan guardado y transcripción hecha.
    let mut g = m.produccion(id).guardada().clone();
    g.etapa = Etapa::Montar;
    m.0.lock().unwrap().producciones[0] = studios_domain::Produccion::restaurar(g);
    m.0.lock().unwrap().planes.push((
        id,
        1,
        studios_application::ports::outbound::PlanGuardado {
            titulo: "Plan".into(),
            cortes: plan_bueno(),
            con_subtitulos: true,
            resultado: "plan_aprobado",
            problemas: vec![],
        },
    ));
    assert_eq!(
        primera.procesar_siguiente().await.unwrap(),
        ResultadoProcesar::Revision(id)
    );
    let g = pasos.0.lock().unwrap();
    assert_eq!(
        (g.llamadas_transcribir, g.llamadas_planear, g.llamadas_montar),
        (0, 0, 1)
    );
}

#[tokio::test]
async fn si_la_cancelan_o_pierde_el_arriendo_se_abandona_sin_montar() {
    // Aceptación: 041-R11
    let m = Mundo::con_material();
    let pasos = guion(vec![Ok(plan_bueno())], vec![vec![]]);
    let id = m.producir("orden", 30_000);
    let mundo = m.clone();
    pasos.0.lock().unwrap().al_planear = Some(Box::new(move || mundo.0.lock().unwrap().perdidas = true));
    assert_eq!(
        procesador(&m, &pasos, Limites::default())
            .procesar_siguiente()
            .await
            .unwrap(),
        ResultadoProcesar::Perdida(id)
    );
    assert_eq!(pasos.0.lock().unwrap().llamadas_montar, 0);
}

#[tokio::test]
async fn el_perfil_de_la_marca_llega_al_agente_como_dato() {
    // Aceptación: 041-R12
    let m = Mundo::con_material();
    let perfil =
        studios_domain::PerfilMarca::nuevo("Contadores", "Cercana y directa", "", "", "", "").unwrap();
    m.0.lock().unwrap().perfiles.insert(MARCA, (perfil, 1));
    let pasos = guion(vec![Ok(plan_bueno())], vec![vec![]]);
    m.producir("orden", 30_000);
    procesador(&m, &pasos, Limites::default())
        .procesar_siguiente()
        .await
        .unwrap();
    let encargo = pasos.0.lock().unwrap().ultimo_encargo.clone().unwrap();
    assert!(encargo.perfil.contains("Voz: Cercana y directa"));
    assert_eq!(encargo.materiales.len(), 1);
    assert!(
        !encargo.materiales[0].palabras.is_empty(),
        "el agente recibe la transcripción"
    );
}

#[tokio::test]
async fn al_transcribir_varios_materiales_el_arriendo_se_renueva_y_nadie_mas_la_toma() {
    // Aceptación: 041-R11
    // Seguridad: dos trabajadores no procesan lo mismo, ni cuando la transcripción dura más que el arriendo original
    let m = Mundo::con_material();
    let id = m.producir_con_dos_materiales();
    let pasos = guion(vec![Ok(plan_bueno())], vec![vec![]]);
    let (reloj, otro) = (m.clone(), m.clone());
    let tomadas_por_otro = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let anotadas = std::sync::Arc::clone(&tomadas_por_otro);
    // Cada transcripción tarda 8 minutos de los 10 que dura el arriendo; al terminar la segunda pasaron 16.
    pasos.0.lock().unwrap().al_transcribir = Some(Box::new(move || {
        let ahora = reloj.0.lock().unwrap().ahora.unwrap_or_else(hora) + time::Duration::minutes(8);
        reloj.0.lock().unwrap().ahora = Some(ahora);
        let tomada = otro.tomar(ahora, ahora + time::Duration::minutes(10));
        anotadas.lock().unwrap().push(tomada.map(|p| p.id()));
    }));
    let r = procesador(&m, &pasos, Limites::default())
        .procesar_siguiente()
        .await
        .unwrap();
    assert_eq!(r, ResultadoProcesar::Revision(id));
    assert_eq!(
        *tomadas_por_otro.lock().unwrap(),
        vec![None, None],
        "otro trabajador no pudo tomarla a mitad de la transcripción"
    );
    assert_eq!(pasos.0.lock().unwrap().llamadas_transcribir, 2);
}

#[tokio::test]
async fn una_produccion_con_el_arriendo_vencido_se_retoma_y_una_vigente_no() {
    // Aceptación: 041-R11
    let m = Mundo::con_material();
    let id = m.producir("orden", 30_000);
    let ahora = hora();
    let primera = m
        .tomar_siguiente(ahora, ahora + time::Duration::minutes(10))
        .await
        .unwrap();
    assert_eq!(primera.map(|p| p.id()), Some(id));
    let mientras_dura = m.tomar(
        ahora + time::Duration::minutes(5),
        ahora + time::Duration::minutes(15),
    );
    assert!(
        mientras_dura.is_none(),
        "con el arriendo vigente nadie más la toma"
    );
    let vencido = m.tomar(
        ahora + time::Duration::minutes(11),
        ahora + time::Duration::minutes(21),
    );
    let retomada = vencido.expect("vencido el arriendo se retoma");
    assert_eq!((retomada.id(), retomada.intento()), (id, 2));
}

#[tokio::test]
async fn al_llegar_al_presupuesto_de_ia_no_se_llama_a_la_ia_otra_vez() {
    // Aceptación: 041-R9
    // El agente gasta 100 tokens por plan: con un presupuesto de 100 el primer plan (inválido) ya lo agota.
    let m = Mundo::con_material();
    let pasos = guion(vec![Ok(plan_corto()), Ok(plan_bueno())], vec![vec![]]);
    let id = m.producir_con_presupuesto(100);
    let r = procesador(&m, &pasos, Limites::default())
        .procesar_siguiente()
        .await
        .unwrap();
    assert_eq!(r, ResultadoProcesar::Fallida(id));
    assert!(m.produccion(id).motivo_fallo().unwrap().contains("presupuesto"));
    assert_eq!(
        pasos.0.lock().unwrap().llamadas_planear,
        1,
        "con el tope alcanzado no se vuelve a llamar a la IA"
    );
}

#[tokio::test]
async fn un_servicio_caido_se_reintenta_dos_veces_con_espera_creciente_y_despues_falla() {
    // Aceptación: 041-R9
    let m = Mundo::con_material();
    let pasos = guion(vec![Err(ErrorPaso::Servicio)], vec![vec![]]);
    let id = m.producir("orden", 30_000);
    let proc = procesador(
        &m,
        &pasos,
        Limites {
            max_tiempo: Duration::from_secs(86_400),
            ..Limites::default()
        },
    );
    let mut ahora = hora();
    for veces in 1..=2u8 {
        assert_eq!(
            proc.procesar_siguiente().await.unwrap(),
            ResultadoProcesar::Esperando(id)
        );
        let p = m.produccion(id);
        assert_eq!(
            (p.estado(), p.reintentos(), p.correcciones()),
            (Estado::Pendiente, veces, 0)
        );
        // Mientras dura la espera la cola no la ofrece; pasada la espera (que crece), sí.
        assert_eq!(
            proc.procesar_siguiente().await.unwrap(),
            ResultadoProcesar::SinTrabajo
        );
        ahora += time::Duration::hours(1);
        m.0.lock().unwrap().ahora = Some(ahora);
    }
    assert_eq!(
        proc.procesar_siguiente().await.unwrap(),
        ResultadoProcesar::Fallida(id)
    );
    assert!(m.produccion(id).motivo_fallo().unwrap().contains("servicio"));
    assert_eq!(pasos.0.lock().unwrap().llamadas_planear, 3);
}

#[tokio::test]
async fn un_tiempo_vencido_se_reintenta_y_si_la_segunda_sale_bien_sigue_el_recorrido() {
    // Aceptación: 041-R9
    let m = Mundo::con_material();
    let pasos = guion(vec![Err(ErrorPaso::Tiempo), Ok(plan_bueno())], vec![vec![]]);
    let id = m.producir("orden", 30_000);
    let proc = procesador(
        &m,
        &pasos,
        Limites {
            max_tiempo: Duration::from_secs(86_400),
            ..Limites::default()
        },
    );
    assert_eq!(
        proc.procesar_siguiente().await.unwrap(),
        ResultadoProcesar::Esperando(id)
    );
    m.0.lock().unwrap().ahora = Some(hora() + time::Duration::hours(1));
    assert_eq!(
        proc.procesar_siguiente().await.unwrap(),
        ResultadoProcesar::Revision(id)
    );
    assert_eq!(m.produccion(id).reintentos(), 1);
}

#[tokio::test]
async fn lo_que_entro_mal_falla_de_una_vez_sin_reintentos() {
    // Aceptación: 041-R9
    let m = Mundo::con_material();
    let pasos = guion(
        vec![Err(ErrorPaso::Invalido("la respuesta no tiene el formato"))],
        vec![vec![]],
    );
    let id = m.producir("orden", 30_000);
    let r = procesador(&m, &pasos, Limites::default())
        .procesar_siguiente()
        .await
        .unwrap();
    assert_eq!(r, ResultadoProcesar::Fallida(id));
    assert_eq!(
        (
            m.produccion(id).reintentos(),
            pasos.0.lock().unwrap().llamadas_planear
        ),
        (0, 1)
    );
}

#[tokio::test]
async fn una_espera_o_un_arriendo_enormes_no_hacen_entrar_en_panico_al_procesador() {
    // Aceptación: 041-R9
    let m = Mundo::con_material();
    let pasos = guion(
        vec![Err(ErrorPaso::SinIa), Err(ErrorPaso::Servicio)],
        vec![vec![]],
    );
    let id = m.producir("orden", 30_000);
    let enormes = Limites {
        arriendo: Duration::MAX,
        espera_sin_ia: Duration::MAX,
        max_tiempo: Duration::from_secs(30 * 86_400),
        ..Limites::default()
    };
    let proc = procesador(&m, &pasos, enormes);
    assert_eq!(
        proc.procesar_siguiente().await.unwrap(),
        ResultadoProcesar::Esperando(id)
    );
    // La espera se acota a un día: pasado ese tiempo la cola la ofrece otra vez.
    m.0.lock().unwrap().ahora = Some(hora() + time::Duration::days(2));
    assert_eq!(
        proc.procesar_siguiente().await.unwrap(),
        ResultadoProcesar::Esperando(id),
        "el reintento del servicio también"
    );
}
