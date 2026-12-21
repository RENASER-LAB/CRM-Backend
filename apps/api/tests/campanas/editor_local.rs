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
pub(super) async fn probar_fotos(
    app: &Router,
    pool: &PgPool,
    e: &Equipo,
    c: &str,
    ponente: &Value,
) -> Option<(String, Value)> {
    let ruta = format!("{c}/fotos-ia");
    let mut pedido = json!({"clave":Uuid::now_v7(),"ponente_id":ponente["id"],"cantidad":4});
    let enviar = |datos| pedir_como(app, Some(&e.admin), Method::POST, &ruta, Some(datos));
    assert_eq!(enviar(pedido.clone()).await.0, StatusCode::UNPROCESSABLE_ENTITY);
    pedido["cantidad"] = json!(3);
    let mut referencia = pedido.clone();
    referencia["referencias"] = json!([Uuid::now_v7()]);
    assert_eq!(enviar(referencia).await.0, StatusCode::UNPROCESSABLE_ENTITY);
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
        return None;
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
    let empresa = kernel::EmpresaId::desde(e.empresa.parse().unwrap());
    let persona = ponente["id"].as_str().unwrap().parse::<Uuid>().unwrap();
    let mut tx = plataforma::bd::transaccion_de(pool, empresa).await.unwrap();
    let cantidad: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM anuncios.recursos WHERE empresa_id=$1 AND padre_id=$2 AND tipo='foto'",
    )
    .bind(empresa.valor())
    .bind(persona)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    assert_eq!(cantidad, 1);
    tx.commit().await.unwrap();
    // Ni el archivo ni la aprobación anterior dan acceso si el permiso del ponente acaba de vencer.
    for caducado in [true, false] {
        let mut tx = plataforma::bd::transaccion_de(pool, empresa).await.unwrap();
        sqlx::query("UPDATE anuncios.recursos SET permiso_vence_el=CASE WHEN $3 THEN CURRENT_DATE-1 END WHERE empresa_id=$1 AND id=$2")
            .bind(empresa.valor())
            .bind(persona)
            .bind(caducado)
            .execute(&mut *tx)
            .await
            .unwrap();
        tx.commit().await.unwrap();
        if caducado {
            assert_eq!(aceptar().await.0, StatusCode::UNPROCESSABLE_ENTITY);
            assert_eq!(
                crudo(app, Method::GET, &vista, None, Some(&e.admin), vec![])
                    .await
                    .0,
                StatusCode::UNPROCESSABLE_ENTITY
            );
        }
    }
    assert_eq!(aceptar().await.1, a.1);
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
    Some((format!("{ruta}/{}/aprobar", fotos[2].as_str().unwrap()), body))
}

