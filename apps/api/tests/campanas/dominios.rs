//! Dos empresas y el mismo receptor de captación bajo autoridades de ensayo.
use super::*;
use axum::http::{HeaderMap, header};
use plataforma::config::{Captacion, DominiosLocales};
use tracing_subscriber::layer::SubscriberExt;

const API: &str = "127.0.0.1:5100";

/// Un pedido directo al router, incluida la autoridad que enviaría el navegador.
async fn visitar(
    app: &Router,
    host: &str,
    ruta: &str,
    metodo: Method,
    cuerpo: Option<Value>,
    extras: &[(&str, &str)],
) -> (StatusCode, HeaderMap, String) {
    let mut p = Request::builder().method(metodo).uri(ruta);
    if !host.is_empty() {
        p = p.header("host", host);
    }
    for &(k, v) in extras {
        p = p.header(k, v);
    }
    let cuerpo = match cuerpo {
        Some(v) => {
            p = p.header(header::CONTENT_TYPE, "application/json");
            Body::from(v.to_string())
        }
        None => Body::empty(),
    };
    let r = app.clone().oneshot(p.body(cuerpo).unwrap()).await.unwrap();
    let (partes, cuerpo) = r.into_parts();
    let bytes = axum::body::to_bytes(cuerpo, 1 << 22).await.unwrap();
    (
        partes.status,
        partes.headers,
        String::from_utf8(bytes.into()).unwrap(),
    )
}

/// Solo la URL cambia entre los pedidos a la misma API con y sin dominios.
async fn abrir(app: &Router, host: &str, ruta: &str) -> (StatusCode, HeaderMap, String) {
    visitar(app, host, ruta, Method::GET, None, &[]).await
}

/// El editor envía explícitamente el par completo.
fn asignar(version: i64, nombre: &str, ruta: &str) -> Value {
    let mut datos = landing(version, preguntas_iniciales());
    datos["dominio_url"] = json!(nombre);
    datos["ruta_url"] = json!(ruta);
    datos
}

/// El ZIP de prueba incluye dos nombres ordinarios y uno que parece tener una huella sin estar verificado.
pub(super) fn paquete(html: &str) -> Vec<u8> {
    use std::io::{Cursor, Write};
    let mut z = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let version = format!("v/{}/sitio/estilo.css", "a".repeat(64));
    for (ruta, texto) in [
        ("index.html", html),
        ("css/app.css", html),
        ("img/cartel@2x.webp", "foto"),
        (&version, "version"),
    ] {
        z.start_file(
            ruta,
            zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored),
        )
        .unwrap();
        z.write_all(texto.as_bytes()).unwrap();
    }
    z.finish().unwrap().into_inner()
}

