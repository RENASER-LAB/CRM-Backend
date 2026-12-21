//! Pruebas del adaptador HTTP de Studios con dobles en memoria de los puertos de entrada: el código HTTP de cada error, la clave
//! idempotente, las cabeceras del video y que un error interno no muestre su texto. Sin base ni red.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use kernel::{Actor, EmpresaId, Limite, MarcaId, Pagina};
use std::sync::{Arc, Mutex};
use studios_application::ports::inbound::{
    ComandosStudios, ConsultasStudios, DatosMaterialNuevo, DatosPedido, DatosPerfil, ErrorStudios,
    FiltroProducciones, ResultadoMaterial, ResultadoProduccion, VideoDescargable,
};
use studios_application::ports::outbound::{
    CursorMateriales, CursorProducciones, MaterialVista, PerfilVista, ProduccionVista, ResumenProduccion,
};
use time::OffsetDateTime;
use tower::ServiceExt;
use uuid::Uuid;

const EMPRESA: &str = "00000000-0000-0000-0000-0000000000e1";
const PRODUCCION: Uuid = Uuid::from_u128(0xabc);

/// Doble de los comandos: guarda las claves que recibe y falla con el error que se le deje puesto.
#[derive(Default)]
struct Comandos {
    error: Mutex<Option<ErrorStudios>>,
    claves: Mutex<Vec<String>>,
}

impl Comandos {
    /// El error puesto, o `Ok`.
    fn resultado(&self) -> Result<(), ErrorStudios> {
        self.error.lock().unwrap().clone().map_or(Ok(()), Err)
    }
}

fn aceptada(estado: &'static str) -> ResultadoProduccion {
    ResultadoProduccion {
        id: PRODUCCION,
        estado,
        nueva: true,
    }
}

impl ComandosStudios for Comandos {
    async fn pedir(
        &self,
        _: &Actor,
        _: EmpresaId,
        d: DatosPedido,
    ) -> Result<ResultadoProduccion, ErrorStudios> {
        self.claves.lock().unwrap().push(d.clave);
        self.resultado().map(|()| aceptada("pendiente"))
    }
    async fn cancelar(&self, _: &Actor, _: EmpresaId, _: Uuid) -> Result<ResultadoProduccion, ErrorStudios> {
        self.resultado().map(|()| aceptada("cancelada"))
    }
    async fn aprobar(
        &self,
        _: &Actor,
        _: EmpresaId,
        _: Uuid,
        _: i32,
    ) -> Result<ResultadoProduccion, ErrorStudios> {
        self.resultado().map(|()| aceptada("lista"))
    }
    async fn devolver(
        &self,
        _: &Actor,
        _: EmpresaId,
        _: Uuid,
        _: i32,
        _: String,
    ) -> Result<ResultadoProduccion, ErrorStudios> {
        self.resultado().map(|()| aceptada("pendiente"))
    }
    async fn registrar_material(
        &self,
        _: &Actor,
        _: EmpresaId,
        _: DatosMaterialNuevo,
    ) -> Result<ResultadoMaterial, ErrorStudios> {
        self.resultado().map(|()| ResultadoMaterial {
            id: PRODUCCION,
            nuevo: true,
        })
    }
    async fn guardar_perfil(
        &self,
        _: &Actor,
        _: EmpresaId,
        _: MarcaId,
        _: DatosPerfil,
    ) -> Result<(), ErrorStudios> {
        self.resultado()
    }
}

/// Doble de las consultas: falla con el error puesto; el video es un MP4 de mentira.
#[derive(Default)]
struct Consultas {
    error: Mutex<Option<ErrorStudios>>,
}

impl Consultas {
    fn resultado(&self) -> Result<(), ErrorStudios> {
        self.error.lock().unwrap().clone().map_or(Ok(()), Err)
    }
}