/// El texto del simulador queda separado del formulario y las preguntas se copian con ids propios.
pub(super) async fn preguntas(
    app: &Router,
    e: &Equipo,
    c: &str,
    origen: &Value,
    ajeno: &str,
) -> (String, Value) {
    let empresa = format!("/v1/empresas/{}", e.empresa);
    let ruta = format!("{empresa}/cuestionarios/proponer");
    let pedido = json!({"campana_id":origen["id"],"indicaciones":"¿Es tu primer taller?","filtro":false});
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
    assert!(!p["titulo"].as_str().unwrap().is_empty());
    assert!(!p["intro"]["etiqueta"].as_str().unwrap().is_empty());
    assert!(!p["intro"]["texto"].as_str().unwrap().is_empty());
    assert_eq!(p["preguntas"][0]["tipo"], "nombre");
    assert_eq!(p["preguntas"][1]["tipo"], "whatsapp");
    assert_eq!(p["preguntas"][4]["etiqueta"], "¿Es tu primer taller?");
    assert!(!p.to_string().contains("\"descalifica\":true"));
    for (texto, esperado) in [
        ("¿Tienes diabetes?", StatusCode::OK),
        ("¿Cuál es tu IBAN?", StatusCode::OK),
        ("¿Tarjeta de presentación y CVV?", StatusCode::OK),
        ("¿Tu número de cuenta?", StatusCode::OK),
        ("¿Tienes alergias?", StatusCode::OK),
        ("¿Tu tarjeta de crédito?", StatusCode::OK),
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
            assert_ne!(p["titulo"], r["titulo"]);
            assert_ne!(p["intro"]["texto"], r["intro"]["texto"]);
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
    for (cuenta, estado) in [
        (None, StatusCode::UNAUTHORIZED),
        (Some(ajeno), StatusCode::NOT_FOUND),
        (Some(e.marketing.as_str()), StatusCode::FORBIDDEN),
    ] {
        assert_eq!(
            pedir_como(app, cuenta, Method::POST, &copia, Some(cuerpo.clone()))
                .await
                .0,
            estado
        );
    }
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
    (copia, json!({"version":fin["version"],"origen_id":origen["id"]}))
}

pub(super) struct Casos {
    pub foto: Option<(String, Value)>,
    pub copia: (String, Value),
}

impl Casos {
    /// Mide en el mismo registro que el generador cuando ya no hay trabajo de fondo.
    pub(super) async fn medir(
        self,
        app: &Router,
        admin: &str,
        c: &str,
        ponente: &Value,
        medir: impl Fn(&str, bool, usize),
    ) {
        let (empresa, id) = c.rsplit_once("/campanas/").unwrap();
        let ajustes = format!("{c}/ajustes");
        let (s, vista, _) = pedir_como(app, Some(admin), Method::GET, &ajustes, None).await;
        assert_eq!(s, StatusCode::OK, "{vista}");
        medir("GET ajustes", true, 27);
        let mut casos = vec![
            (
                format!("{empresa}/cuestionarios/proponer"),
                json!({"campana_id":id,"filtro":true}),
                "POST proponer",
                StatusCode::OK,
                18,
            ),
            (self.copia.0, self.copia.1, "POST copiar", StatusCode::OK, 67),
            (
                format!("{c}/fotos-ia"),
                json!({"clave":Uuid::now_v7(),"ponente_id":ponente["id"],"cantidad":1}),
                "POST fotos IA",
                StatusCode::ACCEPTED,
                80,
            ),
        ];
        if let Some((ruta, datos)) = self.foto {
            casos.push((ruta, datos, "POST aprobar foto", StatusCode::OK, 82));
        }
        for (ruta, datos, nombre, estado, tope) in casos {
            let (s, r, _) = pedir_como(app, Some(admin), Method::POST, &ruta, Some(datos)).await;
            assert_eq!(s, estado, "{r}");
            medir(nombre, false, tope);
        }
        let (s, sin, _) = pedir_como(
            app,
            Some(admin),
            Method::PUT,
            &ajustes,
            Some(json!({"version":vista["version"],"ajustes":{}})),
        )
        .await;
        assert_eq!(s, StatusCode::OK, "{sin}");
        assert_eq!(sin["ajustes"], json!({"version":1,"tema":{},"reglas":[]}));
        medir("PUT ajustes", false, 21);
    }
}

/// Dos copias sin republicar cambian el filtro y el umbral del borrador, nunca los de la página anterior.
pub(super) async fn copiar_publicada(
    app: &Router,
    pool: &PgPool,
    e: &Equipo,
    c: &str,
    publica: &Value,
    editada: &Value,
    aprobada: &str,
) {
    let raiz = format!("/v1/empresas/{}/campanas", e.empresa);
    let (s, origen, _) = pedir_como(app,Some(&e.admin),Method::POST,&raiz,
        Some(json!({"nombre":"Encuesta de referencia","producto_id":publica["producto_id"],"frase":"Me interesa"})),
    ).await;
    assert_eq!(s, StatusCode::CREATED, "{origen}");
    let ruta = format!("{raiz}/{}/landing", origen["id"].as_str().unwrap());
    let codigo = publica["codigo"].as_str().unwrap();
    let mut actual = editada.clone();
    let mut version = origen["version"].as_i64().unwrap();
    for (filtro, respuesta, esperado, telefono) in [
        (false, "No", (false, 0), "955555557"),
        (true, "Sí", (true, 1), "955555558"),
    ] {
        let mut datos = landing(version, preguntas_iniciales());
        datos["filtro"] = json!(filtro);
        datos["puntaje_minimo"] = json!(8);
        let (s, guardada, _) = pedir_como(app, Some(&e.admin), Method::PUT, &ruta, Some(datos)).await;
        assert_eq!(s, StatusCode::OK, "{guardada}");
        version = guardada["version"].as_i64().unwrap();
        let (s, copia, _) = pedir_como(
            app,
            Some(&e.admin),
            Method::POST,
            &format!("{c}/cuestionario/copiar"),
            Some(json!({"version":actual["version"],"origen_id":origen["id"]})),
        )
        .await;
        assert_eq!(s, StatusCode::OK, "{copia}");
        assert_ne!(id_de(&actual, "opcion_unica"), id_de(&copia, "opcion_unica"));
        assert_eq!(copia["pasos"]["actual"], 2);
        assert_eq!(copia["landing"]["filtro"], filtro);
        assert_eq!(copia["landing"]["puntaje_minimo"], 8);
        let (s, html) = crudo(app, Method::GET, &format!("/l/{codigo}/"), None, None, vec![]).await;
        assert_eq!((s, html.as_str()), (StatusCode::OK, aprobada));
        let id = Uuid::now_v7();
        let (s, r, _) = pedir_como(
            app,
            None,
            Method::POST,
            &format!("/l/{codigo}/registro"),
            Some(registro(publica, id, true, telefono, respuesta)),
        )
        .await;
        assert_eq!(s, StatusCode::ACCEPTED, "{r}");
        let empresa = kernel::EmpresaId::desde(e.empresa.parse().unwrap());
        let mut tx = plataforma::bd::transaccion_de(pool, empresa).await.unwrap();
        let resultado: (bool, i32) = sqlx::query_as(
            "SELECT calificado,puntaje FROM seguimiento.leads WHERE empresa_id=$1 AND id_externo=$2",
        )
        .bind(empresa.valor())
        .bind(id.to_string())
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        assert_eq!(resultado, esperado);
        tx.commit().await.unwrap();
        actual = copia;
    }
    // Seguridad: mezclar una pregunta de otra edición no puede elegir una regla de puntuación a conveniencia.
    let mut mezcla = registro(publica, Uuid::now_v7(), true, "955555559", "Sí");
    mezcla["respuestas"][id_de(&actual, "opcion_unica")] = json!("Sí");
    let (s, _, _) = pedir_como(
        app,
        None,
        Method::POST,
        &format!("/l/{codigo}/registro"),
        Some(mezcla),
    )
    .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
}

/// Simula una edición antigua sin regla auditada. Conserva el ZIP aprobado de la generación real de la prueba.
pub(super) async fn transicion(
    app: &Router,
    pool: &PgPool,
    e: &Equipo,
    ficha: &Value,
    dir: &std::path::Path,
) {
    let empresa = kernel::EmpresaId::desde(e.empresa.parse().unwrap());
    let campana = ficha["id"].as_str().unwrap().parse::<Uuid>().unwrap();
    let mut tx = plataforma::bd::transaccion_de(pool, empresa).await.unwrap();
    sqlx::query("UPDATE campanas.campanas SET estado='publicada' WHERE empresa_id=$1 AND id=$2")
        .bind(empresa.valor())
        .bind(campana)
        .execute(&mut *tx)
        .await
        .unwrap();
    sqlx::query(
        "UPDATE campanas.formulario_preguntas SET retirada_en=now() WHERE empresa_id=$1 AND campana_id=$2",
    )
    .bind(empresa.valor())
    .bind(campana)
    .execute(&mut *tx)
    .await
    .unwrap();
    let aprobado:Uuid=sqlx::query_scalar("UPDATE campanas.landings SET filtro=false, puntaje_minimo=9 WHERE empresa_id=$1 AND campana_id=$2 RETURNING archivo_aprobado_id")
        .bind(empresa.valor()).bind(campana).fetch_one(&mut *tx).await.unwrap();
    let huella: String =
        sqlx::query_scalar("SELECT huella FROM archivos.archivos WHERE empresa_id=$1 AND id=$2")
            .bind(empresa.valor())
            .bind(aprobado)
            .fetch_one(&mut *tx)
            .await
            .unwrap();
    tx.commit().await.unwrap();
    let archivo = dir.join(&e.empresa).join(huella);
    let bytes = std::fs::read(&archivo).unwrap();
    let codigo = ficha["codigo"].as_str().unwrap();
    let receptor = format!("/l/{codigo}/registro");
    for (telefono, estado, esperado) in [
        ("944111001", "vigente", (Some(false), Some(0))),
        ("944111002", "alterado", (None, None)),
        // Seguridad: el mismo teléfono ya registrado tampoco revela la existencia del contacto.
        ("944111001", "ausente", (None, None)),
    ] {
        if estado == "alterado" {
            let mut cambio = bytes.clone();
            // El comentario ZIP es ajeno al formulario, pero cambia la huella registrada para todo el paquete.
            let fin = cambio.len();
            cambio[fin - 2] = 1;
            cambio.push(b'X');
            std::fs::write(&archivo, cambio).unwrap();
        } else if estado == "ausente" {
            std::fs::remove_file(&archivo).unwrap();
        }
        let id = Uuid::now_v7();
        let mut cuerpo = registro(
            ficha,
            id,
            true,
            telefono,
            if estado == "vigente" { "No" } else { "Sí" },
        );
        cuerpo["calificado"] = json!(true);
        cuerpo["puntaje"] = json!(99);
        for intento in 0..2 {
            if intento == 1 {
                // El veredicto no cambia por perder o recuperar el ZIP entre dos envíos idénticos.
                if estado == "vigente" {
                    std::fs::remove_file(&archivo).unwrap();
                } else {
                    std::fs::write(&archivo, &bytes).unwrap();
                }
            }
            let (s, r, _) = pedir_como(app, None, Method::POST, &receptor, Some(cuerpo.clone())).await;
            assert_eq!(s, StatusCode::ACCEPTED, "{estado} {intento} {r}");
            let respuesta = if esperado.0.is_none() {
                "revision"
            } else {
                "recibido"
            };
            assert_eq!(r, json!({"estado":respuesta}), "{estado} {intento}");
        }
        let mut tx = plataforma::bd::transaccion_de(pool, empresa).await.unwrap();
        let filas:Vec<(Option<bool>,Option<i32>,i64)>=sqlx::query_as(
            "SELECT l.calificado,l.puntaje,count(r.pregunta_id) FROM seguimiento.leads l
             JOIN seguimiento.lead_respuestas r ON r.empresa_id=l.empresa_id AND r.lead_id=l.id
             WHERE l.empresa_id=$1 AND l.campana_id=$2 AND l.id_externo=$3 AND l.completado_en IS NOT NULL GROUP BY l.id")
            .bind(empresa.valor()).bind(campana).bind(id.to_string()).fetch_all(&mut *tx).await.unwrap();
        assert_eq!(filas, [(esperado.0, esperado.1, 3)], "{estado}");
        tx.commit().await.unwrap();
    }
    std::fs::write(archivo, bytes).unwrap();
}
