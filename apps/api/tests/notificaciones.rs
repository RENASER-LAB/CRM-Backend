//! La cola de notificaciones contra PostgreSQL 18 de prueba: encolar sin duplicar, tomar con arriendo y `SKIP LOCKED`,
//! reintentos con tope, resultados tardíos, seguridad por fila y privilegios (spec 010: 010-R1, R2, R3, R5, R6 y R12).
//!
//! Necesita `TEST_DATABASE_URL` y `TEST_DATABASE_URL_MIGRACIONES`; sin ellas se salta, salvo con `EXIGIR_BD=1`. La cola es
//! de todas las empresas y un trabajador toma lo que haya pendiente, así que estas pruebas corren una a la vez (un cerrojo)
//! y cada una deja primero en `fallido` lo pendiente de antes.
#![allow(clippy::unwrap_used)]

mod comun;

use axum::http::{Method, StatusCode};
use kernel::EmpresaId;
use notificaciones_api::Encolado;
use notificaciones_application::ports::outbound::{ColaDeEnvios, EnviarCorreo, GuardarEnvio};
use notificaciones_application::{ConfigCola, ProcesarCola, ServicioCola};
use notificaciones_domain::{
    DatosEnvio, Envio, FalloEnvio, MOTIVO_SIN_INTENTOS, Motivo, NuevoEnvio, PoliticaReintentos,
};
use notificaciones_outbound::{EnviosPg, MOTIVO_DATO_ROTO};
use plataforma::bd::transaccion_de;
use serde_json::json;
use sqlx::{PgPool, Row};
use std::collections::HashSet;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::{Mutex as MutexAsync, MutexGuard};
use uuid::Uuid;

static CERROJO: MutexAsync<()> = MutexAsync::const_new(());

/// Un pool de la base de prueba con el cerrojo de la cola tomado y lo pendiente de antes dado por fallido.
async fn aislar() -> Option<(PgPool, MutexGuard<'static, ()>)> {
    let pool = comun::pool_migrado().await?;
    let cerrojo = CERROJO.lock().await;
    let mut tx = como_trabajador(&pool).await;
    sqlx::query(
        "UPDATE notificaciones.envios SET estado = 'fallido', ultimo_error = 'limpieza de prueba' WHERE estado = 'pendiente'",
    )
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    Some((pool, cerrojo))
}

/// Una transacción con el ajuste del trabajador, como la que abre `EnviosPg`.
async fn como_trabajador(pool: &PgPool) -> sqlx::Transaction<'static, sqlx::Postgres> {
    let mut tx = pool.begin().await.unwrap();
    sqlx::query("SELECT set_config('app.trabajador', 'notificaciones', true)")
        .execute(&mut *tx)
        .await
        .unwrap();
    tx
}

/// Crea una empresa directamente (crm_app puede insertar) y devuelve su id.
async fn empresa(pool: &PgPool) -> EmpresaId {
    let id: Uuid =
        sqlx::query_scalar("INSERT INTO empresas.empresas (nombre, slug) VALUES ('Prueba', $1) RETURNING id")
            .bind(comun::slug())
            .fetch_one(pool)
            .await
            .unwrap();
    EmpresaId::desde(id)
}

fn clave(sufijo: &str) -> String {
    format!("prueba:{}:{sufijo}", Uuid::new_v4().simple())
}

fn nuevo(clave: &str) -> NuevoEnvio {
    NuevoEnvio::validar(&DatosEnvio {
        clave,
        correo: "Rosa@Renaser.pe",
        nombre: "Rosa Quispe",
        asunto: "Hola",
        cuerpo: "Texto del correo",
    })
    .unwrap()
}

/// Lo que importa de una fila: estado, intentos, último error y si tiene fecha de envío.
async fn fila(pool: &PgPool, clave: &str) -> (String, i32, Option<String>, bool) {
    let mut tx = como_trabajador(pool).await;
    let f = sqlx::query(
        "SELECT estado, intentos, ultimo_error, enviado_en IS NOT NULL AS enviado FROM notificaciones.envios WHERE clave = $1",
    )
    .bind(clave)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    (
        f.get("estado"),
        f.get("intentos"),
        f.get("ultimo_error"),
        f.get("enviado"),
    )
}

