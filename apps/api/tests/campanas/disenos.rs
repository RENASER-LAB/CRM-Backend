//! Reutiliza el generador local de la 031 y sus paquetes reales en las operaciones del estudio.
use super::{Equipo, Method, Router, StatusCode, Uuid, Value, crudo, json, pedir_como, registro};
use axum::{body::Body, http::Request};
use tower::ServiceExt;
use tracing_subscriber::layer::SubscriberExt;

/// Obtiene las referencias que envía el estudio al elegir un diseño.
pub(super) fn edicion(lista: &Value) -> Value {
    json!({"version":lista["version"],"edicion_id":lista["edicion_id"]})
}

/// Compara dos capturas simultáneas de la misma edición antes del primer cambio de estilo.
pub(super) async fn primera(app: &Router, e: &Equipo, otra: &Equipo, c: &str, portada: &str) -> Value {
    let ruta = format!("{c}/landing/disenos");
    let admin = Some(e.admin.as_str());
    let (s, vacia, _) = pedir_como(app, admin, Method::GET, &ruta, None).await;
    assert_eq!(s, StatusCode::OK, "{vacia}");
    assert_eq!(vacia["datos"], json!([]));
    assert_eq!(vacia["campana_id"], c.rsplit('/').next().unwrap());
    let capturar = |nombre: &str, usuario| {
        let mut pedido = edicion(&vacia);
        pedido["nombre"] = nombre.into();
        pedir_como(app, usuario, Method::POST, &ruta, Some(pedido))
    };
    for (usuario, esperado) in [
        (None, StatusCode::UNAUTHORIZED),
        (Some(e.marketing.as_str()), StatusCode::FORBIDDEN),
        (Some(otra.admin.as_str()), StatusCode::NOT_FOUND),
    ] {
        assert_eq!(capturar("Otro", usuario).await.0, esperado);
    }
    for nombre in ["   ", &"á".repeat(201)] {
        assert_eq!(capturar(nombre, admin).await.0, StatusCode::UNPROCESSABLE_ENTITY);
    }
    let (uno, dos) = tokio::join!(capturar("  Energía  ", admin), capturar("  Energía  ", admin));
    for (estado, r, _) in [uno, dos] {
        assert_eq!(estado, StatusCode::NO_CONTENT, "{r}");
    }
    assert_eq!(capturar("Diferente", admin).await.0, StatusCode::NO_CONTENT);
    let (_, lista, _) = pedir_como(app, admin, Method::GET, &ruta, None).await;
    assert_eq!(edicion(&lista), edicion(&vacia));
    assert_eq!(lista["datos"].as_array().unwrap().len(), 1);
    let primero = &lista["datos"][0];
    // Aceptación: 039-R2
    assert_eq!(primero["nombre"], "Energía");
    assert_eq!(primero["origen"], "generador");
    assert_eq!(primero["formato"], "zip");
    assert_eq!(primero["en_edicion"], true);
    assert_eq!(primero["publicado"], false);
    let _fecha = time::OffsetDateTime::parse(
        primero["creado_en"].as_str().unwrap(),
        &time::format_description::well_known::Rfc3339,
    )
    .unwrap();
    let url = format!("{ruta}/{}/descargar?formato=", primero["id"].as_str().unwrap());
    let pedido = Request::builder()
        .uri(format!("{c}/landing/descargar"))
        .header("authorization", format!("Bearer {}", e.admin))
        .body(Body::empty())
        .unwrap();
    let paquete = app.clone().oneshot(pedido).await.unwrap();
    assert_eq!(paquete.status(), StatusCode::OK);
    let zip = axum::body::to_bytes(paquete.into_body(), 32 * 1024 * 1024)
        .await
        .unwrap();
    for (formato, contenido) in [("vista", portada.as_bytes()), ("zip", zip.as_ref())] {
        let req = Request::builder()
            .uri(format!("{url}{formato}"))
            .header("authorization", format!("Bearer {}", e.admin))
            .body(Body::empty())
            .unwrap();
        let resp = app.clone().oneshot(req).await.unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let csp = resp.headers()["content-security-policy"].to_str().unwrap();
        assert!(
            csp.contains("sandbox")
                && csp.contains("default-src 'none'")
                && csp.contains("form-action 'none'")
        );
        let bytes = axum::body::to_bytes(resp.into_body(), 32 * 1024 * 1024)
            .await
            .unwrap();
        assert!(
            bytes.as_ref() == contenido,
            "los bytes de {formato} cambiaron al guardar"
        );
        assert_eq!(
            crudo(
                app,
                Method::GET,
                &format!("{url}{formato}"),
                None,
                Some(&otra.admin),
                vec![]
            )
            .await
            .0,
            StatusCode::NOT_FOUND
        );
    }
    assert_eq!(
        crudo(app, Method::GET, &format!("{url}fuentes"), None, admin, vec![])
            .await
            .0,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    lista
}

/// Una segunda generación cambia el archivo sin cambiar la versión. El guardado anterior debe fallar.
pub(super) async fn segunda(app: &Router, e: &Equipo, c: &str, anterior: &Value) {
    let ruta = format!("{c}/landing/disenos");
    let admin = Some(e.admin.as_str());
    let (_, f, _) = pedir_como(app, admin, Method::GET, &ruta, None).await;
    assert_eq!(f["version"], anterior["version"]);
    assert_ne!(f["edicion_id"], anterior["edicion_id"]);
    let guardar = |lista: &Value| {
        let mut pedido = edicion(lista);
        pedido["nombre"] = "Claro".into();
        pedir_como(app, admin, Method::POST, &ruta, Some(pedido))
    };
    assert_eq!(guardar(anterior).await.0, StatusCode::CONFLICT);
    assert_eq!(guardar(&f).await.0, StatusCode::NO_CONTENT);
    let (_, lista, _) = pedir_como(app, admin, Method::GET, &ruta, None).await;
    assert_eq!(lista["datos"].as_array().unwrap().len(), 2);
    assert_eq!(lista["datos"][0]["nombre"], "Claro");
    assert_eq!(lista["datos"][0]["en_edicion"], true);
    assert_eq!(lista["datos"][1]["publicado"], true);
    assert_eq!(lista["datos"][1]["en_edicion"], false);
}

/// Activa el contador de la 037 en el hilo de la prueba hasta que se suelte la guardia.
pub(super) fn contar() -> (registro::Registro, tracing::subscriber::DefaultGuard) {
    let contador = registro::Registro::default();
    let guardia = tracing::subscriber::set_default(tracing_subscriber::registry().with(contador.clone()));
    tracing::callsite::rebuild_interest_cache();
    (contador, guardia)
}

/// Comprueba los límites por ruta del historial generado e importado. Las lecturas no escriben.
pub(super) fn medir(contador: &registro::Registro, operacion: &str, tope: usize) {
    let sql = contador.tomar();
    let n = registro::viajes(&sql);
    eprintln!("{operacion} requiere {n} viajes a PostgreSQL");
    assert!((1..=tope).contains(&n));
    if operacion.starts_with("GET") {
        assert!(sql.iter().filter(|s| !s.contains("identidad.")).all(|s| {
            !["UPDATE ", "INSERT ", "DELETE "]
                .iter()
                .any(|op| s.to_uppercase().contains(op))
        }));
    }
}

/// Sin el trabajador activo, mide cada ruta y confirma que recuperar el propio aprobado exige revisar y aprobar otra vez.
pub(super) async fn recuperar(app: &Router, e: &Equipo, c: &str, publica: &str, portada: &str) {
    let ruta = format!("{c}/landing/disenos");
    let admin = Some(e.admin.as_str());
    let (contador, _guardia) = contar();
    let medir = |operacion: &str, tope: usize| medir(&contador, operacion, tope);
    let (_, actual, _) = pedir_como(app, admin, Method::GET, &ruta, None).await;
    medir("GET diseños", 27);
    let mut guardar = edicion(&actual);
    guardar["nombre"] = "Fotos".into();
    let (s, r, _) = pedir_como(app, admin, Method::POST, &ruta, Some(guardar)).await;
    assert_eq!(s, StatusCode::NO_CONTENT, "{r}");
    medir("POST diseños", 78);
    let primero = actual["datos"][1]["id"].as_str().unwrap();
    let detalle = format!("{ruta}/{primero}");
    for formato in ["zip", "html"] {
        let url = format!("{detalle}/descargar?formato={formato}");
        assert_eq!(
            crudo(app, Method::GET, &url, None, admin, vec![]).await.0,
            StatusCode::OK
        );
        medir(&format!("GET diseño {formato}"), 31);
    }
    let usar = format!("{detalle}/usar");
    let (s, r, _) = pedir_como(app, admin, Method::POST, &usar, Some(edicion(&actual))).await;
    assert_eq!(s, StatusCode::NO_CONTENT, "{r}");
    medir("POST usar", 76);
    let (s, r, _) = pedir_como(
        app,
        Some(e.marketing.as_str()),
        Method::POST,
        &usar,
        Some(edicion(&actual)),
    )
    .await;
    assert_eq!(s, StatusCode::FORBIDDEN, "{r}");
    assert_eq!(
        pedir_como(app, admin, Method::POST, &usar, Some(edicion(&actual)))
            .await
            .0,
        StatusCode::CONFLICT
    );
    let (_, f, _) = pedir_como(app, admin, Method::GET, &ruta, None).await;
    assert_eq!(f["version"], actual["version"].as_i64().unwrap() + 1);
    let usado = f["datos"].as_array().unwrap().last().unwrap();
    assert_eq!(usado["en_edicion"], true);
    assert_eq!(usado["publicado"], true);
    let (s, descargada) = crudo(
        app,
        Method::GET,
        &format!("{detalle}/descargar?formato=html"),
        None,
        admin,
        vec![],
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert!(descargada == portada);
    let (_, html) = crudo(app, Method::GET, publica, None, None, vec![]).await;
    assert!(html == portada);
    let (s, r, _) = pedir_como(app, admin, Method::POST, &format!("{c}/pasos/aprobar"), None).await;
    assert_eq!(s, StatusCode::CONFLICT, "{r}");
    let (s, r, _) = pedir_como(app, admin, Method::POST, &format!("{c}/landing/revision"), None).await;
    assert_eq!(s, StatusCode::OK, "{r}");
    assert_eq!(r["pasos"]["actual"], 5, "la aprobación anterior se reutilizó");
    let (s, r, _) = pedir_como(app, admin, Method::POST, &format!("{c}/pasos/aprobar"), None).await;
    assert_eq!(s, StatusCode::OK, "{r}");
    assert_eq!(r["pasos"]["actual"], 6);
    let ajeno = format!("{ruta}/{}/usar", Uuid::now_v7());
    assert_eq!(
        pedir_como(app, admin, Method::POST, &ajeno, Some(edicion(&f)))
            .await
            .0,
        StatusCode::NOT_FOUND
    );
}

/// El permiso se vuelve a leer antes de admitir la captura.
pub(super) async fn foto_vencida(app: &Router, e: &Equipo, c: &str) {
    let ruta = format!("{c}/landing/disenos");
    let admin = Some(e.admin.as_str());
    let (_, actual, _) = pedir_como(app, admin, Method::GET, &ruta, None).await;
    let mut guardar = edicion(&actual);
    guardar["nombre"] = "No autorizada".into();
    let (s, r, _) = pedir_como(app, admin, Method::POST, &ruta, Some(guardar)).await;
    assert_eq!(s, StatusCode::CONFLICT, "{r}");
}

/// Comprueba aislamiento incluso cuando otra campaña usa el mismo producto y exactamente el mismo nombre.
pub(super) async fn homonima(app: &Router, e: &Equipo, campana: &Value, lista: &Value) {
    let raiz = format!("/v1/empresas/{}/campanas", e.empresa);
    let admin = Some(e.admin.as_str());
    let (s, otra, _) = pedir_como(
        app,
        admin,
        Method::POST,
        &raiz,
        Some(json!({"nombre":campana["nombre"],"producto_id":campana["producto_id"]})),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED, "{otra}");
    let landing = format!("{raiz}/{}/landing", otra["id"].as_str().unwrap());
    let (s, r, _) = pedir_como(
        app,
        admin,
        Method::PUT,
        &landing,
        Some(super::landing(1, super::preguntas_iniciales())),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{r}");
    let (s, _) = crudo(
        app,
        Method::POST,
        &format!("{landing}/pagina"),
        Some("text/html"),
        admin,
        super::pagina_de_prueba().into(),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let (s, r, _) = pedir_como(app, admin, Method::POST, &format!("{landing}/revision"), None).await;
    assert_eq!(s, StatusCode::OK, "{r}");
    let ruta = format!("{landing}/disenos");
    let (s, f, _) = pedir_como(app, admin, Method::GET, &ruta, None).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(f["datos"], json!([]));
    let mut pedido = edicion(&f);
    pedido["nombre"] = "Subida".into();
    let (s, r, _) = pedir_como(app, admin, Method::POST, &ruta, Some(pedido)).await;
    // La 039 permite guardar la subida revisada, pero solo en esta segunda campaña.
    assert_eq!(s, StatusCode::NO_CONTENT, "{r}");
    let (_, propia, _) = pedir_como(app, admin, Method::GET, &ruta, None).await;
    assert_eq!(propia["datos"].as_array().unwrap().len(), 1);
    assert_eq!(propia["datos"][0]["origen"], "subida");
    let prestado = format!("{ruta}/{}", lista["datos"][0]["id"].as_str().unwrap());
    let (s, r, _) = pedir_como(
        app,
        admin,
        Method::POST,
        &format!("{prestado}/usar"),
        Some(edicion(&f)),
    )
    .await;
    assert_eq!(s, StatusCode::NOT_FOUND, "{r}");
    assert_eq!(
        crudo(
            app,
            Method::GET,
            &format!("{prestado}/descargar?formato=zip"),
            None,
            admin,
            vec![]
        )
        .await
        .0,
        StatusCode::NOT_FOUND
    );
}

/// Cuenta una auditoría por diseño efectivo y comprueba que no se volcó el formulario ni el nombre elegido.
pub(super) async fn auditar(pool: &super::PgPool, e: &Equipo, campana: &Value) {
    let empresa = kernel::EmpresaId::desde(e.empresa.parse().unwrap());
    let mut tx = plataforma::bd::transaccion_de(pool, empresa).await.unwrap();
    let registros: Vec<(String,String)> = sqlx::query_as(
        "SELECT accion,cambios::text FROM campanas.auditoria
         WHERE empresa_id=$1 AND entidad_id=$2 AND accion IN ('guardar_diseno','usar_diseno') AND usuario_id IS NOT NULL")
        .bind(empresa.valor()).bind(campana["id"].as_str().unwrap().parse::<Uuid>().unwrap())
        .fetch_all(&mut *tx).await.unwrap();
    let total: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM campanas.landing_disenos WHERE empresa_id=$1 AND campana_id=$2",
    )
    .bind(empresa.valor())
    .bind(campana["id"].as_str().unwrap().parse::<Uuid>().unwrap())
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    assert!((2..=3).contains(&total));
    assert_eq!(
        registros.iter().filter(|(a, _)| a == "guardar_diseno").count() as i64,
        total
    );
    assert_eq!(registros.iter().filter(|(a, _)| a == "usar_diseno").count(), 1);
    for (_, cambios) in registros {
        let v: Value = serde_json::from_str(&cambios).unwrap();
        let campos = v["despues"].as_object().unwrap();
        assert!(campos["diseno_id"].is_string() && campos["archivo_id"].is_string());
        assert!(
            campos
                .keys()
                .all(|k| matches!(k.as_str(), "archivo_id" | "diseno_id" | "version"))
        );
    }
}

/// La agenda pudo cambiar fuera de la campaña sin modificar la versión ni el ID de la sesión.
pub(super) async fn fecha_pasada(app: &Router, e: &Equipo, c: &str) {
    let ruta = format!("{c}/landing/disenos");
    let admin = Some(e.admin.as_str());
    let (_, f, _) = pedir_como(app, admin, Method::GET, &ruta, None).await;
    let url = format!("{ruta}/{}/usar", f["datos"][0]["id"].as_str().unwrap());
    let (s, r, _) = pedir_como(app, admin, Method::POST, &url, Some(edicion(&f))).await;
    assert_eq!(s, StatusCode::CONFLICT, "{r}");
    let (_, actual, _) = pedir_como(app, admin, Method::GET, &ruta, None).await;
    assert_eq!(actual, f);
}

/// El titular no figura en la huella antigua del cuestionario. Un diseño recuperado debe detectar también ese cambio.
pub(super) async fn cambio_de_titulo(app: &Router, e: &Equipo, c: &str) {
    let admin = Some(e.admin.as_str());
    let (_, f, _) = pedir_como(app, admin, Method::GET, c, None).await;
    let mut preguntas = super::preguntas_iniciales();
    for (i, q) in preguntas.as_array_mut().unwrap().iter_mut().enumerate() {
        q["id"] = f["landing"]["preguntas"][i]["id"].clone();
    }
    let mut datos = super::landing(f["version"].as_i64().unwrap(), preguntas);
    datos["titular"] = "Un taller distinto".into();
    let (s, r, _) = pedir_como(app, admin, Method::PUT, &format!("{c}/landing"), Some(datos)).await;
    assert_eq!(s, StatusCode::OK, "{r}");
    assert_eq!(r["pasos"]["actual"], 2, "el cambio heredó la revisión anterior");
    let (s, r, _) = pedir_como(app, admin, Method::POST, &format!("{c}/landing/revision"), None).await;
    assert_eq!(s, StatusCode::CONFLICT, "{r}");
}

/// Orden A, A. Una revisión confirmada antes de elegir queda anulada y la que termina después debe fallar.
pub(super) async fn misma_edicion(app: &Router, pool: &super::PgPool, e: &Equipo, c: &str, ponente: &Value) {
    use campanas_application::{ErrorGuardar, GuardarCampanas, ports::RevisionDePagina};
    let empresa = kernel::EmpresaId::desde(e.empresa.parse().unwrap());
    let id = kernel::CampanaId::desde(c.rsplit('/').next().unwrap().parse().unwrap());
    let admin = Some(e.admin.as_str());
    let ruta = format!("{c}/landing/disenos");
    let (_, previa, _) = pedir_como(app, admin, Method::GET, &ruta, None).await;
    let actual = previa["datos"]
        .as_array()
        .unwrap()
        .iter()
        .find(|d| d["en_edicion"] == true)
        .unwrap();
    let usar = format!("{ruta}/{}/usar", actual["id"].as_str().unwrap());
    let anterior = RevisionDePagina {
        subida: None,
        version_generada: Some(previa["version"].as_i64().unwrap() as i32),
        trabajo: None,
        huella_generacion: None,
        archivo: previa["edicion_id"].as_str().unwrap().parse().unwrap(),
        estado: "sin_hallazgos",
        huella: "0".repeat(64),
        ahora: time::OffsetDateTime::now_utc(),
    };
    let (s, r, _) = pedir_como(app, admin, Method::POST, &usar, Some(edicion(&previa))).await;
    assert_eq!(s, StatusCode::NO_CONTENT, "{r}");
    let (_, despues, _) = pedir_como(app, admin, Method::GET, &ruta, None).await;
    assert_eq!(despues["edicion_id"], previa["edicion_id"]);
    assert_eq!(despues["version"], previa["version"].as_i64().unwrap() + 1);
    let (_, ficha, _) = pedir_como(app, admin, Method::GET, c, None).await;
    assert_eq!(
        ficha["pasos"]["actual"], 2,
        "la revisión anterior sobrevivió al uso"
    );
    let guardar = campanas_outbound::EscrituraCampanasPg::nuevo(pool.clone());
    let resultado = guardar
        .revisar(&kernel::Autor::sistema(), empresa, id, &anterior)
        .await;
    assert!(
        matches!(resultado, Err(ErrorGuardar::Version)),
        "se aceptó una revisión tardía de la misma página"
    );

    // Seguridad: los datos externos pueden cambiar tanto antes de revisar como antes de aprobar.
    let producto: Uuid = ficha["producto_id"].as_str().unwrap().parse().unwrap();
    let cambios = [
        (
            "permiso",
            ponente["id"].as_str().unwrap().parse().unwrap(),
            "UPDATE anuncios.recursos SET tiene_permiso=$3 WHERE empresa_id=$1 AND id=$2",
        ),
        (
            "precio",
            producto,
            "UPDATE ventas.productos SET precio=precio+CASE WHEN $3 THEN -1 ELSE 1 END WHERE empresa_id=$1 AND id=$2",
        ),
        (
            "sesión",
            producto,
            "UPDATE eventos.fechas_evento SET inicia_en=inicia_en+CASE WHEN $3 THEN interval '-1 hour' ELSE interval '1 hour' END WHERE empresa_id=$1 AND producto_id=$2",
        ),
    ];
    let cambiar = |sql: &'static str, id: Uuid, restaurar: bool| async move {
        let mut tx = plataforma::bd::transaccion_de(pool, empresa).await.unwrap();
        let r = sqlx::query(sql)
            .bind(empresa.valor())
            .bind(id)
            .bind(restaurar)
            .execute(&mut *tx)
            .await
            .unwrap();
        assert_eq!(r.rows_affected(), 1);
        tx.commit().await.unwrap();
    };
    let revisar = format!("{c}/landing/revision");
    let aprobar = format!("{c}/pasos/aprobar");
    for (ruta, esperado) in [(&revisar, 5), (&aprobar, 6)] {
        for (campo, id, sql) in cambios {
            cambiar(sql, id, false).await;
            let (s, r, _) = pedir_como(app, admin, Method::POST, ruta, None).await;
            cambiar(sql, id, true).await;
            assert_eq!(s, StatusCode::CONFLICT, "{ruta} ignoró el cambio de {campo} {r}");
        }
        let (s, r, _) = pedir_como(app, admin, Method::POST, ruta, None).await;
        assert_eq!(s, StatusCode::OK, "{r}");
        assert_eq!(r["pasos"]["actual"], esperado);
    }
}
