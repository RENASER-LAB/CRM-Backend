//! Pruebas HTTP de Studios (spec 041): pedidos reales a la aplicación completa contra PostgreSQL 18 de prueba y un Keycloak de
//! mentira (`comun`). Pedir con clave idempotente, ver y aislar por empresa y por marca, el recorrido pedir → trabajador →
//! revisión → descarga → aprobar, devolver y la auditoría. El trabajador corre con los pasos lentos simulados (la pieza T2 pone
//! los de verdad): lo demás es real (cola, PostgreSQL, carpetas, rutas).
//!
//! Necesitan `TEST_DATABASE_URL` y `TEST_DATABASE_URL_MIGRACIONES`. Sin ellas se saltan, salvo con `EXIGIR_BD=1`.
#![allow(clippy::unwrap_used)]

mod comun;
mod comun_pub;

use axum::Router;
use axum::body::Body;
use axum::http::{HeaderMap, Method, Request, StatusCode};
use comun_pub::{Escenario, escenario};
use crm_api::EntornoStudios;
use plataforma::config::{Invitaciones, Studios};
use serde_json::{Value, json};
use sqlx::PgPool;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use std::time::Duration;
use studios_application::ports::outbound::{
    ActorAuditoria, ControlCalidad, DatosAuditoria, Encargo, ErrorPaso, MaterialParaMontar, Materiales,
    Montador, Planificador, PropuestaPlan, SkillUsada, Transcriptor, VideoMontado,
};
use studios_application::use_cases::{Limites, Procesador, ResultadoProcesar};
use studios_domain::{Corte, DatosMaterial, Formato, Material, Palabra, PlanEdicion, RutaRelativa};
use studios_outbound::{CarpetasDisco, ColaProduccionesPg, MaterialesPg, PerfilesPg, PlanesPg};
use tokio::sync::Mutex;
use tower::ServiceExt;
use uuid::Uuid;

/// La cola es global a la base: las pruebas que crean producciones se turnan para que un trabajador no tome las de otra.
static SERIE: LazyLock<Mutex<()>> = LazyLock::new(|| Mutex::new(()));

/// Los pasos lentos simulados: el plan cubre el material, el montaje escribe un archivo y el control pasa.
#[derive(Clone, Copy)]
struct Simulados;

impl Transcriptor for Simulados {
    async fn transcribir(&self, _: &Path) -> Result<Vec<Palabra>, ErrorPaso> {
        Ok(vec![Palabra {
            texto: "hola".into(),
            inicio_ms: 0,
            fin_ms: 400,
        }])
    }
}

impl Planificador for Simulados {
    async fn planear(&self, e: &Encargo) -> Result<PropuestaPlan, ErrorPaso> {
        let material = e.materiales[0].id;
        let corte = |i, f, g| Corte {
            material,
            inicio_ms: i,
            fin_ms: f,
            es_gancho: g,
        };
        Ok(PropuestaPlan {
            titulo: "Plan de prueba".into(),
            cortes: vec![corte(0, 15_000, true), corte(20_000, 35_000, false)],
            con_subtitulos: true,
            skill: SkillUsada {
                clave: "reels".into(),
                version: "1".into(),
            },
            tokens: 10,
        })
    }
}

impl Montador for Simulados {
    async fn medir(&self, _: &Path) -> Result<(String, u32), ErrorPaso> {
        Ok(("c".repeat(64), 60_000))
    }

    async fn montar(
        &self,
        _: &PlanEdicion,
        _: Formato,
        _: &[MaterialParaMontar],
        destino: &Path,
    ) -> Result<VideoMontado, ErrorPaso> {
        let dir = destino.parent().ok_or(ErrorPaso::Servicio)?;
        std::fs::create_dir_all(dir).map_err(|_| ErrorPaso::Servicio)?;
        std::fs::write(destino, b"mp4 de prueba").map_err(|_| ErrorPaso::Servicio)?;
        Ok(VideoMontado {
            ruta: destino.to_path_buf(),
        })
    }

    async fn controlar(
        &self,
        _: &VideoMontado,
        p: &PlanEdicion,
        _: Formato,
    ) -> Result<ControlCalidad, ErrorPaso> {
        Ok(ControlCalidad {
            duracion_ms: p.duracion_ms() as u32,
            ancho: 1080,
            alto: 1920,
            problemas: vec![],
        })
    }
}