impl ConsultasStudios for Consultas {
    async fn ver(&self, _: &Actor, _: EmpresaId, id: Uuid) -> Result<ProduccionVista, ErrorStudios> {
        self.resultado()?;
        Ok(ProduccionVista {
            id,
            marca: MarcaId::desde(Uuid::nil()),
            solicitante: Uuid::nil(),
            modo: "reels".into(),
            formato: "vertical".into(),
            orden: "una orden".into(),
            duracion_ms: 30_000,
            estado: "revision".into(),
            etapa: "revision".into(),
            correcciones: 1,
            nota: None,
            motivo_fallo: None,
            skill_clave: Some("reels".into()),
            skill_version: Some("1.0.0".into()),
            tiene_video: true,
            materiales: vec![],
            version: 3,
            creado_en: OffsetDateTime::UNIX_EPOCH,
        })
    }
    async fn listar(
        &self,
        _: &Actor,
        _: EmpresaId,
        f: FiltroProducciones<'_>,
    ) -> Result<Pagina<ResumenProduccion, CursorProducciones>, ErrorStudios> {
        self.resultado()?;
        let fila = ResumenProduccion {
            id: PRODUCCION,
            marca: MarcaId::desde(Uuid::nil()),
            modo: "reels".into(),
            formato: "vertical".into(),
            orden: "una orden".into(),
            duracion_ms: 30_000,
            estado: f.estado.unwrap_or("pendiente").into(),
            etapa: "transcribir".into(),
            motivo_fallo: None,
            tiene_video: false,
            version: 2,
            creado_en: OffsetDateTime::UNIX_EPOCH,
        };
        Ok(Pagina::desde_filas(
            vec![fila.clone(), fila],
            Limite::desde(Some(1)),
            |r| CursorProducciones {
                creado_en: r.creado_en,
                id: r.id,
            },
        ))
    }
    async fn video(&self, _: &Actor, _: EmpresaId, id: Uuid) -> Result<VideoDescargable, ErrorStudios> {
        self.resultado()?;
        Ok(VideoDescargable {
            bytes: b"mp4".to_vec(),
            nombre: format!("produccion-{id}.mp4\"; x=\""),
        })
    }
    async fn materiales(
        &self,
        _: &Actor,
        _: EmpresaId,
        _: Option<CursorMateriales>,
        _: Limite,
    ) -> Result<Pagina<MaterialVista, CursorMateriales>, ErrorStudios> {
        self.resultado()?;
        Ok(Pagina {
            datos: vec![],
            siguiente: None,
        })
    }
    async fn perfil(&self, _: &Actor, _: EmpresaId, marca: MarcaId) -> Result<PerfilVista, ErrorStudios> {
        self.resultado()?;
        Ok(PerfilVista {
            marca,
            publico: "jóvenes".into(),
            voz: String::new(),
            paleta: String::new(),
            tipografia: String::new(),
            ofertas: String::new(),
            referencias: String::new(),
            version: 0,
        })
    }
}

/// El router con los dobles y un actor cualquiera en las extensiones, como lo deja el middleware de identidad.
fn app(c: &Arc<Comandos>, q: &Arc<Consultas>) -> Router {
    let actor = Actor {
        usuario: None,
        admin_plataforma: false,
        membresias: vec![],
    };
    studios_inbound::rutas(c.clone(), q.clone()).layer(axum::Extension(actor))
}

/// Un pedido con cuerpo JSON opcional y cabeceras extra; devuelve estado, cabeceras y cuerpo.
async fn pedir(
    app: &Router,
    metodo: &str,
    ruta: &str,
    cuerpo: Option<&str>,
    cabeceras: &[(&str, &str)],
) -> (StatusCode, axum::http::HeaderMap, Vec<u8>) {
    let mut b = Request::builder().method(metodo).uri(ruta);
    for (k, v) in cabeceras {
        b = b.header(*k, *v);
    }
    if cuerpo.is_some() {
        b = b.header(header::CONTENT_TYPE, "application/json");
    }
    let r = app
        .clone()
        .oneshot(b.body(Body::from(cuerpo.unwrap_or_default().to_owned())).unwrap())
        .await
        .unwrap();
    let (estado, cab) = (r.status(), r.headers().clone());
    (
        estado,
        cab,
        axum::body::to_bytes(r.into_body(), 1 << 20)
            .await
            .unwrap()
            .to_vec(),
    )
}

fn base() -> String {
    format!("/v1/empresas/{EMPRESA}/studios")
}

const PEDIDO: &str = r#"{"marca_id":"00000000-0000-0000-0000-000000000001","modo":"reels","formato":"vertical","orden":"corta","duracion_ms":30000,"material_ids":["00000000-0000-0000-0000-000000000002"]}"#;

#[tokio::test]
async fn pedir_responde_202_y_pasa_la_clave_idempotente() {
    // Aceptación: 041-R1
    let (c, q) = (Arc::new(Comandos::default()), Arc::new(Consultas::default()));
    let app = app(&c, &q);
    let ruta = format!("{}/producciones", base());
    let (e, _, cuerpo) = pedir(
        &app,
        "POST",
        &ruta,
        Some(PEDIDO),
        &[("idempotency-key", "k-1"), ("x-request-id", "otro")],
    )
    .await;
    assert_eq!(e, StatusCode::ACCEPTED);
    let json: serde_json::Value = serde_json::from_slice(&cuerpo).unwrap();
    assert_eq!(json["estado"], "pendiente");
    assert_eq!(json["id"], PRODUCCION.to_string());
    pedir(
        &app,
        "POST",
        &ruta,
        Some(PEDIDO),
        &[("x-request-id", "solo-este")],
    )
    .await;
    assert_eq!(*c.claves.lock().unwrap(), ["k-1", "solo-este"]);
}