fn politica(tope: u32) -> PoliticaReintentos {
    PoliticaReintentos::nueva(tope, Duration::ZERO, Duration::ZERO)
}

/// Un servidor de correo de mentira que anota cada envío que le piden y responde con `respuesta`.
#[derive(Clone)]
struct Anotador {
    vistos: Arc<Mutex<Vec<Uuid>>>,
    respuesta: Arc<dyn Fn() -> Result<(), FalloEnvio> + Send + Sync>,
}

impl Anotador {
    fn que_acepta() -> Self {
        Self::que_responde(|| Ok(()))
    }
    fn que_responde(f: impl Fn() -> Result<(), FalloEnvio> + Send + Sync + 'static) -> Self {
        Self {
            vistos: Arc::default(),
            respuesta: Arc::new(f),
        }
    }
    fn vistos(&self) -> Vec<Uuid> {
        self.vistos.lock().unwrap().clone()
    }
}

impl EnviarCorreo for Anotador {
    async fn enviar(&self, envio: &Envio) -> Result<(), FalloEnvio> {
        self.vistos.lock().unwrap().push(envio.id().valor());
        // Un respiro para que el otro trabajador alcance a tomar su lote mientras este "manda".
        tokio::time::sleep(Duration::from_millis(3)).await;
        (self.respuesta)()
    }
}

// Aceptación: 010-R1, 010-R2
#[tokio::test]
async fn encolar_guarda_un_pendiente_y_repetir_la_clave_no_duplica() {
    let Some((pool, _c)) = aislar().await else { return };
    let (cola, e, k) = (EnviosPg::nuevo(pool.clone()), empresa(&pool).await, clave("uno"));
    assert_eq!(cola.encolar(e, &nuevo(&k)).await.unwrap(), Encolado::Nuevo);
    assert_eq!(cola.encolar(e, &nuevo(&k)).await.unwrap(), Encolado::YaEstaba);
    assert_eq!(fila(&pool, &k).await, ("pendiente".into(), 0, None, false));
    let n: i64 = sqlx::query_scalar("SELECT count(*) FROM notificaciones.envios WHERE clave = $1")
        .bind(&k)
        .fetch_one(&mut *como_trabajador(&pool).await)
        .await
        .unwrap();
    assert_eq!(n, 1);
}

// Aceptación: 010-R2
#[tokio::test]
async fn encolar_la_misma_clave_veinte_veces_a_la_vez_deja_una_sola_fila() {
    let Some((pool, _c)) = aislar().await else { return };
    let (e, k) = (empresa(&pool).await, clave("carrera"));
    let tareas: Vec<_> = (0..20)
        .map(|_| {
            let (cola, k) = (EnviosPg::nuevo(pool.clone()), k.clone());
            tokio::spawn(async move { cola.encolar(e, &nuevo(&k)).await.unwrap() })
        })
        .collect();
    let mut nuevos = 0;
    for t in tareas {
        nuevos += usize::from(t.await.unwrap() == Encolado::Nuevo);
    }
    assert_eq!(
        nuevos, 1,
        "solo un pedido deja el envío; los demás ven que ya estaba"
    );
}

// Aceptación: 010-R4
#[tokio::test]
async fn tomar_arrienda_el_envio_y_registrar_el_resultado_lo_deja_enviado() {
    let Some((pool, _c)) = aislar().await else { return };
    let (cola, e, k) = (
        EnviosPg::nuevo(pool.clone()),
        empresa(&pool).await,
        clave("arriendo"),
    );
    cola.encolar(e, &nuevo(&k)).await.unwrap();
    let p = politica(3);
    let mut lote = cola.tomar_lote(10, Duration::from_secs(60), &p).await.unwrap();
    assert_eq!(lote.len(), 1);
    let envio = lote.remove(0);
    assert_eq!((envio.intentos(), envio.empresa()), (1, e));
    assert_eq!(envio.contenido().correo().como_texto(), "rosa@renaser.pe");
    assert_eq!(fila(&pool, &k).await.1, 1);
    // Arrendado: otro trabajador no lo ve mientras dure el arriendo.
    assert!(
        cola.tomar_lote(10, Duration::from_secs(60), &p)
            .await
            .unwrap()
            .is_empty()
    );
    assert!(cola.registrar(&envio, &envio.decidir(Ok(()), &p)).await.unwrap());
    assert_eq!(fila(&pool, &k).await, ("enviado".into(), 1, None, true));
    // Registrar dos veces no hace nada la segunda.
    assert!(!cola.registrar(&envio, &envio.decidir(Ok(()), &p)).await.unwrap());
    assert!(
        cola.tomar_lote(10, Duration::from_secs(60), &p)
            .await
            .unwrap()
            .is_empty()
    );
}