/// Todo lo de una prueba: la app, la base, las carpetas y el escenario con su material.
struct Mundo {
    app: Router,
    pool: PgPool,
    e: Escenario,
    entrada: PathBuf,
    salida: PathBuf,
    material: Uuid,
}

impl Mundo {
    /// Una app con carpetas temporales propias, un escenario (empresa, marca y gente) y un material con permiso de uso.
    async fn nuevo() -> Option<Self> {
        let pool = comun::pool_migrado().await?;
        let base = std::env::temp_dir().join(format!("studios-{}", Uuid::new_v4().simple()));
        let (entrada, salida) = (base.join("entrada"), base.join("salida"));
        std::fs::create_dir_all(&entrada).unwrap();
        let config = Studios {
            dir_entrada: entrada.clone(),
            dir_salida: salida.clone(),
            ..Studios::default()
        };
        let (app, _) = crm_api::aplicacion_con_studios(
            pool.clone(),
            Duration::from_secs(10),
            comun::keycloak().await,
            None,
            Invitaciones::default(),
            (&plataforma::config::Captacion::default(), &[]),
            None,
            config,
        )
        .unwrap();
        let e = escenario(&app).await;
        // Cada empresa tiene su propia carpeta de entrada: `<entrada>/<empresa>/`.
        std::fs::create_dir_all(entrada.join(&e.empresa)).unwrap();
        std::fs::write(entrada.join(&e.empresa).join("curso.mp4"), b"video de prueba").unwrap();
        let material = Uuid::now_v7();
        let m = Material::nuevo(DatosMaterial {
            id: material,
            empresa: e.empresa_id(),
            marca: e.marca_id(),
            ruta: RutaRelativa::nueva("curso.mp4").unwrap(),
            huella: Uuid::new_v4().simple().to_string() + &Uuid::new_v4().simple().to_string(),
            duracion_ms: 60_000,
            con_permiso_uso: true,
            permiso_vence_en: None,
            registrado_por: e.marketing_id.parse().unwrap(),
        })
        .unwrap();
        let auditoria = DatosAuditoria {
            actor: ActorAuditoria::Sistema,
            usuario: None,
            accion: "registrar_material",
        };
        MaterialesPg::nuevo(pool.clone())
            .registrar(&m, &auditoria)
            .await
            .unwrap();
        Some(Self {
            app,
            pool,
            e,
            entrada,
            salida,
            material,
        })
    }

    /// `…/studios` + lo que siga, de la empresa del escenario.
    fn ruta(&self, resto: &str) -> String {
        format!("/v1/empresas/{}/studios{resto}", self.e.empresa)
    }

    /// Un pedido con token y, si se da, `Idempotency-Key`: estado, cabeceras y cuerpo crudo.
    async fn crudo(
        &self,
        token: &str,
        metodo: Method,
        ruta: &str,
        cuerpo: Option<Value>,
        clave: Option<&str>,
    ) -> (StatusCode, HeaderMap, Vec<u8>) {
        let mut req = Request::builder()
            .method(metodo)
            .uri(ruta)
            .header("authorization", format!("Bearer {token}"));
        if let Some(c) = clave {
            req = req.header("idempotency-key", c);
        }
        let body = match cuerpo {
            Some(v) => {
                req = req.header("content-type", "application/json");
                Body::from(v.to_string())
            }
            None => Body::empty(),
        };
        let r = self.app.clone().oneshot(req.body(body).unwrap()).await.unwrap();
        let (estado, cabeceras) = (r.status(), r.headers().clone());
        (
            estado,
            cabeceras,
            axum::body::to_bytes(r.into_body(), 1 << 24)
                .await
                .unwrap()
                .to_vec(),
        )
    }

    /// Lo mismo, con el cuerpo como JSON.
    async fn pedir(
        &self,
        token: &str,
        metodo: Method,
        ruta: &str,
        cuerpo: Option<Value>,
        clave: Option<&str>,
    ) -> (StatusCode, Value) {
        let (s, _, b) = self.crudo(token, metodo, ruta, cuerpo, clave).await;
        (s, serde_json::from_slice(&b).unwrap_or(Value::Null))
    }

