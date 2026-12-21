//! Recorrido de las subidas con la API real, sin contactar un proveedor.
use super::*;

/// El cuerpo multipart contiene la misma página que se usa en las pruebas de HTML directo.
pub(super) fn multipart(pagina: &str) -> Vec<u8> {
    format!("--prueba\r\nContent-Disposition: form-data; name=\"pagina\"; filename=\"pagina.html\"\r\nContent-Type: text/html\r\n\r\n{pagina}\r\n--prueba--\r\n").into_bytes()
}

/// Localiza una observación de la ronda por su tipo.
fn hallazgo<'a>(revision: &'a Value, tipo: &str) -> &'a Value {
    revision["hallazgos"]
        .as_array()
        .unwrap()
        .iter()
        .find(|h| h["tipo"] == tipo)
        .unwrap()
}

/// Comprueba el informe contra la sesión y la ronda, incluido el historial que conserva PostgreSQL.
#[tokio::test]
async fn solo_el_equipo_descarta_con_motivo_y_nunca_el_formulario() {
    // Aceptación: 035-R3
    // Seguridad: un lector, otra empresa y un visitante no pueden descartar un hallazgo.
    let Some((app, pool)) = app_con_capturas().await else {
        return;
    };
    let Base { e, campana } = base(&app).await;
    let id = campana["id"].as_str().unwrap();
    let ruta = format!("/v1/empresas/{}/campanas/{id}", e.empresa);
    let pedir = |m: Method, sufijo: &str, cuerpo: Option<Value>| {
        let (app, admin, url) = (app.clone(), e.admin.clone(), format!("{ruta}{sufijo}"));
        async move { pedir_como(&app, Some(&admin), m, &url, cuerpo).await }
    };
    assert_eq!(
        pedir(Method::PUT, "/landing", Some(landing(1, preguntas_iniciales())))
            .await
            .0,
        StatusCode::OK
    );
    let pagina = format!("{ruta}/landing/pagina");
    // Sin teléfono utilizable siempre hay un bloqueo de formulario, aunque el campo aparezca en el DOM.
    for oculto in [
        "<input type=tel hidden>",
        "<div hidden><input type=tel></div>",
        "<fieldset disabled><input type=tel></fieldset>",
    ] {
        let html = format!("<form><input name=nombre>{oculto}</form>");
        assert_eq!(
            crudo(
                &app,
                Method::POST,
                &pagina,
                Some("text/html"),
                Some(&e.admin),
                html.into()
            )
            .await
            .0,
            StatusCode::OK
        );
        assert_eq!(
            pedir(Method::POST, "/landing/revision", None).await.0,
            StatusCode::OK
        );
        let (_, informe, _) = pedir(Method::GET, "/landing/revision", None).await;
        assert_eq!(hallazgo(&informe, "formulario")["severidad"], "bloqueante");
    }
    let (s, v) = crudo(
        &app,
        Method::POST,
        &pagina,
        Some("multipart/form-data; boundary=prueba"),
        Some(&e.admin),
        multipart("<p>Últimos cupos el 25/12/1999</p><form><input name=nombre></form>"),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    let mut repetido = multipart("<p>Otra edición</p>");
    repetido.truncate(repetido.len() - "--prueba--\r\n".len());
    repetido.extend(multipart("<p>Segunda página</p>"));
    let (s, _) = crudo(
        &app,
        Method::POST,
        &pagina,
        Some("multipart/form-data; boundary=prueba"),
        Some(&e.admin),
        repetido,
    )
    .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    let (s, v, _) = pedir(Method::POST, "/landing/revision", None).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(v["pasos"]["actual"], 2);
    let (s, r, _) = pedir(Method::GET, "/landing/revision", None).await;
    assert_eq!(s, StatusCode::OK, "{r}");
    assert_eq!(r["al_dia"], true);
    assert_eq!(hallazgo(&r, "contenido")["fragmento"], "Últimos cupos");
    let descarte = |tipo: &str| {
        format!(
            "/landing/revision/hallazgos/{}/descartar",
            hallazgo(&r, tipo)["id"].as_str().unwrap()
        )
    };
    let prohibido = descarte("formulario");
    let fecha = descarte("fecha");
    let motivo = || Some(json!({"motivo":"Fecha de la primera edición"}));
    assert_eq!(
        pedir(Method::POST, &prohibido, motivo()).await.0,
        StatusCode::CONFLICT
    );
    assert_eq!(
        pedir(Method::POST, &fecha, Some(json!({"motivo":" "}))).await.0,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    // El usuario de otra marca no ve fechas ni hallazgos, aunque posea permiso de lectura.
    let correo = comun::correo("lector");
    let usuario = comun::agregar(&app, &e.empresa, &correo, "Marketing").await;
    let base = format!("/v1/empresas/{}", e.empresa);
    let (s, marca, _) = comun::pedir(
        &app,
        Method::POST,
        &format!("{base}/marcas"),
        Some(json!({"nombre":"Privada","nombre_corto":"Privada","color":"#112233"})),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED);
    let (s, v, _) = comun::pedir(
        &app,
        Method::PUT,
        &format!("{base}/usuarios/{usuario}/marcas"),
        Some(json!({"marcas":[marca["id"]]})),
    )
    .await;
    assert!(s.is_success(), "{v}");
    let token = format!("persona:{correo}");
    let (s, v, _) = pedir_como(
        &app,
        Some(&token),
        Method::GET,
        &format!("{ruta}/landing/revision"),
        None,
    )
    .await;
    assert_eq!(s, StatusCode::NOT_FOUND, "{v}");
    for (sufijo, datos) in [
        ("/pasos/aprobar", None),
        ("/landing/aprobar", Some(json!({"mapeo":{}}))),
    ] {
        let (s, v, _) = pedir(Method::POST, sufijo, datos).await;
        assert_eq!(s, StatusCode::CONFLICT, "{v}");
        assert_eq!(v["error"]["codigo"], "aprobar_bloqueada");
    }
    let otra = equipo(&app).await;
    for (metodo, sufijo, datos) in [
        (Method::POST, fecha.as_str(), motivo()),
        (Method::POST, "/landing/aprobar", Some(json!({"mapeo":{}}))),
        (Method::GET, "/landing/revision", None),
        (Method::GET, "/landing/html-final", None),
    ] {
        let ajena = format!("/v1/empresas/{}/campanas/{id}{sufijo}", otra.empresa);
        let (s, r, _) = pedir_como(&app, Some(&otra.admin), metodo.clone(), &ajena, datos.clone()).await;
        assert_eq!(s, StatusCode::NOT_FOUND, "{r}");
        let url = format!("{ruta}{sufijo}");
        assert_eq!(
            pedir_como(&app, None, metodo.clone(), &url, datos.clone())
                .await
                .0,
            StatusCode::UNAUTHORIZED
        );
        if metodo == Method::POST {
            assert_eq!(
                pedir_como(&app, Some(&e.marketing), metodo, &url, datos).await.0,
                StatusCode::FORBIDDEN
            );
        }
    }
    let (s, v, _) = pedir(Method::POST, &fecha, motivo()).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    let (_, actual, _) = pedir(Method::GET, "/landing/revision", None).await;
    let anterior = hallazgo(&actual, "fecha");
    assert_eq!(anterior["estado"], "descartado");
    assert_eq!(anterior["motivo_descarte"], "Fecha de la primera edición");
    assert!(anterior["descartado_por"].is_string() && anterior["descartado_en"].is_string());
    assert_eq!(
        pedir(Method::POST, "/landing/revision", None).await.0,
        StatusCode::OK
    );
    let (_, nueva, _) = pedir(Method::GET, "/landing/revision", None).await;
    assert_ne!(hallazgo(&nueva, "fecha")["id"], anterior["id"]);
    assert_eq!(hallazgo(&nueva, "fecha")["estado"], "abierto");
    assert_eq!(
        pedir(Method::POST, &fecha, motivo()).await.0,
        StatusCode::NOT_FOUND
    );
    let emp = kernel::EmpresaId::desde(e.empresa.parse().unwrap());
    let mut tx = plataforma::bd::transaccion_de(&pool, emp).await.unwrap();
    let total: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM campanas.landing_hallazgos h JOIN campanas.auditoria a
      ON h.empresa_id=a.empresa_id AND h.campana_id=a.entidad_id AND a.accion='descartar_hallazgo'
      WHERE h.empresa_id=$1 AND h.id=$2 AND h.estado='descartado'",
    )
    .bind(emp.valor())
    .bind(anterior["id"].as_str().unwrap().parse::<Uuid>().unwrap())
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    assert_eq!(total, 1);
    tx.commit().await.unwrap();
}

/// La aprobación cubre todas las opciones y el registro usa el día elegido aunque la campaña tenga otro.
#[tokio::test]
async fn comprobar_el_mapa_al_aprobar_y_al_inscribir() {
    // Aceptación: 035-R4 039-R1 039-R3
    // Seguridad: ni la aprobación antigua ni el receptor admiten una fecha impuesta por el navegador.
    let Some((app, pool)) = app_con_capturas().await else {
        return;
    };
    let Base { e, campana } = base(&app).await;
    preparar_confirmacion(&e).await;
    let codigo = campana["codigo"].as_str().unwrap();
    let id = campana["id"].as_str().unwrap();
    let ruta = format!("/v1/empresas/{}/campanas/{id}", e.empresa);
    let pedir = |m: Method, sufijo: &str, cuerpo: Option<Value>| {
        let (app, admin, url) = (app.clone(), e.admin.clone(), format!("{ruta}{sufijo}"));
        async move { pedir_como(&app, Some(&admin), m, &url, cuerpo).await }
    };
    let mut preguntas = preguntas_iniciales();
    preguntas[2]["obligatoria"] = json!(true);
    preguntas
        .as_array_mut()
        .unwrap()
        .push(json!({"paso":2,"orden":4,"etiqueta":"Fecha","tipo":"sesion","obligatoria":true}));
    preguntas.as_array_mut().unwrap().push(
        json!({"paso":2,"orden":5,"etiqueta":"Temas","tipo":"opcion_multiple",
       "obligatoria":true,"opciones":[{"texto":"A"},{"texto":"B"},{"texto":"C"}]}),
    );
    let (s, ficha, _) = pedir(Method::PUT, "/landing", Some(landing(1, preguntas))).await;
    assert_eq!(s, StatusCode::OK, "{ficha}");
    let html=pagina_de_prueba().replace(r#"<select name="¿Vienes?"><option>Sí</option><option>No</option></select>"#,
       r#"<input type="radio" required name="¿Vienes?" value="No"><input type="radio" name="¿Vienes?" value="Sí">
          <input type="checkbox" name="Temas" value="A"><input type="hidden" name="Temas" value="Privado">
          <input type="checkbox" name="Temas" value="B"><input type="checkbox" name="Temas" value="C">"#).replace("</form>",r#"<select name="fecha"><option value="a">Primera</option><option value="b">Segunda</option></select></form>"#);
    let pagina = format!("{ruta}/landing/pagina");
    let (s, v) = crudo(
        &app,
        Method::POST,
        &pagina,
        Some("text/html"),
        Some(&e.admin),
        html.into(),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    for (tipo, datos, estado) in [
        ("text/html", vec![], StatusCode::UNPROCESSABLE_ENTITY),
        (
            "text/html",
            vec![0; 5 * 1024 * 1024 + 1],
            StatusCode::PAYLOAD_TOO_LARGE,
        ),
        (
            "application/zip",
            b"ilegible".to_vec(),
            StatusCode::UNPROCESSABLE_ENTITY,
        ),
    ] {
        assert_eq!(
            crudo(&app, Method::POST, &pagina, Some(tipo), Some(&e.admin), datos)
                .await
                .0,
            estado
        );
    }
    assert_eq!(
        pedir(Method::POST, "/pasos/aprobar", None).await.0,
        StatusCode::CONFLICT
    );
    let (s, v, _) = pedir(Method::POST, "/landing/revision", None).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    let fecha = (time::OffsetDateTime::now_utc() + time::Duration::days(32))
        .format(&time::format_description::well_known::Rfc3339)
        .unwrap();
    let url = format!(
        "/v1/empresas/{}/eventos/{}/fechas",
        e.empresa,
        campana["producto_id"].as_str().unwrap()
    );
    let (s, v, _) = pedir_como(
        &app,
        Some(&e.gerencia),
        Method::POST,
        &url,
        Some(json!({"inicia_en":fecha,"modalidad":"presencial","lugar":"Lima","cupos":10})),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    let (_, r, _) = pedir(Method::GET, "/landing/revision", None).await;
    assert_eq!(r["al_dia"], false, "{r}");
    let listar = || pedir(Method::GET, "/landing/disenos", None);
    let mut captura = disenos::edicion(&listar().await.1);
    captura["nombre"] = "Selector de fecha".into();
    let guardar = || pedir(Method::POST, "/landing/disenos", Some(captura.clone()));
    assert_eq!(guardar().await.0, StatusCode::CONFLICT);
    assert_eq!(r["opciones"], json!(["a", "b"]));
    let primera = &r["fechas"][0]["id"];
    let segunda = &r["fechas"][1]["id"];
    assert_eq!(*primera, campana["fecha_evento_id"]);
    assert!(segunda.is_string());
    let aprobar = |mapa: Value| pedir(Method::POST, "/landing/aprobar", Some(json!({"mapeo":mapa})));
    let mapa = || json!({"a":primera,"b":segunda});
    assert_eq!(aprobar(mapa()).await.0, StatusCode::CONFLICT);
    for paso in ["/landing/revision", "/pasos/enlace"] {
        let (s, v, _) = pedir(Method::POST, paso, None).await;
        assert_eq!(s, StatusCode::OK, "{v}");
    }
    assert_eq!(
        pedir(Method::POST, "/pasos/aprobar", None).await.0,
        StatusCode::CONFLICT
    );
    for mal in [
        json!({"a":primera}),
        json!({"a":primera,"b":Uuid::now_v7()}),
        json!({"a":primera,"c":segunda}),
    ] {
        let (s, v, _) = aprobar(mal).await;
        assert_eq!(s, StatusCode::CONFLICT, "{v}");
        assert_eq!(v["error"]["codigo"], "aprobar_bloqueada");
    }
    let (_, actual, _) = listar().await;
    captura = disenos::edicion(&actual);
    captura["nombre"] = "Selector de fecha".into();
    let (s, res, _) = pedir(Method::POST, "/landing/disenos", Some(captura)).await;
    assert_eq!(s, StatusCode::NO_CONTENT, "{res}");
    let (s, v, _) = aprobar(mapa()).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    let (s, fragmento) = crudo(
        &app,
        Method::GET,
        &format!("{ruta}/landing/html-final?formato=fragmento"),
        None,
        Some(&e.admin),
        vec![],
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{fragmento}");
    let config: Value = serde_json::from_str(
        fragmento
            .split_once("application/json\">")
            .unwrap()
            .1
            .split_once("</script>")
            .unwrap()
            .0,
    )
    .unwrap();
    for (tipo, indices) in [
        ("opcion_unica", json!([2, 3])),
        ("opcion_multiple", json!([4, 6, 7])),
    ] {
        let campo = config["campos"]
            .as_array()
            .unwrap()
            .iter()
            .find(|f| f["tipo"] == tipo)
            .unwrap();
        assert_eq!(campo["indices"], indices);
    }
    assert!(
        fragmento.contains(r["fechas"][1]["inicia_en"].as_str().unwrap())
            && !fragmento.contains(segunda.as_str().unwrap())
    );
    assert!(
        fragmento.contains(&format!("/l/{codigo}/registro"))
            && fragmento.contains(&format!("/l/{codigo}/medicion.js"))
    );
    let (_, marca, _) = pedir(Method::POST, "/prueba", None).await;
    // Issue #99: «Se abrió» lo anota la portada servida con el enlace de prueba.
    let visita = format!("/l/{codigo}/?prueba={}", marca["marca_prueba"].as_str().unwrap());
    assert_eq!(
        crudo(&app, Method::GET, &visita, None, None, vec![]).await.0,
        StatusCode::OK
    );
    for ruta in ["/comprobaciones/abrio", "/comprobaciones/meta"] {
        let (s, v, _) = pedir(Method::POST, ruta, None).await;
        assert_eq!(s, StatusCode::OK, "{v}");
    }
    let registro_id = Uuid::now_v7();
    let mut datos = registro(&ficha, registro_id, true, "966555444", "Sí");
    datos["respuestas"][id_de(&ficha, "opcion_multiple")] = json!(["A", "C"]);
    datos["marca_prueba"] = marca["marca_prueba"].clone();
    let sesion = id_de(&ficha, "sesion");
    let receptor = format!("/l/{codigo}/registro");
    let enviar = |datos: Value| pedir_como(&app, None, Method::POST, &receptor, Some(datos));
    for alterada in [json!("x"), segunda.clone(), json!(["a", "b"])] {
        datos["respuestas"][&sesion] = alterada;
        let (s, v, _) = enviar(datos.clone()).await;
        assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{v}");
    }
    datos["respuestas"][&sesion] = json!("b");
    let (s, v, _) = enviar(datos.clone()).await;
    assert_eq!(s, StatusCode::ACCEPTED, "{v}");
    let (s, v, _) = pedir(Method::POST, "/publicar", None).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    datos["marca_prueba"] = Value::Null;
    datos["acepta_privacidad"] = json!(false);
    assert_eq!(enviar(datos.clone()).await.0, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(leads(&pool, &e.empresa, registro_id).await.is_empty());
    datos["acepta_privacidad"] = json!(true);
    for _ in 0..2 {
        let (s, v, _) = enviar(datos.clone()).await;
        assert_eq!(s, StatusCode::ACCEPTED, "{v}");
    }
    let emp = kernel::EmpresaId::desde(e.empresa.parse().unwrap());
    let mut tx = plataforma::bd::transaccion_de(&pool, emp).await.unwrap();
    let fechas: Vec<Uuid> = sqlx::query_scalar(
        "SELECT i.fecha_evento_id FROM seguimiento.leads l JOIN eventos.inscripciones i
      ON i.empresa_id=l.empresa_id AND i.lead_id=l.id WHERE l.empresa_id=$1 AND l.id_externo=$2",
    )
    .bind(emp.valor())
    .bind(registro_id.to_string())
    .fetch_all(&mut *tx)
    .await
    .unwrap();
    assert_eq!(json!(fechas), json!([segunda]));
    tx.commit().await.unwrap();

    // Al reprogramar la sesión deja de ser la que se aprobó, aunque no haya cambiado su id.
    let fecha = (time::OffsetDateTime::now_utc() + time::Duration::days(37))
        .format(&time::format_description::well_known::Rfc3339)
        .unwrap();
    let (s, v, _) = pedir_como(
        &app,
        Some(&e.gerencia),
        Method::PATCH,
        &format!("{url}/{}", segunda.as_str().unwrap()),
        Some(json!({"inicia_en":fecha,"modalidad":"presencial","lugar":"Lima","cupos":10})),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    let nuevo = Uuid::now_v7();
    datos["registro_id"] = json!(nuevo);
    let (s, v, _) = enviar(datos).await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{v}");
    assert!(leads(&pool, &e.empresa, nuevo).await.is_empty());

    // La misma página publicada retorna a edición después de cambiar el horario.
    let (_, actual, _) = listar().await;
    let d = &actual["datos"][0];
    assert_eq!(d["publicado"], true);
    let usar = format!("/landing/disenos/{}/usar", d["id"].as_str().unwrap());
    let publica = format!("/l/{codigo}/");
    let ver = || crudo(&app, Method::GET, &publica, None, None, vec![]);
    let antes = ver().await;
    assert_eq!(antes.0, StatusCode::OK);
    let (s, v, _) = pedir(Method::POST, &usar, Some(disenos::edicion(&actual))).await;
    assert_eq!(s, StatusCode::NO_CONTENT, "{v}");
    assert_eq!(antes, ver().await);
    let (_, recargada, _) = pedir(Method::GET, "", None).await;
    assert_eq!(recargada["landing"]["edicion_id"], actual["edicion_id"]);
    assert_eq!(recargada["landing"]["pagina_aprobada"], false);
    assert_eq!(recargada["landing"]["tiene_montaje_aprobado"], true);
    assert_eq!(aprobar(mapa()).await.0, StatusCode::CONFLICT);
    let (s, v, _) = pedir(Method::POST, "/landing/revision", None).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(v["pasos"]["actual"], 5);
    assert_eq!(
        pedir(Method::POST, "/pasos/aprobar", None).await.0,
        StatusCode::CONFLICT
    );
    assert_eq!(aprobar(json!({"a":primera})).await.0, StatusCode::CONFLICT);
    assert_eq!(antes, ver().await);
    let (s, v, _) = aprobar(mapa()).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(v["pasos"]["actual"], 6);
}
