//! El archivo sale del historial de la campaña y nunca se presenta como vista previa del CRM.
use super::*;
use disenos::{contar, edicion, medir};

// La ficha de una subida consulta todas las fechas en una sola transacción.
const AGENDA: usize = 4;

/// Los otros hilos pueden haber estrenado los eventos de SQLx sin suscriptor durante la migración.
/// Renueva el interés desde el hilo con la guardia activa y aparta el tráfico de preparación.
fn iniciar_medicion(contador: &registro::Registro) {
    tracing::callsite::rebuild_interest_cache();
    contador.tomar();
}

/// Descarga el original como adjunto y rechaza cualquier vista, conversión o lectura con otra empresa.
async fn original(
    contador: &registro::Registro,
    app: &Router,
    e: &Equipo,
    otra: &Equipo,
    ruta: &str,
    d: &Value,
    bytes: &[u8],
) {
    let formato = d["formato"].as_str().unwrap();
    let url = format!("{ruta}/{}/descargar?formato=", d["id"].as_str().unwrap());
    for tipo in ["vista", "zip", "html"] {
        let enlace = format!("{url}{tipo}");
        let req = Request::builder()
            .uri(&enlace)
            .header("authorization", format!("Bearer {}", e.admin))
            .body(Body::empty())
            .unwrap();
        iniciar_medicion(contador);
        let r = app.clone().oneshot(req).await.unwrap();
        medir(contador, "GET original", 31 + AGENDA);
        if tipo != formato {
            assert_eq!(r.status(), StatusCode::NOT_FOUND);
            continue;
        }
        assert_eq!(r.status(), StatusCode::OK);
        assert!(
            r.headers()["content-disposition"]
                .to_str()
                .unwrap()
                .starts_with("attachment;")
        );
        assert_eq!(r.headers()["x-content-type-options"], "nosniff");
        assert!(
            r.headers()["content-security-policy"]
                .to_str()
                .unwrap()
                .contains("sandbox")
        );
        assert_eq!(
            axum::body::to_bytes(r.into_body(), 32 * 1024 * 1024)
                .await
                .unwrap()
                .as_ref(),
            bytes
        );
        assert_eq!(
            crudo(app, Method::GET, &enlace, None, Some(&otra.admin), vec![])
                .await
                .0,
            StatusCode::NOT_FOUND
        );
    }
}

/// Mide los viajes del caso más costoso de guardado con el mismo contador que la 037.
async fn guardar(contador: &registro::Registro, app: &Router, e: &Equipo, ruta: &str, pedido: Value) {
    iniciar_medicion(contador);
    let (s, r, _) = pedir_como(app, Some(&e.admin), Method::POST, ruta, Some(pedido)).await;
    assert_eq!(s, StatusCode::NO_CONTENT, "{r}");
    medir(contador, "POST guardar subida", 38);
    assert_eq!(
        pedir_como(app, Some(&e.admin), Method::GET, ruta, None).await.0,
        StatusCode::OK
    );
    medir(contador, "GET historial con subida", 27 + AGENDA);
}