    /// El cuerpo de un pedido de producción válido.
    fn cuerpo(&self) -> Value {
        json!({"marca_id": self.e.marca, "modo": "reels", "formato": "vertical", "orden": "Un reel de bienvenida",
               "duracion_ms": 30_000, "material_ids": [self.material]})
    }

    /// Procesa lo que haya en la cola hasta que le toque la producción `id` (la cola es de toda la base: las de otras pruebas
    /// van antes por orden de creación) y devuelve lo que pasó con ella.
    async fn procesar_a(&self, id: &str) -> ResultadoProcesar {
        for _ in 0..50 {
            let r = self.procesar().await;
            match r {
                ResultadoProcesar::SinTrabajo => break,
                ResultadoProcesar::Revision(x)
                | ResultadoProcesar::Fallida(x)
                | ResultadoProcesar::Esperando(x)
                | ResultadoProcesar::Perdida(x)
                    if x.to_string() == id =>
                {
                    return r;
                }
                _ => {}
            }
        }
        ResultadoProcesar::SinTrabajo
    }

    /// El trabajador con adaptadores reales y pasos simulados toma una producción de la cola.
    async fn procesar(&self) -> ResultadoProcesar {
        self.procesar_con(Simulados, Limites::default()).await
    }

    /// Lo mismo con otro transcriptor y otros topes (para probar un Whisper lento contra un arriendo corto).
    async fn procesar_con<T: Transcriptor>(&self, transcriptor: T, limites: Limites) -> ResultadoProcesar {
        let m = MaterialesPg::nuevo(self.pool.clone());
        let p = Procesador::nuevo(
            ColaProduccionesPg::nuevo(self.pool.clone()),
            m.clone(),
            m,
            PlanesPg::nuevo(self.pool.clone()),
            PerfilesPg::nuevo(self.pool.clone()),
            transcriptor,
            Simulados,
            Simulados,
            CarpetasDisco::nuevo(self.entrada.clone(), self.salida.clone()),
            EntornoStudios,
            limites,
        );
        p.procesar_siguiente().await.unwrap()
    }

    /// Cuántas filas de auditoría de Studios hay de esa acción para esa empresa (con la identidad de la empresa fijada).
    async fn auditorias(&self, accion: &str) -> i64 {
        let mut tx = plataforma::bd::transaccion_de(&self.pool, self.e.empresa_id())
            .await
            .unwrap();
        sqlx::query_scalar("SELECT count(*) FROM studios.auditoria WHERE empresa_id = $1 AND accion = $2")
            .bind(self.e.empresa_id().valor())
            .bind(accion)
            .fetch_one(&mut *tx)
            .await
            .unwrap()
    }
}

#[tokio::test]
async fn pedir_responde_202_y_repetir_la_clave_devuelve_la_misma_produccion() {
    // Aceptación: 041-R1
    // Aceptación: 041-R3
    // Aceptación: 041-R14
    let _s = SERIE.lock().await;
    let Some(m) = Mundo::nuevo().await else { return };
    let clave = format!("k-{}", Uuid::new_v4().simple());
    let (s1, a) = m
        .pedir(
            &m.e.marketing,
            Method::POST,
            &m.ruta("/producciones"),
            Some(m.cuerpo()),
            Some(&clave),
        )
        .await;
    let (s2, b) = m
        .pedir(
            &m.e.marketing,
            Method::POST,
            &m.ruta("/producciones"),
            Some(m.cuerpo()),
            Some(&clave),
        )
        .await;
    assert_eq!((s1, s2), (StatusCode::ACCEPTED, StatusCode::ACCEPTED), "{a} {b}");
    assert_eq!(a["id"], b["id"], "la misma clave es la misma producción");
    // La misma clave con otro cuerpo no devuelve el id de la primera: es un conflicto.
    let mut otro_cuerpo = m.cuerpo();
    otro_cuerpo["orden"] = json!("Una orden completamente distinta");
    let (s3, c) = m
        .pedir(
            &m.e.marketing,
            Method::POST,
            &m.ruta("/producciones"),
            Some(otro_cuerpo),
            Some(&clave),
        )
        .await;
    assert_eq!(
        (s3, c["error"]["codigo"].as_str()),
        (StatusCode::CONFLICT, Some("clave_reutilizada")),
        "{c}"
    );
    let (s, v) = m
        .pedir(
            &m.e.marketing,
            Method::GET,
            &m.ruta(&format!("/producciones/{}", a["id"].as_str().unwrap())),
            None,
            None,
        )
        .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(
        (v["estado"].as_str(), v["etapa"].as_str()),
        (Some("pendiente"), Some("transcribir"))
    );
    assert_eq!(
        m.auditorias("pedir_produccion").await,
        1,
        "un solo pedido, una sola auditoría"
    );
}