// Aceptación: 010-R6
#[tokio::test]
async fn un_resultado_tardio_no_pisa_a_quien_retomo_el_envio() {
    let Some((pool, _c)) = aislar().await else { return };
    let (cola, e, k) = (
        EnviosPg::nuevo(pool.clone()),
        empresa(&pool).await,
        clave("tardio"),
    );
    cola.encolar(e, &nuevo(&k)).await.unwrap();
    let p = politica(5);
    let arriendo = Duration::from_millis(150);
    let primero = cola.tomar_lote(1, arriendo, &p).await.unwrap().remove(0);
    tokio::time::sleep(Duration::from_millis(400)).await; // el primer trabajador "se cayó": el arriendo venció
    let segundo = cola.tomar_lote(1, arriendo, &p).await.unwrap().remove(0);
    assert_eq!((primero.intentos(), segundo.intentos()), (1, 2));
    assert!(
        !cola
            .registrar(&primero, &primero.decidir(Ok(()), &p))
            .await
            .unwrap()
    );
    assert_eq!(fila(&pool, &k).await.0, "pendiente");
    assert!(
        cola.registrar(&segundo, &segundo.decidir(Ok(()), &p))
            .await
            .unwrap()
    );
    assert_eq!(fila(&pool, &k).await.0, "enviado");
}

// Aceptación: 010-R5
#[tokio::test]
async fn un_fallo_pasajero_reintenta_hasta_el_tope_y_despues_queda_fallido_sin_mandar_mas() {
    let Some((pool, _c)) = aislar().await else { return };
    let (cola, e, k) = (EnviosPg::nuevo(pool.clone()), empresa(&pool).await, clave("tope"));
    cola.encolar(e, &nuevo(&k)).await.unwrap();
    let correo = Anotador::que_responde(|| Err(FalloEnvio::Transitorio(Motivo::nuevo("smtp 451"))));
    let config = ConfigCola::nueva(10, Duration::from_secs(60), Duration::from_secs(1), politica(3)).unwrap();
    let servicio = ServicioCola::nuevo(cola.clone(), correo.clone(), config);
    let siempre = || true;
    let r1 = servicio.procesar_lote(&siempre).await.unwrap();
    assert_eq!((r1.tomados, r1.reintentos), (1, 1));
    assert_eq!(
        fila(&pool, &k).await,
        ("pendiente".into(), 1, Some("smtp 451".into()), false)
    );
    servicio.procesar_lote(&siempre).await.unwrap();
    let r3 = servicio.procesar_lote(&siempre).await.unwrap();
    assert_eq!(r3.fallidos, 1);
    assert_eq!(
        fila(&pool, &k).await,
        (
            "fallido".into(),
            3,
            Some("se agotaron los intentos: smtp 451".into()),
            false
        )
    );
    assert_eq!(servicio.procesar_lote(&siempre).await.unwrap().tomados, 0);
    assert_eq!(correo.vistos().len(), 3, "no se manda más allá del tope");
}

// Aceptación: 010-R5
#[tokio::test]
async fn un_fallo_permanente_queda_fallido_de_una_vez() {
    let Some((pool, _c)) = aislar().await else { return };
    let (cola, e, k) = (
        EnviosPg::nuevo(pool.clone()),
        empresa(&pool).await,
        clave("permanente"),
    );
    cola.encolar(e, &nuevo(&k)).await.unwrap();
    let correo = Anotador::que_responde(|| Err(FalloEnvio::Permanente(Motivo::nuevo("smtp 550"))));
    let config = ConfigCola::nueva(10, Duration::from_secs(60), Duration::from_secs(1), politica(5)).unwrap();
    ServicioCola::nuevo(cola, correo, config)
        .procesar_lote(&|| true)
        .await
        .unwrap();
    assert_eq!(
        fila(&pool, &k).await,
        ("fallido".into(), 1, Some("smtp 550".into()), false)
    );
}

