//! Cola real y receptor HTTP local. Las dos consultas de destino se sustituyen por permisos de una sola empresa.
#![allow(clippy::unwrap_used)]

use anuncios_api::{CuentaAnunciosId, DestinoMeta, LeerDestinoMeta, RecursoId};
use axum::{
    Json, Router,
    extract::State,
    http::{HeaderMap, StatusCode},
    routing::post,
};
use campanas_api::{DestinoConversion, LeerDestinoConversion};
use captacion_outbound::ConversionesMeta;
use kernel::{CampanaId, EmpresaId, ErrorAlmacen};
use plataforma::{
    bd,
    cliente_http::{ClienteHttp, TopesHttp},
};
use serde_json::{Value, json};
use sqlx::PgPool;
use std::sync::{Arc, Mutex};
use time::{Duration, OffsetDateTime};
use tokio::net::TcpListener;
use uuid::Uuid;
use webhooks_api::{ColaDeSalida, EventoSalida, FinDeSalida, ProcesadorDeSalida, SalidaTomada, TipoSalida};
use webhooks_application::{ConfigSalida, TrabajadorDeSalida};
use webhooks_outbound::ColaDeSalidaPg;

const CAMPANA: Uuid = Uuid::from_u128(11);
const CUENTA: Uuid = Uuid::from_u128(12);
const PIXEL: Uuid = Uuid::from_u128(13);
const TELEFONO: &str = "ca3aa181df6be91bcad829fb33c2e39355182dd55eb4c9c807785059a0e19812";
const CORREO: &str = "ffc4b5d8fdf3544b2b24dba46e76a12a1fffb6d7561509033b0ea5eef0033eab";

struct Destinos(EmpresaId);

impl LeerDestinoConversion for Destinos {
    /// Solo una empresa tiene la campaña y consentimiento activos.
    async fn destino_conversion(
        &self,
        e: EmpresaId,
        c: CampanaId,
    ) -> Result<Option<DestinoConversion>, ErrorAlmacen> {
        Ok(
            (e == self.0 && c.valor() == CAMPANA).then_some(DestinoConversion {
                cuenta: CUENTA,
                pixel: PIXEL,
            }),
        )
    }
}

impl LeerDestinoMeta for Destinos {
    /// Verifica que la cuenta y el Pixel consultados pertenecen a la misma empresa.
    async fn destino_meta(
        &self,
        e: EmpresaId,
        c: CuentaAnunciosId,
        p: Option<RecursoId>,
    ) -> Result<Option<DestinoMeta>, ErrorAlmacen> {
        assert_eq!(e, self.0);
        assert_eq!(c.valor(), CUENTA);
        assert_eq!(p.map(RecursoId::valor), Some(PIXEL));
        Ok(Some(DestinoMeta {
            marca: None,
            pixel: RecursoId::desde(PIXEL),
            id_meta: "1234".into(),
            secreto_ref: "meta_b3_local".into(),
        }))
    }
}

/// El mismo cliente con límites de producción apunta a un puerto efímero del ensayo.
fn procesador(empresa: EmpresaId, base: String, referencia: &str) -> ConversionesMeta<Destinos, Destinos> {
    let d = Arc::new(Destinos(empresa));
    let http = ClienteHttp::nuevo(TopesHttp {
        a_la_vez: 1,
        tiempo: std::time::Duration::from_secs(2),
        max_bytes: 1024,
    })
    .unwrap();
    ConversionesMeta::nuevo(
        Arc::clone(&d),
        d,
        http,
        base,
        referencia.into(),
        "de-ensayo".into(),
    )
}

/// Reproduce lo que encola ServicioRegistro con datos personales de prueba.
fn contenido(nombre: &str, id: &str) -> Value {
    json!({
        "campana": CAMPANA, "cuenta": CUENTA, "pixel": PIXEL,
        "event_name": nombre, "event_id": id, "ph": TELEFONO, "em": CORREO,
        "fbp": "fb.1.123.456", "fbc": "fb.1.234.567",
        "client_ip_address": "203.0.113.7", "client_user_agent": "Ensayo",
        "otro": "fuera del contrato"
    })
}