#[tokio::test]
async fn sin_permiso_o_de_otra_empresa_o_marca_no_se_pide_ni_se_ve() {
    // Aceptación: 041-R2
    // Seguridad: aislamiento entre empresas y permisos por rol
    let _s = SERIE.lock().await;
    let Some(m) = Mundo::nuevo().await else { return };
    let (s, _) = m
        .pedir(
            &m.e.atencion,
            Method::POST,
            &m.ruta("/producciones"),
            Some(m.cuerpo()),
            Some("k-sin-permiso"),
        )
        .await;
    assert_eq!(s, StatusCode::FORBIDDEN, "Atención al cliente no pide");
    let (s, a) = m
        .pedir(
            &m.e.marketing,
            Method::POST,
            &m.ruta("/producciones"),
            Some(m.cuerpo()),
            Some(&format!("k-{}", Uuid::new_v4().simple())),
        )
        .await;
    assert_eq!(s, StatusCode::ACCEPTED, "{a}");
    let id = a["id"].as_str().unwrap();
    // Otra empresa, con su propio administrador: ni la ve ni la toca (404).
    let otra = escenario(&m.app).await;
    let ruta_ajena = format!("/v1/empresas/{}/studios/producciones/{id}", m.e.empresa);
    let (s, _) = m.pedir(&otra.admin, Method::GET, &ruta_ajena, None, None).await;
    assert_eq!(
        s,
        StatusCode::NOT_FOUND,
        "la empresa ajena no existe para quien no es de ella"
    );
    let propia = format!("/v1/empresas/{}/studios/producciones/{id}", otra.empresa);
    let (s, _) = m.pedir(&otra.admin, Method::GET, &propia, None, None).await;
    assert_eq!(s, StatusCode::NOT_FOUND, "ni con su propia empresa en la ruta");
    let (s, _) = m
        .pedir(
            &otra.admin,
            Method::POST,
            &format!("{propia}/cancelar"),
            None,
            None,
        )
        .await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    // Una marca de otra empresa en el cuerpo tampoco existe.
    let mut cuerpo = m.cuerpo();
    cuerpo["marca_id"] = json!(otra.marca);
    let (s, _) = m
        .pedir(
            &m.e.admin,
            Method::POST,
            &m.ruta("/producciones"),
            Some(cuerpo),
            Some("k-marca-ajena"),
        )
        .await;
    assert_eq!(s, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn del_pedido_a_la_aprobacion_pasando_por_el_trabajador_y_la_descarga() {
    // Aceptación: 041-R10
    // Aceptación: 041-R14
    // Seguridad: el video solo se descarga con permiso y con las cabeceras seguras
    let _s = SERIE.lock().await;
    let Some(m) = Mundo::nuevo().await else { return };
    let (_, a) = m
        .pedir(
            &m.e.marketing,
            Method::POST,
            &m.ruta("/producciones"),
            Some(m.cuerpo()),
            Some(&format!("k-{}", Uuid::new_v4().simple())),
        )
        .await;
    let id = a["id"].as_str().unwrap().to_owned();
    let ver = || m.ruta(&format!("/producciones/{id}"));
    assert!(matches!(m.procesar_a(&id).await, ResultadoProcesar::Revision(_)));
    let (_, v) = m.pedir(&m.e.marketing, Method::GET, &ver(), None, None).await;
    assert_eq!(
        (v["estado"].as_str(), v["tiene_video"].as_bool()),
        (Some("revision"), Some(true)),
        "{v}"
    );
    let (s, cab, cuerpo) = m
        .crudo(
            &m.e.marketing,
            Method::GET,
            &m.ruta(&format!("/producciones/{id}/video")),
            None,
            None,
        )
        .await;
    assert_eq!(
        (s, cuerpo.as_slice()),
        (StatusCode::OK, b"mp4 de prueba".as_slice())
    );
    assert_eq!(cab["content-type"], "video/mp4");
    assert_eq!(cab["x-content-type-options"], "nosniff");
    let (s, _, _) = m
        .crudo(
            &m.e.atencion,
            Method::GET,
            &m.ruta(&format!("/producciones/{id}/video")),
            None,
            None,
        )
        .await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    // Marketing no aprueba; el Administrador sí, con la versión que leyó.
    let version = v["version"].as_i64().unwrap();
    let (s, _) = m
        .pedir(
            &m.e.marketing,
            Method::POST,
            &format!("{}/aprobar", ver()),
            Some(json!({"version": version})),
            None,
        )
        .await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    let (s, _) = m
        .pedir(
            &m.e.admin,
            Method::POST,
            &format!("{}/aprobar", ver()),
            Some(json!({"version": version + 5})),
            None,
        )
        .await;
    assert_eq!(s, StatusCode::CONFLICT, "versión vieja");
    let (s, r) = m
        .pedir(
            &m.e.admin,
            Method::POST,
            &format!("{}/aprobar", ver()),
            Some(json!({"version": version})),
            None,
        )
        .await;
    assert_eq!((s, r["estado"].as_str()), (StatusCode::OK, Some("lista")), "{r}");
    assert_eq!(m.auditorias("aprobar_produccion").await, 1);
    assert!(m.auditorias("enviar_a_revision").await >= 1);
}

#[tokio::test]
async fn devolver_la_pone_otra_vez_en_cola_y_cancelar_deja_auditoria() {
    // Aceptación: 041-R10
    // Aceptación: 041-R14
    let _s = SERIE.lock().await;
    let Some(m) = Mundo::nuevo().await else { return };
    let (_, a) = m
        .pedir(
            &m.e.marketing,
            Method::POST,
            &m.ruta("/producciones"),
            Some(m.cuerpo()),
            Some(&format!("k-{}", Uuid::new_v4().simple())),
        )
        .await;
    let id = a["id"].as_str().unwrap().to_owned();
    assert!(matches!(m.procesar_a(&id).await, ResultadoProcesar::Revision(_)));
    let ruta = m.ruta(&format!("/producciones/{id}"));
    let (_, v) = m.pedir(&m.e.admin, Method::GET, &ruta, None, None).await;
    let (s, r) = m
        .pedir(
            &m.e.admin,
            Method::POST,
            &format!("{ruta}/devolver"),
            Some(json!({"version": v["version"], "nota": "más corto"})),
            None,
        )
        .await;
    assert_eq!(
        (s, r["estado"].as_str()),
        (StatusCode::OK, Some("pendiente")),
        "{r}"
    );
    assert!(
        matches!(m.procesar_a(&id).await, ResultadoProcesar::Revision(_)),
        "vuelve a la cola y se vuelve a producir"
    );
    let (s, r) = m
        .pedir(
            &m.e.marketing,
            Method::POST,
            &format!("{ruta}/cancelar"),
            None,
            None,
        )
        .await;
    assert_eq!(
        (s, r["estado"].as_str()),
        (StatusCode::OK, Some("cancelada")),
        "{r}"
    );
    assert_eq!(
        (
            m.auditorias("devolver_produccion").await,
            m.auditorias("cancelar_produccion").await
        ),
        (1, 1)
    );
}

#[tokio::test]
async fn un_permiso_de_uso_que_vence_despues_de_pedir_detiene_el_trabajo() {
    // Aceptación: 041-R5
    // Seguridad: el permiso se vuelve a comprobar en el trabajador, contra la base
    let _s = SERIE.lock().await;
    let Some(m) = Mundo::nuevo().await else { return };
    let (_, a) = m
        .pedir(
            &m.e.marketing,
            Method::POST,
            &m.ruta("/producciones"),
            Some(m.cuerpo()),
            Some(&format!("k-{}", Uuid::new_v4().simple())),
        )
        .await;
    let id = a["id"].as_str().unwrap().to_owned();
    // El dueño de las tablas (no la app) retira el permiso, como lo haría un proceso administrativo.
    let dueno =
        plataforma::bd::conectar_para_migrar(&std::env::var("TEST_DATABASE_URL_MIGRACIONES").unwrap())
            .await
            .unwrap();
    let mut tx = plataforma::bd::transaccion_de(&dueno, m.e.empresa_id())
        .await
        .unwrap();
    sqlx::query("UPDATE studios.materiales SET con_permiso_uso = false WHERE id = $1")
        .bind(m.material)
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert!(matches!(m.procesar_a(&id).await, ResultadoProcesar::Fallida(_)));
    let (_, v) = m
        .pedir(
            &m.e.marketing,
            Method::GET,
            &m.ruta(&format!("/producciones/{id}")),
            None,
            None,
        )
        .await;
    assert_eq!(v["estado"], "fallida");
    assert!(
        v["motivo_fallo"].as_str().unwrap().contains("permiso de uso"),
        "{v}"
    );
}

#[tokio::test]
async fn el_material_se_registra_por_ruta_relativa_y_una_ruta_que_sale_se_rechaza() {
    // Aceptación: 041-R4
    // Seguridad: una ruta absoluta, con `..` o un enlace simbólico hacia fuera no entra
    let _s = SERIE.lock().await;
    let Some(m) = Mundo::nuevo().await else { return };
    let secreto = m.entrada.parent().unwrap().join("secreto.mp4");
    std::fs::write(&secreto, b"no debe entrar").unwrap();
    std::os::unix::fs::symlink(&secreto, m.entrada.join(&m.e.empresa).join("enlace.mp4")).unwrap();
    for mala in ["/etc/passwd", "../secreto.mp4", "enlace.mp4", "no-existe.mp4"] {
        let cuerpo = json!({"marca_id": m.e.marca, "ruta": mala, "con_permiso_uso": true});
        let (s, r) = m
            .pedir(
                &m.e.marketing,
                Method::POST,
                &m.ruta("/materiales"),
                Some(cuerpo),
                None,
            )
            .await;
        assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{mala}: {r}");
    }
}

#[tokio::test]
async fn el_archivo_de_otra_empresa_no_se_registra_y_se_responde_igual_que_si_no_existiera() {
    // Aceptación: 041-R4
    // Seguridad: aislamiento entre empresas en la carpeta de entrada; la respuesta no revela si el archivo existe
    let _s = SERIE.lock().await;
    let Some(m) = Mundo::nuevo().await else { return };
    let otra = escenario(&m.app).await;
    let ruta = format!("/v1/empresas/{}/studios/materiales", otra.empresa);
    // `curso.mp4` existe solo en la carpeta de la primera empresa.
    let existente = json!({"marca_id": otra.marca, "ruta": "curso.mp4", "con_permiso_uso": true});
    let inexistente = json!({"marca_id": otra.marca, "ruta": "no-existe.mp4", "con_permiso_uso": true});
    let (s1, a) = m
        .pedir(&otra.admin, Method::POST, &ruta, Some(existente), None)
        .await;
    let (s2, b) = m
        .pedir(&otra.admin, Method::POST, &ruta, Some(inexistente), None)
        .await;
    assert_eq!(
        (s1, s2),
        (StatusCode::UNPROCESSABLE_ENTITY, StatusCode::UNPROCESSABLE_ENTITY),
        "{a} {b}"
    );
    assert_eq!(
        a["error"], b["error"],
        "el mismo error: no se sabe si el archivo existe en otra empresa"
    );
}

/// Whisper lento: cada material tarda 1,5 s, más que la mitad de un arriendo de 2 s.
#[derive(Clone, Copy)]
struct Lento;

impl Transcriptor for Lento {
    async fn transcribir(&self, _: &Path) -> Result<Vec<Palabra>, ErrorPaso> {
        tokio::time::sleep(Duration::from_millis(1500)).await;
        Ok(vec![Palabra {
            texto: "hola".into(),
            inicio_ms: 0,
            fin_ms: 400,
        }])
    }
}

#[tokio::test]
async fn si_transcribir_dos_materiales_dura_mas_que_el_arriendo_otro_trabajador_no_la_toma() {
    // Aceptación: 041-R11
    // Seguridad: dos trabajadores no procesan lo mismo, aunque el paso lento dure más que el arriendo original
    let _s = SERIE.lock().await;
    let Some(m) = Mundo::nuevo().await else { return };
    // Un segundo material de la misma marca, con su archivo en la carpeta de la empresa.
    std::fs::write(m.entrada.join(&m.e.empresa).join("curso2.mp4"), b"otro video").unwrap();
    let segundo = Uuid::now_v7();
    let material = Material::nuevo(DatosMaterial {
        id: segundo,
        empresa: m.e.empresa_id(),
        marca: m.e.marca_id(),
        ruta: RutaRelativa::nueva("curso2.mp4").unwrap(),
        huella: Uuid::new_v4().simple().to_string() + &Uuid::new_v4().simple().to_string(),
        duracion_ms: 60_000,
        con_permiso_uso: true,
        permiso_vence_en: None,
        registrado_por: m.e.marketing_id.parse().unwrap(),
    })
    .unwrap();
    let auditoria = DatosAuditoria {
        actor: ActorAuditoria::Sistema,
        usuario: None,
        accion: "registrar_material",
    };
    MaterialesPg::nuevo(m.pool.clone())
        .registrar(&material, &auditoria)
        .await
        .unwrap();
    // La cola es de toda la base: se vacía de lo que dejaron otras pruebas para que el reloj de esta sea el de su producción.
    while !matches!(m.procesar().await, ResultadoProcesar::SinTrabajo) {}
    let mut cuerpo = m.cuerpo();
    cuerpo["material_ids"] = json!([m.material, segundo]);
    let (_, a) = m
        .pedir(
            &m.e.marketing,
            Method::POST,
            &m.ruta("/producciones"),
            Some(cuerpo),
            Some(&format!("k-{}", Uuid::new_v4().simple())),
        )
        .await;
    let id = a["id"].as_str().unwrap().to_owned();
    let limites = Limites {
        arriendo: Duration::from_secs(2),
        ..Limites::default()
    };
    let (primero, otro) = tokio::join!(m.procesar_con(Lento, limites), async {
        // A mitad de la segunda transcripción el arriendo original (2 s) ya venció; el renovado, no.
        tokio::time::sleep(Duration::from_millis(2500)).await;
        m.procesar_con(Simulados, limites).await
    });
    assert!(
        matches!(primero, ResultadoProcesar::Revision(x) if x.to_string() == id),
        "{primero:?}"
    );
    assert!(
        !matches!(otro, ResultadoProcesar::Revision(x) | ResultadoProcesar::Fallida(x) | ResultadoProcesar::Perdida(x) if x.to_string() == id),
        "el segundo trabajador no tomó la producción: {otro:?}"
    );
}

#[tokio::test]
async fn desde_otra_empresa_ni_la_ruta_con_el_id_de_la_primera_ni_un_enlace_a_su_carpeta_registran_el_archivo()
 {
    // Aceptación: 041-R4
    // Seguridad: el ataque probable entre empresas; con una carpeta de entrada común las dos rutas darían 201
    let _s = SERIE.lock().await;
    let Some(m) = Mundo::nuevo().await else { return };
    let otra = escenario(&m.app).await;
    // La empresa B tiene su carpeta y su archivo; dentro de la carpeta de A hay un enlace simbólico hacia la de B.
    std::fs::create_dir_all(m.entrada.join(&otra.empresa)).unwrap();
    std::fs::write(m.entrada.join(&otra.empresa).join("propio.mp4"), b"video de B").unwrap();
    std::os::unix::fs::symlink(
        m.entrada.join(&otra.empresa),
        m.entrada.join(&m.e.empresa).join("hacia-b"),
    )
    .unwrap();
    // 1. B pide «<uuid de A>/curso.mp4» (el archivo existe en la carpeta de A).
    let ruta_b = format!("/v1/empresas/{}/studios/materiales", otra.empresa);
    let ataque = json!({"marca_id": otra.marca, "ruta": format!("{}/curso.mp4", m.e.empresa), "con_permiso_uso": true});
    let (s1, a) = m
        .pedir(&otra.admin, Method::POST, &ruta_b, Some(ataque), None)
        .await;
    assert_eq!(s1, StatusCode::UNPROCESSABLE_ENTITY, "{a}");
    // 2. A pide el archivo de B por el enlace simbólico de su propia carpeta.
    let por_enlace = json!({"marca_id": m.e.marca, "ruta": "hacia-b/propio.mp4", "con_permiso_uso": true});
    let (s2, b) = m
        .pedir(
            &m.e.marketing,
            Method::POST,
            &m.ruta("/materiales"),
            Some(por_enlace),
            None,
        )
        .await;
    assert_eq!(s2, StatusCode::UNPROCESSABLE_ENTITY, "{b}");
    assert_eq!(a["error"]["campo"], b["error"]["campo"]);
}