// Aceptación: 010-R5
#[tokio::test]
async fn un_envio_tomado_tantas_veces_que_no_le_quedan_intentos_pasa_a_fallido_y_no_se_manda() {
    let Some((pool, _c)) = aislar().await else { return };
    let (cola, e, k) = (
        EnviosPg::nuevo(pool.clone()),
        empresa(&pool).await,
        clave("agotado"),
    );
    cola.encolar(e, &nuevo(&k)).await.unwrap();
    // El servicio se cayó en cada intento: tres intentos gastados y ninguno registrado.
    let mut tx = como_trabajador(&pool).await;
    sqlx::query("UPDATE notificaciones.envios SET intentos = 3 WHERE clave = $1")
        .bind(&k)
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let lote = cola
        .tomar_lote(10, Duration::from_secs(60), &politica(3))
        .await
        .unwrap();
    assert!(lote.is_empty());
    assert_eq!(
        fila(&pool, &k).await,
        ("fallido".into(), 3, Some(MOTIVO_SIN_INTENTOS.into()), false)
    );
}

#[tokio::test]
async fn soltar_devuelve_el_envio_sin_gastar_el_intento() {
    let Some((pool, _c)) = aislar().await else { return };
    let (cola, e, k) = (
        EnviosPg::nuevo(pool.clone()),
        empresa(&pool).await,
        clave("soltar"),
    );
    cola.encolar(e, &nuevo(&k)).await.unwrap();
    let p = politica(3);
    let envio = cola
        .tomar_lote(1, Duration::from_secs(60), &p)
        .await
        .unwrap()
        .remove(0);
    assert!(cola.soltar(&envio).await.unwrap());
    assert_eq!(fila(&pool, &k).await, ("pendiente".into(), 0, None, false));
    let retomado = cola
        .tomar_lote(1, Duration::from_secs(60), &p)
        .await
        .unwrap()
        .remove(0);
    assert_eq!(
        retomado.intentos(),
        1,
        "el intento devuelto se vuelve a contar al retomarlo"
    );
    assert!(
        cola.registrar(&retomado, &retomado.decidir(Ok(()), &p))
            .await
            .unwrap()
    );
    assert!(
        !cola.soltar(&retomado).await.unwrap(),
        "un envío ya enviado no se devuelve a la cola"
    );
}

// Aceptación: 010-R6
#[tokio::test]
async fn tomar_salta_lo_que_otro_trabajador_tiene_bloqueado_sin_esperarlo() {
    let Some((pool, _c)) = aislar().await else { return };
    let (cola, e) = (EnviosPg::nuevo(pool.clone()), empresa(&pool).await);
    let (k1, k2) = (clave("bloqueado"), clave("libre"));
    cola.encolar(e, &nuevo(&k1)).await.unwrap();
    cola.encolar(e, &nuevo(&k2)).await.unwrap();
    // Otro trabajador tiene el primero bloqueado a mitad de su transacción.
    let mut otro = como_trabajador(&pool).await;
    sqlx::query("SELECT id FROM notificaciones.envios WHERE clave = $1 FOR UPDATE")
        .bind(&k1)
        .fetch_one(&mut *otro)
        .await
        .unwrap();
    let lote = tokio::time::timeout(
        Duration::from_secs(3),
        cola.tomar_lote(10, Duration::from_secs(60), &politica(3)),
    )
    .await
    .expect("tomar no debe esperar a una fila bloqueada")
    .unwrap();
    assert_eq!(lote.len(), 1);
    assert_eq!(lote[0].contenido().clave().como_texto(), k2);
    otro.rollback().await.unwrap();
}