/// Usa el flujo normal del equipo para aprobar la versión. Deja el paso seis al navegador.
async fn aprobar(app: &Router, admin: &str, ruta: &str, html: &str) {
    let (s, r) = crudo(
        app,
        Method::POST,
        &format!("{ruta}/landing/pagina"),
        Some("application/zip"),
        Some(admin),
        paquete(html),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{r}");
    for paso in ["landing/revision", "pasos/enlace", "pasos/aprobar"] {
        let (s, r, _) = pedir_como(app, Some(admin), Method::POST, &format!("{ruta}/{paso}"), None).await;
        assert_eq!(s, StatusCode::OK, "{paso}: {r}");
    }
}

/// El alias redirige a la misma base incluso antes de publicar. Solo la ruta con barra entrega el documento.
async fn alias(sitios: &Router, codigo: &str, consulta: &str) -> String {
    let origen = format!("/l/{codigo}{consulta}");
    let destino = format!("/l/{codigo}/{consulta}");
    for metodo in [Method::GET, Method::HEAD] {
        let (s, h, cuerpo) = visitar(
            sitios,
            API,
            &origen,
            metodo,
            None,
            &[("x-forwarded-host", "ajeno.localhost")],
        )
        .await;
        assert_eq!(s, StatusCode::TEMPORARY_REDIRECT);
        assert_eq!(h[header::LOCATION], destino);
        assert_eq!(h[header::CACHE_CONTROL], "no-store");
        assert_eq!(h[header::REFERRER_POLICY], "no-referrer");
        assert!(cuerpo.is_empty() && !h.contains_key(header::SET_COOKIE));
    }
    destino
}

/// La visita del navegador y el envío firmado completan la prueba sin crear clientes.
async fn publicar(
    api: &Router,
    sitios: &Router,
    b: &Base,
    nombre: &str,
    base: &str,
    html: &str,
) -> (Value, String) {
    let host = format!("{nombre}:5100");
    let ruta = ruta_de(b);
    let accion = |sufijo: &str| {
        let ruta = format!("{ruta}/{sufijo}");
        async move { pedir_como(api, Some(&b.e.admin), Method::POST, &ruta, None).await }
    };
    let (s, ficha, _) = pedir_como(
        api,
        Some(&b.e.admin),
        Method::PUT,
        &format!("{ruta}/landing"),
        Some(asignar(1, nombre, base)),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{ficha}");
    assert_eq!(abrir(sitios, &host, base).await.0, StatusCode::NOT_FOUND);
    aprobar(api, &b.e.admin, &ruta, html).await;
    let (s, err, _) = accion("comprobaciones/abrio").await;
    assert_eq!(
        (s, err["error"]["codigo"].as_str()),
        (StatusCode::CONFLICT, Some("no_se_puede_comprobar"))
    );
    let (s, r, _) = accion("prueba").await;
    assert_eq!(s, StatusCode::OK, "{r}");
    let marca = r["marca_prueba"].as_str().unwrap();
    let codigo = b.campana["codigo"].as_str().unwrap();
    let consulta = format!("?utm_source=a%2Bb&utm_medium=red+social&utm_source=c&prueba={marca}");
    let codigo_firmado = alias(sitios, codigo, &consulta).await;
    let (s, h, vista) = abrir(sitios, API, &codigo_firmado).await;
    assert_eq!(s, StatusCode::OK);
    // Seguridad: el alias no delata si el código existe, ni confía en rutas o autoridades codificadas.
    for clave in [codigo, "zzzzzzzz"] {
        let destino = alias(sitios, clave, "").await;
        assert_eq!(abrir(sitios, API, &destino).await.0, StatusCode::NOT_FOUND);
    }
    for ruta in ["/l/..", "/l/%2f%2fajeno", "/l/no_vale"] {
        let (s, h, _) = abrir(sitios, API, ruta).await;
        assert_eq!(s, StatusCode::NOT_FOUND);
        assert!(!h.contains_key(header::LOCATION));
    }
    let (inicio, fin) = html.split_once("</form>").unwrap();
    assert!(vista.starts_with(inicio) && vista.ends_with(&format!("</form>{fin}")));
    assert_eq!(vista.matches("data-rn-registro").count(), 1);
    let montada = vista.replace(&format!("/l/{codigo}/"), "./");
    for destino in ["./registro", "./medicion.js", "./montaje.js"] {
        assert!(montada.contains(destino), "{destino}");
    }
    let cookie = h[header::SET_COOKIE].to_str().unwrap();
    assert!(cookie.contains(&format!(
        "Path=/l/{codigo}/; Max-Age=300; HttpOnly; SameSite=Strict"
    )));
    assert!(!cookie.contains(marca));
    let cookie = cookie.split(';').next().unwrap();
    assert_eq!(
        visitar(
            sitios,
            API,
            &format!("/l/{codigo}/"),
            Method::GET,
            None,
            &[("cookie", cookie)]
        )
        .await
        .0,
        StatusCode::NOT_FOUND
    );
    let url_foto = format!("/l/{codigo}/img/cartel@2x.webp");
    let (s, h, foto) = visitar(sitios, API, &url_foto, Method::GET, None, &[("cookie", cookie)]).await;
    assert_eq!((s, foto.as_str()), (StatusCode::OK, "foto"));
    assert_eq!(h[header::CONTENT_TYPE], "image/webp");
    let estilo = format!("/l/{codigo}/css/app.css");
    assert_eq!(abrir(sitios, API, &estilo).await.0, StatusCode::NOT_FOUND);
    let (s, _, css) = visitar(sitios, API, &estilo, Method::GET, None, &[("cookie", cookie)]).await;
    assert_eq!((s, css.as_str()), (StatusCode::OK, html));
    let dir = format!("{}/", base.trim_end_matches('/'));
    let enlace = format!("{dir}?prueba={marca}");
    assert_eq!(abrir(sitios, &host, &dir).await.0, StatusCode::NOT_FOUND);
    assert_eq!(
        abrir(sitios, &host, &format!("{enlace}0")).await.0,
        StatusCode::NOT_FOUND
    );
    let (s, h, contenido) = visitar(sitios, &host, &enlace, Method::HEAD, None, &[]).await;
    assert_eq!(s, StatusCode::OK);
    assert!(!h.contains_key(header::SET_COOKIE) && contenido.is_empty());
    let (s, _, _) = accion("comprobaciones/meta").await;
    assert_eq!(s, StatusCode::OK);
    let id = Uuid::now_v7();
    let mut datos = registro(&ficha, id, true, "987654321", "Sí");
    datos["marca_prueba"] = json!(marca);
    let (s, _, r) = visitar(
        sitios,
        &host,
        &format!("{dir}registro"),
        Method::POST,
        Some(datos),
        &[],
    )
    .await;
    assert_eq!(s, StatusCode::ACCEPTED, "{r}");
    assert_eq!(accion("publicar").await.0, StatusCode::CONFLICT);
    for _ in 0..2 {
        let (s, h, contenido) = abrir(sitios, &host, &enlace).await;
        assert_eq!(s, StatusCode::OK, "{contenido}");
        assert_eq!(contenido, montada);
        assert!(
            h[header::CONTENT_SECURITY_POLICY]
                .to_str()
                .unwrap()
                .contains("form-action 'none'")
        );
        assert_eq!(h[header::CACHE_CONTROL], "private, no-store");
        let cookie = h[header::SET_COOKIE].to_str().unwrap();
        assert!(cookie.contains(&format!("Path={dir}; Max-Age=300; HttpOnly; SameSite=Strict")));
        assert!(!cookie.contains(marca) && !cookie.contains("Domain="));
        let cookie = cookie.split(';').next().unwrap();
        // Seguridad: el permiso deja pasar dependencias pasivas del ZIP y no autoriza la portada.
        let imagen = format!("{dir}img/cartel@2x.webp");
        assert_eq!(abrir(sitios, &host, &imagen).await.0, StatusCode::NOT_FOUND);
        let (s, _, foto) = visitar(sitios, &host, &imagen, Method::GET, None, &[("cookie", cookie)]).await;
        assert_eq!((s, foto.as_str()), (StatusCode::OK, "foto"));
        let motor = format!("{dir}montaje.js");
        assert_eq!(abrir(sitios, &host, &motor).await.0, StatusCode::NOT_FOUND);
        let (s, h, guion) = visitar(sitios, &host, &motor, Method::GET, None, &[("cookie", cookie)]).await;
        assert_eq!(s, StatusCode::OK);
        assert!(
            h[header::CONTENT_TYPE]
                .to_str()
                .unwrap()
                .starts_with("text/javascript")
        );
        assert!(guion.contains("config.registro"));
        assert_eq!(
            visitar(sitios, &host, &dir, Method::GET, None, &[("cookie", cookie)])
                .await
                .0,
            StatusCode::NOT_FOUND
        );
    }
    if base == "/lima" {
        // Mover el sitio obliga a comprobar la nueva dirección aunque siga vigente el archivo.
        let (_, actual, _) = pedir_como(api, Some(&b.e.admin), Method::GET, &ruta, None).await;
        assert!(actual["landing"]["publicada_en"].is_string());
        let mut version = actual["version"].as_i64().unwrap();
        for direccion in [base, "/traslado", base] {
            let mut datos = asignar(version, nombre, direccion);
            datos["preguntas"] = actual["landing"]["preguntas"].clone();
            let (s, r, _) = pedir_como(
                api,
                Some(&b.e.admin),
                Method::PUT,
                &format!("{ruta}/landing"),
                Some(datos),
            )
            .await;
            assert_eq!(s, StatusCode::OK, "{r}");
            if version == actual["version"].as_i64().unwrap() {
                assert!(r["landing"]["publicada_en"].is_string());
            } else {
                assert!(r["landing"]["publicada_en"].is_null());
                assert_eq!(accion("publicar").await.0, StatusCode::CONFLICT);
            }
            version = r["version"].as_i64().unwrap();
        }
        assert_eq!(abrir(sitios, &host, &enlace).await.0, StatusCode::OK);
    }
    let (s, r, _) = accion("publicar").await;
    assert_eq!(s, StatusCode::OK, "{r}");
    let destino = alias(sitios, codigo, "?utm_source=campana%20local&fbclid=a%2Fb").await;
    let (s, _, pagina) = abrir(sitios, API, &destino).await;
    assert_eq!((s, pagina.as_str()), (StatusCode::OK, vista.as_str()));
    assert_eq!(abrir(sitios, &host, &dir).await.2, montada);
    assert_eq!(abrir(sitios, API, &format!("/l/{codigo}/")).await.2, vista);
    for (destino, base) in [(host.as_str(), dir), (API, format!("/l/{codigo}/"))] {
        let (s, h, v) = abrir(
            sitios,
            destino,
            &format!("{base}v/{}/sitio/estilo.css", "a".repeat(64)),
        )
        .await;
        assert_eq!((s, v.as_str()), (StatusCode::OK, "version"));
        assert_eq!(h[header::CACHE_CONTROL], "no-cache");
    }
    (r, montada)
}

/// El identificador siempre proviene de la campaña que creó su propio equipo.
fn ruta_de(b: &Base) -> String {
    format!(
        "/v1/empresas/{}/campanas/{}",
        b.e.empresa,
        b.campana["id"].as_str().unwrap()
    )
}

/// Ninguna autoridad ajena a la API permite alcanzar sesiones ni rutas privadas.
async fn aislamiento(sitios: &Router, b: &Base, host: &str) {
    let ruta = ruta_de(b);
    let token = format!("Bearer {}", b.e.admin);
    let auth = [("authorization", token.as_str())];
    assert_eq!(
        visitar(sitios, API, &ruta, Method::GET, None, &auth).await.0,
        StatusCode::OK
    );
    for otro in [
        "",
        host,
        "ajeno.localhost:5100",
        "localhost:9",
        "persona@127.0.0.1:5100",
        "localhost.:5100",
    ] {
        for url in [
            &ruta,
            "/v1/yo",
            "/salud",
            "/listo",
            "/openapi.json",
            "/l/abcd/",
            "/webhooks/meta",
        ] {
            assert_eq!(
                visitar(sitios, otro, url, Method::GET, None, &auth).await.0,
                StatusCode::NOT_FOUND,
                "{otro} {url}"
            );
        }
    }
    let falso = [
        ("x-forwarded-host", API),
        ("forwarded", "host=127.0.0.1:5100"),
        auth[0],
    ];
    assert_eq!(
        visitar(sitios, host, &ruta, Method::GET, None, &falso).await.0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        visitar(sitios, API, &ruta, Method::GET, None, &[auth[0], ("host", host)])
            .await
            .0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        abrir(sitios, API, &format!("http://{host}{ruta}")).await.0,
        StatusCode::NOT_FOUND
    );
    let (s, h, _) = visitar(
        sitios,
        host,
        &ruta,
        Method::OPTIONS,
        None,
        &[("origin", "http://localhost:3000")],
    )
    .await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    assert!(!h.contains_key("access-control-allow-origin"));
}

/// El sitio pasa al mismo receptor, con la campaña resuelta del lado del servidor.
async fn inscribir(pool: &PgPool, sitios: &Router, b: &Base, host: &str, ficha: &Value) {
    let id = Uuid::now_v7();
    let parcial = registro(ficha, id, false, "989898989", "Sí");
    let completo = registro(ficha, id, true, "989898989", "Sí");
    let enviar = |valor| visitar(sitios, host, "/lima/registro", Method::POST, Some(valor), &[]);
    let mut sin_consentimiento = parcial.clone();
    sin_consentimiento["acepta_privacidad"] = json!(false);
    assert_eq!(
        enviar(sin_consentimiento).await.0,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    assert_eq!(
        enviar(json!("a".repeat(17000))).await.0,
        StatusCode::PAYLOAD_TOO_LARGE
    );
    assert!(leads(pool, &b.e.empresa, id).await.is_empty());
    for (datos, finalizado) in [(parcial, false), (completo.clone(), true), (completo, true)] {
        let (s, _, r) = enviar(datos).await;
        assert_eq!(s, StatusCode::ACCEPTED, "{r}");
        assert_eq!(leads(pool, &b.e.empresa, id).await, [finalizado]);
    }
    let guion = abrir(sitios, host, "/lima/medicion.js").await;
    assert_eq!(guion.0, StatusCode::OK);
    assert!(guion.2.contains(b.campana["codigo"].as_str().unwrap()));
    let empresa = kernel::EmpresaId::desde(b.e.empresa.parse().unwrap());
    let mut tx = plataforma::bd::transaccion_de(pool, empresa).await.unwrap();
    let campana: Uuid =
        sqlx::query_scalar("SELECT campana_id FROM seguimiento.leads WHERE empresa_id=$1 AND id_externo=$2")
            .bind(empresa.valor())
            .bind(id.to_string())
            .fetch_one(&mut *tx)
            .await
            .unwrap();
    assert_eq!(b.campana["id"], campana.to_string());
    tx.commit().await.unwrap();
}

/// Una subida deja la página anterior a la vista hasta que se aprueba el nuevo archivo.
async fn editar(api: &Router, sitios: &Router, b: &Base, nombre: &str, host: &str) {
    let ruta = ruta_de(b);
    let codigo = b.campana["codigo"].as_str().unwrap();
    let anterior = abrir(sitios, host, "/lima/").await.2;
    let otra = pagina_de_prueba().replace("Taller", "Taller nuevo");
    let (s, r) = crudo(
        api,
        Method::POST,
        &format!("{ruta}/landing/pagina"),
        Some("text/html"),
        Some(&b.e.admin),
        otra.clone().into(),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{r}");
    for paso in ["landing/revision", "pasos/enlace", "pasos/aprobar"] {
        assert_eq!(abrir(sitios, host, "/lima/").await.2, anterior);
        let (s, r, _) = pedir_como(
            api,
            Some(&b.e.admin),
            Method::POST,
            &format!("{ruta}/{paso}"),
            None,
        )
        .await;
        assert_eq!(s, StatusCode::OK, "{paso}: {r}");
    }
    let nueva = abrir(sitios, API, &format!("/l/{codigo}/")).await.2;
    assert!(nueva.starts_with(otra.split_once("</form>").unwrap().0));
    let otra = nueva.replace(&format!("/l/{codigo}/"), "./");
    assert_ne!(otra, anterior);
    assert_eq!(abrir(sitios, host, "/lima/").await.2, otra);
    let (_, actual, _) = pedir_como(api, Some(&b.e.admin), Method::GET, &ruta, None).await;
    let datos = asignar(actual["version"].as_i64().unwrap(), nombre, "/nueva/");
    let (s, r, _) = pedir_como(
        api,
        Some(&b.e.admin),
        Method::PUT,
        &format!("{ruta}/landing"),
        Some(datos),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{r}");
    assert_eq!(abrir(sitios, host, "/lima/").await.0, StatusCode::NOT_FOUND);
    assert_eq!(abrir(sitios, host, "/nueva/").await.2, otra);
}

/// La misma empresa puede asignar otra campaña a la raíz, pero no duplicar una asignación.
async fn otra_campana(api: &Router, b: &Base) -> Base {
    let c = &b.campana;
    let e = &b.e;
    let (s,campana,_)=pedir_como(api,Some(&e.admin),Method::POST,&format!("/v1/empresas/{}/campanas",e.empresa),
        Some(json!({"producto_id":c["producto_id"],"fecha_evento_id":c["fecha_evento_id"],"cuenta_anuncios_id":c["cuenta_anuncios_id"],
            "nombre":format!("Otro {}",slug()),"frase":"Quiero asistir","plantilla_confirmacion":"seguimiento"}))).await;
    assert_eq!(s, StatusCode::CREATED, "{campana}");
    Base {
        e: Equipo {
            empresa: e.empresa.clone(),
            marca: e.marca.clone(),
            admin: e.admin.clone(),
            gerencia: e.gerencia.clone(),
            atencion: e.atencion.clone(),
            marketing: e.marketing.clone(),
        },
        campana,
    }
}

/// Visita la asignación real de dos empresas con la misma subruta y ejerce los límites del ensayo.
#[tokio::test]
async fn dominio_asignado_aisla_empresas_y_api() {
    // Aceptación: 038-D1
    // Aceptación: 038-D2
    // Aceptación: 038-D3
    // Aceptación: 038-D4
    // Aceptación: 038-D5
    // Aceptación: 038-D6
    // Aceptación: 038-D7
    // Seguridad: el host habilitado no da acceso a sesiones, campañas ajenas, archivos privados ni borradores.
    let Some(pool) = comun::pool_migrado().await else {
        return;
    };
    let dir = std::env::temp_dir().join(format!("dominio-{}", Uuid::now_v7()));
    let keycloak = comun::keycloak().await;
    let construir = |dominios| {
        crm_api::aplicacion_http(
            pool.clone(),
            std::time::Duration::from_secs(10),
            keycloak.clone(),
            Some(dir.clone()),
            plataforma::config::Invitaciones::default(),
            (
                &Captacion {
                    dominios,
                    clave_prueba: Some("a".repeat(32)),
                    intervalo_salida: None,
                    ..Default::default()
                },
                &["http://localhost:3000".parse().unwrap()],
            ),
            None,
        )
        .unwrap()
        .0
    };
    let api = construir(None);
    let a = base(&api).await;
    let b = base(&api).await;
    let nombre = format!("{}.localhost", slug());
    let otro = format!("{}.localhost", slug());
    let host = format!("{nombre}:5100");
    let ajeno = format!("{otro}:5100");
    let configurar = |empresa: &str, marca: &str| {
        construir(Some(
            DominiosLocales::leer(
                &format!("{nombre}={empresa}:{marca},{otro}={}:{}", b.e.empresa, b.e.marca),
                API.parse().unwrap(),
            )
            .unwrap(),
        ))
    };
    let sitios = configurar(&a.e.empresa, &a.e.marca);
    aislamiento(&sitios, &a, &host).await;
    let (ficha, montada) = publicar(&api, &sitios, &a, &nombre, "/lima", &pagina_de_prueba()).await;
    let raiz = otra_campana(&api, &a).await;
    let url = format!("{}/landing", ruta_de(&raiz));
    let (s, r, _) = pedir_como(
        &api,
        Some(&raiz.e.admin),
        Method::PUT,
        &url,
        Some(asignar(1, &nombre, "/lima")),
    )
    .await;
    assert_eq!(
        (s, r["error"]["codigo"].as_str()),
        (StatusCode::CONFLICT, Some("direccion_repetida"))
    );
    let portada = pagina_de_prueba().replace("Taller", "Principal");
    let (_, portada) = publicar(&api, &sitios, &raiz, &nombre, "/", &portada).await;
    let otro_html = pagina_de_prueba().replace("Taller", "Segunda empresa");
    let (_, otro_html) = publicar(&api, &sitios, &b, &otro, "/lima/", &otro_html).await;
    assert_eq!(abrir(&sitios, &host, "/").await.2, portada);
    assert_eq!(
        abrir(&sitios, &host, "/css/app.css").await.2,
        pagina_de_prueba().replace("Taller", "Principal")
    );
    assert_eq!(
        abrir(&sitios, &host, "/lima/css/app.css").await.2,
        pagina_de_prueba()
    );
    assert_eq!(abrir(&sitios, &ajeno, "/lima/").await.2, otro_html);
    assert_eq!(abrir(&sitios, &ajeno, "/").await.0, StatusCode::NOT_FOUND);
    assert_eq!(
        abrir(&configurar(&a.e.empresa, &b.e.marca), &host, "/lima/")
            .await
            .0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        abrir(&configurar(&b.e.empresa, &b.e.marca), &host, "/lima/")
            .await
            .0,
        StatusCode::NOT_FOUND
    );
    let (s, h, _) = abrir(&sitios, &host, "/lima?ref=a").await;
    assert_eq!(s, StatusCode::TEMPORARY_REDIRECT);
    assert_eq!(h["location"], "/lima/?ref=a");
    let falsos = [
        ("x-forwarded-host", ajeno.as_str()),
        ("forwarded", "host=ajeno.localhost"),
    ];
    assert_eq!(
        visitar(&sitios, &host, "/lima/", Method::GET, None, &falsos)
            .await
            .2,
        montada
    );
    assert_eq!(
        visitar(
            &sitios,
            "falso.localhost:5100",
            "/lima/",
            Method::GET,
            None,
            &[("x-forwarded-host", &host)]
        )
        .await
        .0,
        StatusCode::NOT_FOUND
    );
    for ruta in [
        "/lima/_fuentes/",
        "/lima/../",
        "/lima%2f",
        "/limax/",
        "//lima/",
        "/lima%5C",
        "/lima/.git",
        "/lima/archivo.zip",
    ] {
        assert_eq!(
            abrir(&sitios, &host, ruta).await.0,
            StatusCode::NOT_FOUND,
            "{ruta}"
        );
    }
    {
        let registro = registro::Registro::default();
        let _guardia =
            tracing::subscriber::set_default(tracing_subscriber::registry().with(registro.clone()));
        tracing::callsite::rebuild_interest_cache();
        let (s, h, html) = abrir(&sitios, &host, "/lima/").await;
        assert_eq!((s, html.as_str()), (StatusCode::OK, montada.as_str()));
        assert_eq!(h["cache-control"], "no-cache");
        let sql = registro.tomar();
        let n = registro::viajes(&sql);
        eprintln!("GET portada por dominio requiere {n} viajes a PostgreSQL");
        assert!((1..=12).contains(&n));
    }
    inscribir(&pool, &sitios, &a, &host, &ficha).await;
    let tercera = otra_campana(&api, &a).await;
    let (s, r, _) = pedir_como(
        &api,
        Some(&a.e.admin),
        Method::PUT,
        &format!("{}/landing", ruta_de(&tercera)),
        Some(asignar(1, &nombre, "/lima/")),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{r}");
    assert_eq!(abrir(&sitios, &host, "/lima/").await.0, StatusCode::NOT_FOUND);
    let (s, r, _) = pedir_como(
        &api,
        Some(&a.e.admin),
        Method::PUT,
        &format!("{}/landing", ruta_de(&tercera)),
        Some(asignar(r["version"].as_i64().unwrap(), &nombre, "/otra")),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{r}");
    editar(&api, &sitios, &a, &nombre, &host).await;
    let (s, _, _) = comun::pedir(
        &api,
        Method::POST,
        &format!("/v1/empresas/{}/suspender", a.e.empresa),
        None,
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(abrir(&sitios, &host, "/nueva/").await.0, StatusCode::NOT_FOUND);
    assert_eq!(abrir(&sitios, &ajeno, "/lima/").await.2, otro_html);
    let (s, r, _) = pedir_como(
        &api,
        Some(&b.e.admin),
        Method::POST,
        &format!("{}/terminar", ruta_de(&b)),
        None,
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{r}");
    assert_eq!(abrir(&sitios, &ajeno, "/lima/").await.0, StatusCode::NOT_FOUND);
    std::fs::remove_dir_all(dir).unwrap();
}

/// Una página de ensayo carga CSS y tipografías sin propagar la marca en cada URL.
pub(super) async fn activos_del_kit(app: &Router, codigo: &str, marca: &str, zip: &str) {
    let (s, h, _) = abrir(app, API, &format!("/l/{codigo}/?prueba={marca}")).await;
    assert_eq!(s, StatusCode::OK);
    let cookie = h[header::SET_COOKIE].to_str().unwrap().split(';').next().unwrap();
    for (archivo, tipo) in [
        ("estilos.css", "text/css; charset=utf-8"),
        ("hanken.woff2", "font/woff2"),
        ("unbounded.woff2", "font/woff2"),
    ] {
        let sufijo = format!("/sitio/{archivo}");
        let (prefijo, _) = zip.split_once(&sufijo).unwrap();
        let huella = &prefijo[prefijo.len() - 64..];
        let ruta = format!("/l/{codigo}/v/{huella}{sufijo}");
        assert_eq!(abrir(app, API, &ruta).await.0, StatusCode::NOT_FOUND);
        assert_eq!(
            visitar(
                app,
                "otro.localhost:5100",
                &ruta,
                Method::GET,
                None,
                &[("cookie", cookie)]
            )
            .await
            .0,
            StatusCode::NOT_FOUND
        );
        let peticion = Request::builder()
            .uri(&ruta)
            .header(header::HOST, API)
            .header(header::COOKIE, cookie)
            .body(Body::empty())
            .unwrap();
        let respuesta = app.clone().oneshot(peticion).await.unwrap();
        assert_eq!(respuesta.status(), StatusCode::OK, "{ruta}");
        assert_eq!(respuesta.headers()[header::CONTENT_TYPE], tipo);
        assert_eq!(respuesta.headers()[header::CACHE_CONTROL], "private, no-store");
        assert!(!respuesta.headers().contains_key(header::SET_COOKIE));
        let bytes = axum::body::to_bytes(respuesta.into_body(), 1 << 22)
            .await
            .unwrap();
        assert!(!bytes.is_empty());
    }
}