#[tokio::test]
async fn cada_error_del_caso_de_uso_tiene_su_codigo_http() {
    let (c, q) = (Arc::new(Comandos::default()), Arc::new(Consultas::default()));
    let app = app(&c, &q);
    let ruta = format!("{}/producciones", base());
    let casos = [
        (ErrorStudios::SinPermiso, StatusCode::FORBIDDEN, "sin_permiso"),
        (ErrorStudios::NoExiste, StatusCode::NOT_FOUND, "no_existe"),
        (ErrorStudios::Oculto, StatusCode::NOT_FOUND, "no_existe"),
        (
            ErrorStudios::Invalido {
                campo: "orden",
                motivo: "vacía".into(),
            },
            StatusCode::UNPROCESSABLE_ENTITY,
            "dato_invalido",
        ),
        (
            ErrorStudios::MarcaArchivada,
            StatusCode::CONFLICT,
            "marca_archivada",
        ),
        (
            ErrorStudios::SinPermisoDeUso(Uuid::nil()),
            StatusCode::CONFLICT,
            "material_sin_permiso_de_uso",
        ),
        (
            ErrorStudios::Conflicto("version", "cambió".into()),
            StatusCode::CONFLICT,
            "version",
        ),
        (
            ErrorStudios::NoDisponible("no se pudo leer el video"),
            StatusCode::SERVICE_UNAVAILABLE,
            "servicio_no_disponible",
        ),
    ];
    for (error, esperado, codigo) in casos {
        *c.error.lock().unwrap() = Some(error);
        let (e, _, cuerpo) = pedir(&app, "POST", &ruta, Some(PEDIDO), &[]).await;
        assert_eq!(e, esperado, "{codigo}");
        assert!(String::from_utf8(cuerpo).unwrap().contains(codigo), "{codigo}");
    }
}

#[tokio::test]
async fn un_error_interno_no_muestra_su_texto() {
    // Seguridad: el detalle del almacén va a las trazas, nunca a quien llama.
    let (c, q) = (Arc::new(Comandos::default()), Arc::new(Consultas::default()));
    *q.error.lock().unwrap() = Some(ErrorStudios::Almacen(kernel::ErrorAlmacen::Interno(
        "SELECT secreto FROM tabla".into(),
    )));
    let (e, _, cuerpo) = pedir(
        &app(&c, &q),
        "GET",
        &format!("{}/producciones/{PRODUCCION}", base()),
        None,
        &[],
    )
    .await;
    assert_eq!(e, StatusCode::INTERNAL_SERVER_ERROR);
    let texto = String::from_utf8(cuerpo).unwrap();
    assert!(!texto.contains("SELECT") && !texto.contains("secreto"), "{texto}");
}

#[tokio::test]
async fn el_video_sale_como_descarga_sin_cache_ni_adivinar_el_tipo() {
    // Seguridad: attachment, nosniff y sin caché compartida; el nombre no puede romper la cabecera.
    let (c, q) = (Arc::new(Comandos::default()), Arc::new(Consultas::default()));
    let (e, cab, cuerpo) = pedir(
        &app(&c, &q),
        "GET",
        &format!("{}/producciones/{PRODUCCION}/video", base()),
        None,
        &[],
    )
    .await;
    assert_eq!(e, StatusCode::OK);
    assert_eq!(cuerpo, b"mp4");
    assert_eq!(cab[header::CONTENT_TYPE], "video/mp4");
    assert_eq!(cab[header::X_CONTENT_TYPE_OPTIONS], "nosniff");
    assert_eq!(cab[header::CACHE_CONTROL], "private, no-store");
    let disp = cab[header::CONTENT_DISPOSITION].to_str().unwrap();
    assert!(disp.starts_with("attachment; filename=\""), "{disp}");
    assert!(!disp.contains("; x="), "{disp}");
}