// Aceptación: 010-R6
#[tokio::test]
async fn dos_trabajadores_a_la_vez_mandan_cada_envio_una_sola_vez() {
    let Some((pool, _c)) = aislar().await else { return };
    let (cola, e) = (EnviosPg::nuevo(pool.clone()), empresa(&pool).await);
    let claves: Vec<String> = (0..40).map(|i| clave(&format!("par-{i}"))).collect();
    for k in &claves {
        cola.encolar(e, &nuevo(k)).await.unwrap();
    }
    let correo = Anotador::que_acepta();
    let config = ConfigCola::nueva(5, Duration::from_secs(60), Duration::from_secs(1), politica(3)).unwrap();
    let trabajador = |correo: Anotador| {
        let servicio = ServicioCola::nuevo(EnviosPg::nuevo(pool.clone()), correo, config);
        async move { while servicio.procesar_lote(&|| true).await.unwrap().tomados > 0 {} }
    };
    tokio::join!(trabajador(correo.clone()), trabajador(correo.clone()));
    let vistos = correo.vistos();
    assert_eq!(
        vistos.len(),
        40,
        "se mandaron {} correos para 40 envíos",
        vistos.len()
    );
    assert_eq!(
        vistos.iter().collect::<HashSet<_>>().len(),
        40,
        "ningún envío se mandó dos veces"
    );
    for k in &claves {
        assert_eq!(fila(&pool, k).await.0, "enviado");
    }
}

// Aceptación: 010-R12
#[tokio::test]
async fn cada_empresa_ve_solo_sus_envios_y_sin_ajuste_no_se_ve_nada() {
    let Some((pool, _c)) = aislar().await else { return };
    let cola = EnviosPg::nuevo(pool.clone());
    let (a, b) = (empresa(&pool).await, empresa(&pool).await);
    let (ka, kb) = (clave("a"), clave("b"));
    cola.encolar(a, &nuevo(&ka)).await.unwrap();
    cola.encolar(b, &nuevo(&kb)).await.unwrap();
    let mut de_a = transaccion_de(&pool, a).await.unwrap();
    assert_eq!(ver(&mut de_a, &ka, &kb).await.unwrap(), vec![ka.clone()]);
    // Estando fijada la empresa A, no se puede encolar a nombre de B (la política se lo impide).
    let ajeno = sqlx::query(
        "INSERT INTO notificaciones.envios (empresa_id, clave, destinatario_correo, destinatario_nombre, asunto, cuerpo)
         VALUES ($1, $2, 'x@y.pe', 'X', 'a', 'b')",
    )
    .bind(b.valor())
    .bind(clave("ajeno"))
    .execute(&mut *de_a)
    .await;
    assert_eq!(codigo(ajeno), Some("42501".into()));
    drop(de_a);
    let mut sin_ajuste = pool.begin().await.unwrap();
    assert!(
        ver(&mut sin_ajuste, &ka, &kb).await.unwrap().is_empty(),
        "sin empresa ni trabajador no se ve nada"
    );
    let mut trabajador = como_trabajador(&pool).await;
    assert_eq!(
        ver(&mut trabajador, &ka, &kb).await.unwrap().len(),
        2,
        "el trabajador ve todas las empresas"
    );
}