/// El rechazo debe preceder al transporte, sin volcar en el error los campos de la fila.
#[tokio::test]
async fn una_fila_ajena_con_datos_en_claro_o_de_otro_pixel_no_sale() {
    // Seguridad: una fila ajena, un cambio de Pixel o una credencial distinta no permiten entregar.
    let empresa = EmpresaId::desde(Uuid::now_v7());
    let base = "http://127.0.0.1:1";
    let p = procesador(empresa, base.into(), "meta_b3_local");
    let evento = contenido("Lead", "ev-1");
    let mut fila = SalidaTomada {
        empresa: EmpresaId::desde(Uuid::now_v7()),
        id: Uuid::now_v7(),
        entidad: Uuid::now_v7(),
        tipo: TipoSalida::MetaLead,
        contenido: evento.to_string(),
        intentos: 1,
    };
    let cerrado = |motivo| FinDeSalida::Imposible {
        motivo,
        contenido_sin_datos: "{}".into(),
    };
    assert_eq!(p.procesar(&fila).await, cerrado("sin_destino"));
    fila.empresa = empresa;
    for (campo, valor, motivo) in [
        ("ph", json!("51987654321"), "conversion_invalida"),
        ("em", json!("ana@example.test"), "conversion_invalida"),
        ("event_name", json!("Purchase"), "conversion_invalida"),
        ("event_id", json!(""), "conversion_invalida"),
        ("pixel", json!(Uuid::now_v7()), "destino_cambiado"),
        ("pixel", Value::Null, "sin_destino"),
        ("cuenta", Value::Null, "sin_destino"),
        ("cuenta", json!(Uuid::now_v7()), "destino_cambiado"),
    ] {
        let mut alterado = evento.clone();
        alterado[campo] = valor;
        fila.contenido = alterado.to_string();
        assert_eq!(p.procesar(&fila).await, cerrado(motivo));
    }
    // Las filas de B1 sin selección original no pueden acreditar el destino actual.
    let mut previa = evento.clone();
    previa.as_object_mut().unwrap().remove("cuenta");
    previa.as_object_mut().unwrap().remove("pixel");
    fila.contenido = previa.to_string();
    assert_eq!(p.procesar(&fila).await, cerrado("sin_destino"));
    fila.contenido = evento.to_string();
    let otro = procesador(empresa, base.into(), "otra_referencia");
    assert_eq!(
        otro.procesar(&fila).await,
        FinDeSalida::Reintentar {
            motivo: "sin_credencial"
        }
    );
    let sin_simulador = procesador(empresa, "invalido".into(), "meta_b3_local");
    assert_eq!(sin_simulador.procesar(&fila).await, cerrado("simulador_invalido"));
}

type Pedidos = Arc<Mutex<Vec<Value>>>;

/// El primer Lead llegó, pero se perdió su acuse. Otro evento recibe siempre cero.
async fn recibir(
    State(pedidos): State<Pedidos>,
    h: HeaderMap,
    Json(cuerpo): Json<Value>,
) -> (StatusCode, Json<Value>) {
    assert_eq!(h["authorization"], "Bearer de-ensayo");
    let mut pedidos = pedidos.lock().unwrap();
    let id = &cuerpo["data"][0]["event_id"];
    let primero = !pedidos.iter().any(|otro| otro["data"][0]["event_id"] == *id);
    pedidos.push(cuerpo.clone());
    if id == "ev-1" && primero {
        return (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(json!({"error":"respuesta privada"})),
        );
    }
    (
        StatusCode::OK,
        Json(json!({"events_received": u8::from(id != "sin-acuse")})),
    )
}

/// Migra solo la cola y sus referencias. Cada ensayo crea una empresa con crm_app.
async fn base_de_prueba() -> Option<(PgPool, EmpresaId)> {
    let (Ok(url), Ok(migraciones)) = (
        std::env::var("TEST_DATABASE_URL"),
        std::env::var("TEST_DATABASE_URL_MIGRACIONES"),
    ) else {
        assert!(std::env::var("EXIGIR_BD").is_err());
        return None;
    };
    let dueno = bd::conectar_para_migrar(&migraciones).await.unwrap();
    bd::migrar(
        &dueno,
        empresas_outbound::migraciones(),
        empresas_outbound::ESQUEMA,
    )
    .await
    .unwrap();
    bd::migrar(
        &dueno,
        webhooks_outbound::migraciones(),
        webhooks_outbound::ESQUEMA,
    )
    .await
    .unwrap();
    dueno.close().await;
    let pool = bd::conectar(&url, 2).await.unwrap();
    let id =
        sqlx::query_scalar("INSERT INTO empresas.empresas(nombre,slug) VALUES ('Ensayo', $1) RETURNING id")
            .bind(Uuid::now_v7().simple().to_string())
            .fetch_one(&pool)
            .await
            .unwrap();
    Some((pool, EmpresaId::desde(id)))
}

