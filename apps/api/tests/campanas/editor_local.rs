//! Escenarios del editor que comparten el entorno privado de la campaña generada en 031.
use super::*;

/// Comprueba que las reglas viven en la campaña aunque dos personas editen el mismo borrador.
pub(super) async fn ajustar(app: &Router, e: &Equipo, ajeno: &str, c: &str) {
    let ruta = format!("{c}/ajustes");
    let (s, ficha, _) = pedir_como(app, Some(&e.marketing), Method::GET, &ruta, None).await;
    assert_eq!(s, StatusCode::OK, "{ficha}");
    assert_eq!(ficha["ajustes"]["reglas"], json!([]));
    let mut pedido = json!({"version":ficha["version"],"ajustes":{
        "version":1,"tema":{"--rn-acento":"#abcdef"},"reglas":[
        {"id":"titulo","selector":"h1","pagina":"landing","dispositivo":"celular","propiedades":{"font-size":"42px"}}]}});
    for (cuenta, estado) in [
        (None, StatusCode::UNAUTHORIZED),
        (Some(ajeno), StatusCode::NOT_FOUND),
        (Some(e.marketing.as_str()), StatusCode::FORBIDDEN),
    ] {
        let (s, _, _) = pedir_como(app, cuenta, Method::PUT, &ruta, Some(pedido.clone())).await;
        assert_eq!(s, estado);
    }
    let guardar = |p| pedir_como(app, Some(&e.admin), Method::PUT, &ruta, Some(p));
    let (a, b) = tokio::join!(guardar(pedido.clone()), guardar(pedido.clone()));
    let mut estados = [a.0.as_u16(), b.0.as_u16()];
    estados.sort();
    assert_eq!(estados, [200, 409], "{}, {}", a.1, b.1);
    let (_, vista, _) = pedir_como(app, Some(&e.admin), Method::GET, &ruta, None).await;
    assert_eq!(vista["ajustes"], pedido["ajustes"]);
    pedido["version"] = vista["version"].clone();
    pedido["ajustes"]["tema"]["--rn-acento"] = json!("url(https://example.test)");
    assert_eq!(guardar(pedido).await.0, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(
        pedir_como(app, Some(&e.admin), Method::GET, &ruta, None).await.1,
        vista
    );
}

/// El resultado privado no es elegible como foto pública hasta que se aprueba individualmente.
pub(super) async fn probar_fotos(app: &Router, e: &Equipo, c: &str, ponente: &Value) {
    let ruta = format!("{c}/fotos-ia");
    let mut pedido = json!({"clave":Uuid::now_v7(),"ponente_id":ponente["id"],"cantidad":4});
    let enviar = |datos| pedir_como(app, Some(&e.admin), Method::POST, &ruta, Some(datos));
    assert_eq!(enviar(pedido.clone()).await.0, StatusCode::UNPROCESSABLE_ENTITY);
    pedido["cantidad"] = json!(3);
    assert_eq!(
        pedir_como(app, Some(&e.marketing), Method::POST, &ruta, Some(pedido.clone()))
            .await
            .0,
        StatusCode::FORBIDDEN
    );
    let (s, t, _) = enviar(pedido.clone()).await;
    assert_eq!(s, StatusCode::ACCEPTED, "{t}");
    let clave = pedido["clave"].as_str().unwrap();
    let por_clave = format!("{c}/generaciones?clave={clave}");
    assert_eq!(
        pedir_como(app, Some(&e.admin), Method::GET, &por_clave, None)
            .await
            .0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        pedir_como(
            app,
            Some(&e.admin),
            Method::GET,
            &format!("{por_clave}&imagen=true"),
            None
        )
        .await
        .1["id"],
        t["id"]
    );
    assert_eq!(enviar(pedido).await.1["id"], t["id"]);
    let trabajo = format!("{c}/generaciones/{}", t["id"].as_str().unwrap());
    let fin = esperar_generacion(app, &e.admin, &trabajo).await;
    if std::process::Command::new("ffmpeg")
        .arg("-version")
        .output()
        .is_err()
    {
        assert_eq!(fin["estado"], "fallido");
        return;
    }
    assert_eq!(fin["estado"], "terminado", "{fin}");
    let fotos = fin["archivos"].as_array().unwrap();
    assert_eq!(fotos.len(), 3);
    assert_ne!(fotos[0], fotos[1]);
    let archivo = fotos[1].as_str().unwrap();
    let vista = format!("{trabajo}?archivo={archivo}");
    assert_eq!(
        crudo(app, Method::GET, &vista, None, Some(&e.marketing), vec![])
            .await
            .0,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        crudo(app, Method::GET, &vista, None, Some(&e.admin), vec![])
            .await
            .0,
        StatusCode::OK
    );
    let body = json!({"trabajo_id":t["id"]});
    let ajena = format!("{ruta}/{}/aprobar", Uuid::now_v7());
    assert_eq!(
        pedir_como(app, Some(&e.admin), Method::POST, &ajena, Some(body.clone()))
            .await
            .0,
        StatusCode::NOT_FOUND
    );
    let aprobar = format!("{ruta}/{archivo}/aprobar");
    let aceptar = || pedir_como(app, Some(&e.admin), Method::POST, &aprobar, Some(body.clone()));
    let (a, b) = tokio::join!(aceptar(), aceptar());
    assert_eq!(a.0, StatusCode::OK, "{}", a.1);
    assert_eq!(b.0, StatusCode::OK, "{}", b.1);
    assert_eq!(a.1, b.1);
    for (id, codigo) in [
        (&fotos[0], StatusCode::UNPROCESSABLE_ENTITY),
        (&a.1["recurso_id"], StatusCode::ACCEPTED),
    ] {
        let (s, r, _) = pedir_como(
            app,
            Some(&e.admin),
            Method::POST,
            &format!("{c}/generaciones"),
            Some(json!({"clave":Uuid::now_v7(),"ponentes":[ponente["id"]],"fotos":[id]})),
        )
        .await;
        assert_eq!(s, codigo, "{r}");
        if s == StatusCode::ACCEPTED {
            let trabajo = format!("{c}/generaciones/{}", r["id"].as_str().unwrap());
            let fin = esperar_generacion(app, &e.admin, &trabajo).await;
            assert_eq!(fin["estado"], "terminado", "{fin}");
        }
    }
}

/// El texto del simulador queda separado del formulario y las preguntas se copian con ids propios.
pub(super) async fn preguntas(app: &Router, e: &Equipo, c: &str, origen: &Value, ajeno: &str) {
    let empresa = format!("/v1/empresas/{}", e.empresa);
    let ruta = format!("{empresa}/cuestionarios/proponer");
    let pedido =
        json!({"campana_id":origen["id"],"indicaciones":"¿Es tu primer taller?","filtro":false});
    for (cuenta, estado) in [
        (e.marketing.as_str(), StatusCode::FORBIDDEN),
        (ajeno, StatusCode::NOT_FOUND),
    ] {
        assert_eq!(
            pedir_como(app, Some(cuenta), Method::POST, &ruta, Some(pedido.clone()))
                .await
                .0,
            estado
        );
    }
    let (s, p, _) = pedir_como(app, Some(&e.admin), Method::POST, &ruta, Some(pedido)).await;
    assert_eq!(s, StatusCode::OK, "{p}");
    assert_eq!(p["preguntas"][0]["tipo"], "nombre");
    assert_eq!(p["preguntas"][1]["tipo"], "whatsapp");
    assert!(!p.to_string().contains("\"descalifica\":true"));
    for (texto, esperado) in [
        ("¿Tu número de cuenta?", StatusCode::OK),
        ("<b>Nombre</b>", StatusCode::UNPROCESSABLE_ENTITY),
    ] {
        let (s, r, _) = pedir_como(
            app,
            Some(&e.admin),
            Method::POST,
            &ruta,
            Some(json!({"campana_id":origen["id"],"indicaciones":texto,"filtro":true})),
        )
        .await;
        assert_eq!(s, esperado, "{r}");
        if s == StatusCode::OK {
            assert_eq!(r["avisos"].as_array().unwrap().len(), 1);
            assert!(!r.to_string().contains(texto));
            assert!(r["preguntas"][4]["opciones"][1]["descalifica"].as_bool().unwrap());
        }
    }
    let (_, previa, _) = pedir_como(app, Some(&e.admin), Method::GET, c, None).await;
    assert_eq!(previa["landing"]["preguntas"].as_array().unwrap().len(), 3);
    let crear =
        json!({"nombre":"Destino de copia","producto_id":origen["producto_id"],"frase":"Quiero asistir"});
    let (s, otra, _) = pedir_como(
        app,
        Some(&e.admin),
        Method::POST,
        &format!("{empresa}/campanas"),
        Some(crear),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED, "{otra}");
    let destino = format!("{empresa}/campanas/{}", otra["id"].as_str().unwrap());
    let mut datos = landing(1, p["preguntas"].clone());
    datos["consentimiento"]["texto"] = json!("Aviso del destino");
    let (s, inicial, _) = pedir_como(
        app,
        Some(&e.admin),
        Method::PUT,
        &format!("{destino}/landing"),
        Some(datos),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{inicial}");
    let copia = format!("{destino}/cuestionario/copiar");
    let mut cuerpo = json!({"version":inicial["version"],"origen_id":Uuid::now_v7()});
    assert_eq!(
        pedir_como(app, Some(&e.admin), Method::POST, &copia, Some(cuerpo.clone()))
            .await
            .0,
        StatusCode::NOT_FOUND
    );
    cuerpo["origen_id"] = origen["id"].clone();
    let (s, fin, _) = pedir_como(app, Some(&e.admin), Method::POST, &copia, Some(cuerpo.clone())).await;
    assert_eq!(s, StatusCode::OK, "{fin}");
    assert_eq!(
        fin["landing"]["preguntas"][2]["opciones"],
        previa["landing"]["preguntas"][2]["opciones"]
    );
    assert_ne!(id_de(&fin, "whatsapp"), id_de(&previa, "whatsapp"));
    assert_eq!(fin["landing"]["consentimiento"]["texto"], "Aviso del destino");
    assert_eq!(
        pedir_como(app, Some(&e.admin), Method::POST, &copia, Some(cuerpo))
            .await
            .0,
        StatusCode::CONFLICT
    );
}