// Aceptación: 010-R12
#[tokio::test]
async fn la_app_no_borra_no_cambia_el_texto_y_el_trabajador_no_inserta() {
    let Some((pool, _c)) = aislar().await else { return };
    let (cola, e, k) = (
        EnviosPg::nuevo(pool.clone()),
        empresa(&pool).await,
        clave("privilegios"),
    );
    cola.encolar(e, &nuevo(&k)).await.unwrap();
    let mut tx = como_trabajador(&pool).await;
    let borrar = sqlx::query("DELETE FROM notificaciones.envios WHERE clave = $1")
        .bind(&k)
        .execute(&mut *tx)
        .await;
    assert_eq!(
        codigo(borrar),
        Some("42501".into()),
        "crm_app no puede borrar envíos"
    );
    drop(tx);
    let mut tx = como_trabajador(&pool).await;
    let cambiar =
        sqlx::query("UPDATE notificaciones.envios SET destinatario_correo = 'otro@y.pe' WHERE clave = $1")
            .bind(&k)
            .execute(&mut *tx)
            .await;
    assert_eq!(
        codigo(cambiar),
        Some("42501".into()),
        "crm_app no puede cambiar el destinatario"
    );
    drop(tx);
    let mut tx = como_trabajador(&pool).await;
    let insertar = sqlx::query(
        "INSERT INTO notificaciones.envios (empresa_id, clave, destinatario_correo, destinatario_nombre, asunto, cuerpo)
         VALUES ($1, $2, 'x@y.pe', 'X', 'a', 'b')",
    )
    .bind(e.valor())
    .bind(clave("trabajador"))
    .execute(&mut *tx)
    .await;
    assert_eq!(
        codigo(insertar),
        Some("42501".into()),
        "la política del trabajador no deja insertar"
    );
    let apagar = sqlx::query("ALTER TABLE notificaciones.envios DISABLE ROW LEVEL SECURITY")
        .execute(&pool)
        .await;
    assert_eq!(
        codigo(apagar),
        Some("42501".into()),
        "crm_app no puede apagar la seguridad por fila"
    );
}

/// Las claves de `a` y `b` que ve la transacción, ordenadas.
async fn ver(
    tx: &mut sqlx::Transaction<'static, sqlx::Postgres>,
    a: &str,
    b: &str,
) -> Result<Vec<String>, sqlx::Error> {
    sqlx::query_scalar("SELECT clave FROM notificaciones.envios WHERE clave IN ($1, $2) ORDER BY clave")
        .bind(a)
        .bind(b)
        .fetch_all(&mut **tx)
        .await
}

/// El código SQLSTATE de un error de la base; 42501 es «permiso denegado».
fn codigo(r: Result<sqlx::postgres::PgQueryResult, sqlx::Error>) -> Option<String> {
    match r {
        Err(sqlx::Error::Database(d)) => d.code().map(|c| c.into_owned()),
        _ => None,
    }
}

/// Los envíos de una empresa como filas (clave, correo, nombre, asunto, cuerpo), vistos como trabajador.
async fn envios_de(pool: &PgPool, empresa: &str) -> Vec<(String, String, String, String, String)> {
    let mut tx = como_trabajador(pool).await;
    sqlx::query(
        "SELECT clave, destinatario_correo, destinatario_nombre, asunto, cuerpo FROM notificaciones.envios
         WHERE empresa_id = $1 ORDER BY creado_en, id",
    )
    .bind(Uuid::parse_str(empresa).unwrap())
    .fetch_all(&mut *tx)
    .await
    .unwrap()
    .iter()
    .map(|f| (f.get(0), f.get(1), f.get(2), f.get(3), f.get(4)))
    .collect()
}

// Aceptación: 010-R13
#[tokio::test]
async fn agregar_a_una_persona_encola_su_aviso_una_sola_vez_por_empresa() {
    let Some((pool, _c)) = aislar().await else { return };
    let app = crm_api::aplicacion(pool.clone(), Duration::from_secs(10), comun::keycloak().await).unwrap();
    let (e1, e2) = (comun::crear_empresa(&app).await, comun::crear_empresa(&app).await);
    let (id1, id2) = (e1["id"].as_str().unwrap(), e2["id"].as_str().unwrap());
    let correo = comun::correo("rosa");

    let usuario = comun::agregar(&app, id1, &correo, "Marketing").await;
    let filas = envios_de(&pool, id1).await;
    assert_eq!(filas.len(), 1);
    let (clave, para, nombre, asunto, cuerpo) = &filas[0];
    assert_eq!(clave, &format!("persona-agregada:{id1}:{usuario}"));
    assert_eq!((para, nombre.as_str()), (&correo, "Persona"));
    assert!(asunto.contains("Renaser"), "{asunto}");
    assert!(
        cuerpo.contains("Marketing") && cuerpo.contains("Hola Persona"),
        "{cuerpo}"
    );

    // Agregarla otra vez es 409 y no deja un segundo aviso.
    let cuerpo_post =
        json!({"correo": correo, "nombre": "Persona", "rol_id": comun::rol(&app, id1, "Marketing").await});
    let (s, _, _) = comun::pedir(
        &app,
        Method::POST,
        &format!("/v1/empresas/{id1}/usuarios"),
        Some(cuerpo_post),
    )
    .await;
    assert_eq!(s, StatusCode::CONFLICT);
    assert_eq!(envios_de(&pool, id1).await.len(), 1);

    // Una agregada con un rol que no existe falla y tampoco avisa.
    let sin_rol = json!({"correo": comun::correo("luis"), "nombre": "Luis", "rol_id": Uuid::new_v4()});
    let (s, _, _) = comun::pedir(
        &app,
        Method::POST,
        &format!("/v1/empresas/{id1}/usuarios"),
        Some(sin_rol),
    )
    .await;
    assert_ne!(s, StatusCode::CREATED);
    assert_eq!(envios_de(&pool, id1).await.len(), 1);

    // La misma persona en otra empresa es otro hecho: otro aviso, con su propia clave, en su propia empresa.
    comun::agregar(&app, id2, &correo, "Gerencia").await;
    assert_eq!(envios_de(&pool, id2).await.len(), 1);
    assert_eq!(
        envios_de(&pool, id1).await.len(),
        1,
        "cada empresa ve solo lo suyo"
    );
}