/// Guarda las tres vías de 035, con el mismo HTML por dos entradas y otro archivo comprimido.
#[tokio::test]
async fn solo_guarda_la_edicion_revisada_y_el_original_no_admite_vista() {
    // Aceptación: 039-R1 039-R2 039-R4
    // Seguridad: ni el historial ni los adjuntos se comparten entre empresas. El nombre no decide el tipo.
    // Un solo suscriptor cubre toda la sesión, desde la creación del pool hasta la última recuperación.
    let (contador, _guardia) = contar();
    let Some(pool) = comun::pool_migrado().await else {
        return;
    };
    // Las rutas heredadas del kit deben estar habilitadas para que la negativa pruebe el origen.
    let dir = std::env::temp_dir().join(format!("importadas-{}", Uuid::now_v7()));
    let (app, _) = crm_api::aplicacion_completa(
        pool.clone(),
        std::time::Duration::from_secs(10),
        comun::keycloak().await,
        Some(dir.clone()),
        plataforma::config::Invitaciones::default(),
        &plataforma::config::Captacion {
            generador_local: true,
            intervalo_salida: None,
            ..Default::default()
        },
        None,
    )
    .unwrap();
    let Base { e, campana } = base(&app).await;
    let otra = equipo(&app).await;
    let c = format!(
        "/v1/empresas/{}/campanas/{}/landing",
        e.empresa,
        campana["id"].as_str().unwrap()
    );
    let admin = Some(e.admin.as_str());
    let ruta = format!("{c}/disenos");
    let revisar = format!("{c}/revision");
    let pagina = format!("{c}/pagina");
    let subir = |tipo, bytes| crudo(&app, Method::POST, &pagina, Some(tipo), admin, bytes);
    let listar = || pedir_como(&app, admin, Method::GET, &ruta, None);
    let intentar = |p| pedir_como(&app, admin, Method::POST, &ruta, Some(p));
    assert_eq!(
        pedir_como(
            &app,
            admin,
            Method::PUT,
            &c,
            Some(landing(1, preguntas_iniciales()))
        )
        .await
        .0,
        StatusCode::OK
    );
    assert_eq!(
        subir("text/html", b"<p>Falta el formulario</p>".to_vec()).await.0,
        StatusCode::OK
    );
    let mut anterior = edicion(&listar().await.1);
    anterior["nombre"] = "Bloqueado".into();
    assert_eq!(intentar(anterior.clone()).await.0, StatusCode::CONFLICT);
    assert_eq!(
        pedir_como(&app, admin, Method::POST, &revisar, None).await.0,
        StatusCode::OK
    );
    assert_eq!(intentar(anterior.clone()).await.0, StatusCode::CONFLICT);
    let html = pagina_de_prueba();
    let zip = dominios::paquete(&html);
    let archivo = html.replace("Taller", "Curso");
    for (tipo, bytes, esperado, nombre, formato, n) in [
        (
            "text/html",
            html.as_bytes().to_vec(),
            html.as_bytes(),
            "Pegado.zip",
            "html",
            1,
        ),
        (
            "multipart/form-data; boundary=prueba",
            systeme::multipart(&html),
            html.as_bytes(),
            "Pegado.zip",
            "html",
            1,
        ),
        (
            "multipart/form-data; boundary=prueba",
            systeme::multipart(&archivo),
            archivo.as_bytes(),
            "Archivo",
            "html",
            2,
        ),
        (
            "application/zip",
            zip.clone(),
            zip.as_slice(),
            "Sitio.html",
            "zip",
            3,
        ),
    ] {
        let (s, r) = subir(tipo, bytes).await;
        assert_eq!(s, StatusCode::OK, "{r}");
        let (s, r, _) = pedir_como(&app, admin, Method::POST, &revisar, None).await;
        assert_eq!(s, StatusCode::OK, "{r}");
        assert_eq!(intentar(anterior.clone()).await.0, StatusCode::CONFLICT);
        let mut p = edicion(&listar().await.1);
        p["nombre"] = nombre.into();
        for (usuario, estado) in [
            (&e.marketing, StatusCode::FORBIDDEN),
            (&otra.admin, StatusCode::NOT_FOUND),
        ] {
            assert_eq!(
                pedir_como(&app, Some(usuario), Method::POST, &ruta, Some(p.clone()))
                    .await
                    .0,
                estado
            );
        }
        guardar(&contador, &app, &e, &ruta, p.clone()).await;
        p["nombre"] = "Otro".into();
        assert_eq!(intentar(p.clone()).await.0, StatusCode::NO_CONTENT);
        let (_, lista, _) = listar().await;
        assert_eq!(edicion(&lista), edicion(&p));
        assert_eq!(lista["datos"].as_array().unwrap().len(), n);
        let d = &lista["datos"][0];
        assert_eq!(d["nombre"], nombre);
        assert_eq!(d["formato"], formato);
        assert_eq!(d["origen"], "subida");
        assert_eq!(d["en_edicion"], true);
        original(&contador, &app, &e, &otra, &ruta, d, esperado).await;
    }
    assert_eq!(subir("text/html", html.into_bytes()).await.0, StatusCode::OK);
    recuperar(&contador, &app, &e, &otra, &ruta).await;
    disenos::auditar(&pool, &e, &campana).await;
    std::fs::remove_dir_all(dir).unwrap();
}

/// Dos sesiones compiten por la misma versión. La perdedora no altera el archivo ni el historial.
async fn recuperar(contador: &registro::Registro, app: &Router, e: &Equipo, otra: &Equipo, ruta: &str) {
    let admin = Some(e.admin.as_str());
    let (_, previa, _) = pedir_como(app, admin, Method::GET, ruta, None).await;
    let guardado = &previa["datos"][0];
    assert_eq!(guardado["formato"], "zip");
    let usar = format!("{ruta}/{}/usar", guardado["id"].as_str().unwrap());
    let elegir = |token| pedir_como(app, token, Method::POST, &usar, Some(edicion(&previa)));
    assert_eq!(elegir(Some(&otra.admin)).await.0, StatusCode::NOT_FOUND);
    assert_eq!(elegir(Some(&e.marketing)).await.0, StatusCode::FORBIDDEN);
    iniciar_medicion(contador);
    let (a, b) = tokio::join!(elegir(admin), elegir(admin));
    // Si la perdedora llega al candado, suma la consulta del origen (4) y BEGIN, ámbito y SELECT (3).
    medir(contador, "POST usar subida dos veces", 51 + 4 + 3);
    let mut estados = [a.0, b.0];
    estados.sort();
    assert_eq!(estados, [StatusCode::NO_CONTENT, StatusCode::CONFLICT]);
    let (_, actual, _) = pedir_como(app, admin, Method::GET, ruta, None).await;
    assert_eq!(actual["version"], previa["version"].as_i64().unwrap() + 1);
    assert_ne!(actual["edicion_id"], previa["edicion_id"]);
    assert_eq!(actual["datos"].as_array().unwrap().len(), 3);
    assert_eq!(actual["datos"][0]["en_edicion"], true);
    let landing = ruta.strip_suffix("/disenos").unwrap();
    let campana = landing.strip_suffix("/landing").unwrap();
    let (_, ficha, _) = pedir_como(app, admin, Method::GET, campana, None).await;
    assert_eq!(ficha["version"], actual["version"]);
    assert_eq!(ficha["landing"]["edicion_id"], actual["edicion_id"]);
    assert_eq!(ficha["landing"]["origen"], "subida");
    assert_eq!(ficha["landing"]["tiene_montaje_aprobado"], false);
    for salida in ["descargar", "vista-previa", "vista-previa?pagina=gracias"] {
        let (s, _) = crudo(
            app,
            Method::GET,
            &format!("{landing}/{salida}"),
            None,
            admin,
            vec![],
        )
        .await;
        assert_eq!(s, StatusCode::NOT_FOUND, "{salida}");
    }
    let mut p = edicion(&actual);
    p["nombre"] = "Reintento sin revisar".into();
    assert_eq!(
        pedir_como(app, admin, Method::POST, ruta, Some(p)).await.0,
        StatusCode::CONFLICT
    );
}