/// Usa un reloj anterior a las demás pruebas para tomar solo estas tres filas del trabajador global.
async fn preparar(cola: &ColaDeSalidaPg, empresa: EmpresaId) {
    let lead = Uuid::now_v7();
    for (tipo, evento, entidad) in [
        (TipoSalida::MetaLead, contenido("Lead", "ev-1"), lead),
        (
            TipoSalida::MetaRegistroCompleto,
            contenido("CompleteRegistration", "ev-2"),
            lead,
        ),
        (
            TipoSalida::MetaLead,
            json!({"campana": CAMPANA,"cuenta":CUENTA,"pixel":PIXEL,"event_name":"Lead","event_id":"sin-acuse","ph":TELEFONO}),
            Uuid::now_v7(),
        ),
    ] {
        let fila = EventoSalida {
            empresa,
            tipo,
            entidad,
            contenido: evento.to_string(),
            espera_segundos: -7200,
        };
        assert!(cola.encolar(&fila).await.unwrap());
        assert!(!cola.encolar(&fila).await.unwrap());
    }
}

/// Contrasta las columnas finales con los acuses sin retener ningún identificador del navegador.
async fn comprobar_cierres(pool: &PgPool, empresa: EmpresaId) {
    let mut tx = bd::transaccion_de(pool, empresa).await.unwrap();
    let totales: (i64, i64, i64) = sqlx::query_as(
        "SELECT count(*) FILTER (WHERE enviado_en IS NOT NULL AND error IS NULL),
                count(*) FILTER (WHERE enviado_en IS NULL AND error='tope_de_intentos' AND intentos=2),
                count(*) FILTER (WHERE contenido='{}'::jsonb AND proximo_intento_en IS NULL)
         FROM webhooks.eventos_salida WHERE empresa_id=$1",
    )
    .bind(empresa.valor())
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(totales, (2, 1, 3));
}

/// Verifica el contrato completo y el mismo identificador y hora al repetir una respuesta incierta.
fn comprobar_pedidos(pedidos: &[Value]) {
    assert_eq!(pedidos.len(), 5);
    for (id, nombre, veces) in [
        ("ev-1", "Lead", 2),
        ("ev-2", "CompleteRegistration", 1),
        ("sin-acuse", "Lead", 2),
    ] {
        let intentos: Vec<_> = pedidos
            .iter()
            .filter(|p| p["data"][0]["event_id"] == id)
            .collect();
        assert_eq!(intentos.len(), veces);
        assert_eq!(intentos.first(), intentos.last());
        let hora = intentos[0]["data"][0]["event_time"].as_u64().unwrap();
        assert!(hora > 0);
        let usuario = if id == "sin-acuse" {
            json!({"ph":[TELEFONO]})
        } else {
            json!({"ph":[TELEFONO],"em":[CORREO],"client_ip_address":"203.0.113.7","client_user_agent":"Ensayo",
                "fbp":"fb.1.123.456","fbc":"fb.1.234.567"})
        };
        assert_eq!(
            *intentos[0],
            json!({"data":[{"event_name":nombre,"event_id":id,"event_time":hora,
            "action_source":"website","user_data":usuario}]})
        );
    }
}

/// Dos trabajadores compiten por las mismas conversiones. El siguiente turno recupera solo las que no tienen acuse.
#[tokio::test]
async fn entrega_con_reintento_estable_y_limpieza_incluso_al_agotar_intentos() {
    // Aceptación: 024-A38
    // Seguridad: al cerrar por éxito o por tope no queda contacto, IP, agente, hashes ni identificadores.
    let Some((pool, empresa)) = base_de_prueba().await else {
        return;
    };
    let pedidos = Pedidos::default();
    let rutas = Router::new()
        .route("/1234/events", post(recibir))
        .with_state(Arc::clone(&pedidos));
    let escucha = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", escucha.local_addr().unwrap());
    let servidor = tokio::spawn(async move { axum::serve(escucha, rutas).await });
    let cola = ColaDeSalidaPg::nuevo(pool.clone());
    preparar(&cola, empresa).await;
    let trabajador = TrabajadorDeSalida {
        cola,
        procesador: procesador(empresa, base, "meta_b3_local"),
        config: ConfigSalida {
            tope_intentos: 2,
            ..Default::default()
        },
    };
    let ahora = OffsetDateTime::now_utc() - Duration::hours(1);
    let (a, b) = tokio::join!(trabajador.una_vuelta(ahora), trabajador.una_vuelta(ahora));
    assert_eq!(a.unwrap() + b.unwrap(), 3);
    assert_eq!(
        trabajador
            .una_vuelta(ahora + Duration::seconds(29))
            .await
            .unwrap(),
        0
    );
    assert_eq!(
        trabajador
            .una_vuelta(ahora + Duration::seconds(30))
            .await
            .unwrap(),
        2
    );
    assert_eq!(
        trabajador
            .una_vuelta(ahora + Duration::minutes(10))
            .await
            .unwrap(),
        0
    );
    servidor.abort();
    comprobar_cierres(&pool, empresa).await;
    comprobar_pedidos(&pedidos.lock().unwrap());
}