#[tokio::test]
async fn un_video_que_no_existe_o_es_ajeno_es_404() {
    let (c, q) = (Arc::new(Comandos::default()), Arc::new(Consultas::default()));
    *q.error.lock().unwrap() = Some(ErrorStudios::NoExiste);
    let (e, cab, _) = pedir(
        &app(&c, &q),
        "GET",
        &format!("{}/producciones/{PRODUCCION}/video", base()),
        None,
        &[],
    )
    .await;
    assert_eq!(e, StatusCode::NOT_FOUND);
    assert!(cab.get(header::CONTENT_DISPOSITION).is_none());
}

#[tokio::test]
async fn un_uuid_mal_escrito_en_la_ruta_da_el_error_comun() {
    let (c, q) = (Arc::new(Comandos::default()), Arc::new(Consultas::default()));
    let (e, _, cuerpo) = pedir(
        &app(&c, &q),
        "GET",
        &format!("{}/producciones/no-es-uuid", base()),
        None,
        &[],
    )
    .await;
    assert_eq!(e, StatusCode::BAD_REQUEST);
    assert!(String::from_utf8(cuerpo).unwrap().contains("pedido_mal_formado"));
}

#[tokio::test]
async fn las_acciones_y_las_lecturas_responden_lo_esperado() {
    let (c, q) = (Arc::new(Comandos::default()), Arc::new(Consultas::default()));
    let app = app(&c, &q);
    let p = format!("{}/producciones/{PRODUCCION}", base());
    let (e, _, cuerpo) = pedir(
        &app,
        "POST",
        &format!("{p}/aprobar"),
        Some(r#"{"version":3}"#),
        &[],
    )
    .await;
    assert_eq!(
        (e, String::from_utf8(cuerpo).unwrap().contains("lista")),
        (StatusCode::OK, true)
    );
    let (e, _, _) = pedir(
        &app,
        "POST",
        &format!("{p}/devolver"),
        Some(r#"{"version":3,"nota":"más corto"}"#),
        &[],
    )
    .await;
    assert_eq!(e, StatusCode::OK);
    let (e, _, _) = pedir(&app, "POST", &format!("{p}/cancelar"), None, &[]).await;
    assert_eq!(e, StatusCode::OK);
    let (e, _, cuerpo) = pedir(&app, "GET", &p, None, &[]).await;
    assert_eq!(e, StatusCode::OK);
    assert!(String::from_utf8(cuerpo).unwrap().contains("\"version\":3"));
    let (e, _, cuerpo) = pedir(
        &app,
        "GET",
        &format!("{}/producciones?estado=lista&limite=1", base()),
        None,
        &[],
    )
    .await;
    assert_eq!(e, StatusCode::OK);
    let t = String::from_utf8(cuerpo).unwrap();
    assert!(
        t.contains("\"siguiente\":\"")
            && t.contains("\"formato\":\"vertical\"")
            && t.contains("\"marca_id\""),
        "{t}"
    );
    let (e, _, _) = pedir(
        &app,
        "GET",
        &format!("{}/producciones?despues=roto", base()),
        None,
        &[],
    )
    .await;
    assert_eq!(e, StatusCode::UNPROCESSABLE_ENTITY);
}

#[tokio::test]
async fn materiales_y_perfil_se_registran_y_se_leen() {
    let (c, q) = (Arc::new(Comandos::default()), Arc::new(Consultas::default()));
    let app = app(&c, &q);
    let material = r#"{"marca_id":"00000000-0000-0000-0000-000000000001","ruta":"clientes/a.mp4","con_permiso_uso":true}"#;
    let (e, _, _) = pedir(
        &app,
        "POST",
        &format!("{}/materiales", base()),
        Some(material),
        &[],
    )
    .await;
    assert_eq!(e, StatusCode::CREATED);
    let (e, _, _) = pedir(&app, "GET", &format!("{}/materiales", base()), None, &[]).await;
    assert_eq!(e, StatusCode::OK);
    let perfil = format!("{}/marcas/00000000-0000-0000-0000-000000000001/perfil", base());
    let (e, _, _) = pedir(
        &app,
        "PUT",
        &perfil,
        Some(r#"{"publico":"jóvenes","version":0}"#),
        &[],
    )
    .await;
    assert_eq!(e, StatusCode::NO_CONTENT);
    let (e, _, cuerpo) = pedir(&app, "GET", &perfil, None, &[]).await;
    assert_eq!(e, StatusCode::OK);
    assert!(String::from_utf8(cuerpo).unwrap().contains("jóvenes"));
    let (e, _, _) = pedir(&app, "PUT", &perfil, Some(r#"{"campo_raro":1}"#), &[]).await;
    assert!(
        e == StatusCode::UNPROCESSABLE_ENTITY || e == StatusCode::BAD_REQUEST,
        "{e}"
    );
}