// Aceptación: 010-R13
#[tokio::test]
async fn quien_no_puede_agregar_personas_no_dispara_ningun_aviso() {
    let Some((pool, _c)) = aislar().await else { return };
    let app = crm_api::aplicacion(pool.clone(), Duration::from_secs(10), comun::keycloak().await).unwrap();
    let e = comun::crear_empresa(&app).await;
    let id = e["id"].as_str().unwrap();
    let rol = comun::rol(&app, id, "Gerencia").await;
    let juan = comun::correo("juan");
    comun::agregar(&app, id, &juan, "Gerencia").await;
    let antes = envios_de(&pool, id).await.len();
    // Juan (Gerencia) solo ve: agregar a alguien es 403 y no encola nada.
    let cuerpo = json!({"correo": comun::correo("eva"), "nombre": "Eva Ríos", "rol_id": rol});
    let token = format!("persona:{juan}");
    let (s, _, _) = comun::pedir_como(
        &app,
        Some(&token),
        Method::POST,
        &format!("/v1/empresas/{id}/usuarios"),
        Some(cuerpo),
    )
    .await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    assert_eq!(envios_de(&pool, id).await.len(), antes);
}

#[tokio::test]
async fn una_fila_con_un_dato_roto_se_marca_fallida_y_no_tumba_el_lote() {
    let Some((pool, _c)) = aislar().await else { return };
    let (cola, e) = (EnviosPg::nuevo(pool.clone()), empresa(&pool).await);
    let (buena1, rota, buena2) = (clave("buena1"), clave("rota"), clave("buena2"));
    cola.encolar(e, &nuevo(&buena1)).await.unwrap();
    cola.encolar(e, &nuevo(&buena2)).await.unwrap();
    // Una fila que la base acepta (minúsculas, largo) pero el dominio no: un correo sin arroba.
    let mut tx = transaccion_de(&pool, e).await.unwrap();
    sqlx::query(
        "INSERT INTO notificaciones.envios (empresa_id, clave, destinatario_correo, destinatario_nombre, asunto, cuerpo)
         VALUES ($1, $2, 'sin-arroba', 'X', 'a', 'b')",
    )
    .bind(e.valor())
    .bind(&rota)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();

    let lote = cola
        .tomar_lote(10, Duration::from_secs(60), &politica(3))
        .await
        .unwrap();
    let mut claves: Vec<_> = lote
        .iter()
        .map(|e| e.contenido().clave().como_texto().to_owned())
        .collect();
    claves.sort();
    let mut esperadas = vec![buena1.clone(), buena2.clone()];
    esperadas.sort();
    assert_eq!(claves, esperadas, "las filas buenas siguen en el lote");
    assert_eq!(
        fila(&pool, &rota).await,
        ("fallido".into(), 1, Some(MOTIVO_DATO_ROTO.into()), false)
    );
    assert_eq!(fila(&pool, &buena1).await.0, "pendiente");
}
