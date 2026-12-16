//! El aviso a Coordinación cuando la IA se detiene (spec 022) contra PostgreSQL de prueba: con los adaptadores reales de
//! empresas, usuarios y notificaciones, cada persona activa con el rol «Coordinación de marketing» deja un envío en la cola
//! de notificaciones, y repetir el mismo corte no duplica nada (la clave la define notificaciones).
//!
//! Necesita `TEST_DATABASE_URL` y `TEST_DATABASE_URL_MIGRACIONES`; sin ellas se salta, salvo con `EXIGIR_BD=1`.
#![allow(clippy::unwrap_used)]

mod comun;

use axum::http::Method;
use comun::{agregar, app_con, correo, crear_empresa, pedir};
use crm_api::AvisoACoordinacion;
use empresas_application::ServicioConsultasEmpresas;
use empresas_outbound::LecturaEmpresasPg;
use kernel::EmpresaId;
use notificaciones_application::ServicioComandosNotificaciones;
use notificaciones_outbound::EnviosPg;
use publicaciones_application::ports::outbound::{AvisarCoordinacion, MotivoAviso, Reloj};
use sqlx::{PgPool, Row};
use std::sync::Arc;
use time::OffsetDateTime;
use usuarios_application::ServicioConsultasUsuarios;
use usuarios_outbound::{EmpresasPorApi, LecturaUsuariosPg};
use uuid::Uuid;

const COORDINACION: &str = "Coordinación de marketing";
/// El inicio de una ventana de 6 horas del aviso (1_799_992_800 es múltiplo de 21_600).
const DESDE: i64 = 1_799_992_800;
const VENTANA: i64 = 6 * 3600;

/// Un reloj que da siempre la misma hora: así se elige en qué ventana de 6 horas cae cada aviso.
struct RelojFijo(i64);

impl Reloj for RelojFijo {
    fn ahora(&self) -> OffsetDateTime {
        OffsetDateTime::from_unix_timestamp(self.0).unwrap()
    }
}

type Empresas = ServicioConsultasEmpresas<LecturaEmpresasPg>;
type Usuarios = ServicioConsultasUsuarios<LecturaUsuariosPg, EmpresasPorApi<Empresas>>;
type AvisoReal = AvisoACoordinacion<Empresas, Usuarios, ServicioComandosNotificaciones<EnviosPg>, RelojFijo>;

/// El aviso armado como en producción (adaptadores reales sobre `pool`), con la hora de `reloj`.
fn aviso(pool: &PgPool, reloj: RelojFijo) -> AvisoReal {
    let empresas = || ServicioConsultasEmpresas::nuevo(LecturaEmpresasPg::nuevo(pool.clone()));
    AvisoACoordinacion::nuevo(
        empresas(),
        ServicioConsultasUsuarios::nuevo(
            LecturaUsuariosPg::nuevo(pool.clone()),
            EmpresasPorApi(Arc::new(empresas())),
        ),
        ServicioComandosNotificaciones::nuevo(EnviosPg::nuevo(pool.clone())),
        reloj,
    )
}

fn empresa_id(e: &serde_json::Value) -> EmpresaId {
    EmpresaId::desde(Uuid::parse_str(e["id"].as_str().unwrap()).unwrap())
}

/// Los avisos de IA detenida de esa empresa que hay en la cola: «correo | asunto | estado», ordenados.
async fn encolados(pool: &PgPool, empresa: EmpresaId) -> Vec<String> {
    let mut tx = pool.begin().await.unwrap();
    sqlx::query("SELECT set_config('app.trabajador', 'notificaciones', true)")
        .execute(&mut *tx)
        .await
        .unwrap();
    let filas = sqlx::query(
        "SELECT destinatario_correo || ' | ' || asunto || ' | ' || estado AS fila FROM notificaciones.envios \
         WHERE clave LIKE $1 ORDER BY 1",
    )
    .bind(format!("ia-sin-cupo:{empresa}:%"))
    .fetch_all(&mut *tx)
    .await
    .unwrap();
    filas.iter().map(|f| f.get("fila")).collect()
}

// Aceptación: 022-R1, 022-R2
// Seguridad: solo avisa a las personas activas con ese rol de ESA empresa (no a otros roles, ni suspendidas, ni de otra).
#[tokio::test]
async fn la_cola_recibe_un_envio_por_cada_coordinadora_activa_y_repetir_el_corte_no_duplica() {
    let Some((app, pool)) = app_con(comun::keycloak().await).await else {
        return;
    };
    let (a, b) = (crear_empresa(&app).await, crear_empresa(&app).await);
    let id_a = a["id"].as_str().unwrap();
    let uno = correo("coord1");
    let dos = correo("coord2");
    let suspendida_correo = correo("coord3");
    agregar(&app, id_a, &uno, COORDINACION).await;
    agregar(&app, id_a, &dos, COORDINACION).await;
    let suspendida = agregar(&app, id_a, &suspendida_correo, COORDINACION).await;
    agregar(&app, id_a, &correo("gerencia"), "Gerencia").await;
    agregar(&app, b["id"].as_str().unwrap(), &correo("coord-b"), COORDINACION).await;
    let (s, _, _) = pedir(
        &app,
        Method::POST,
        &format!("/v1/empresas/{id_a}/usuarios/{suspendida}/suspender"),
        None,
    )
    .await;
    assert!(s.is_success(), "{s}");

    let (ea, eb) = (empresa_id(&a), empresa_id(&b));
    let motivo = MotivoAviso::SinCupo {
        vuelve_en: Some(OffsetDateTime::from_unix_timestamp(DESDE + 3600).unwrap()),
    };
    aviso(&pool, RelojFijo(DESDE)).avisar(ea, motivo).await.unwrap();
    let primero = encolados(&pool, ea).await;
    let mut esperados = [&uno, &dos].map(|c| format!("{c} | La IA de Renaser se quedó sin cupo | pendiente"));
    esperados.sort();
    assert_eq!(primero, esperados, "una por coordinadora activa de la empresa");
    assert!(
        encolados(&pool, eb).await.is_empty(),
        "la otra empresa no recibe nada"
    );

    // 022-R2: el mismo corte (la misma ventana de 6 horas) no duplica, aunque sea otra hora o otro motivo.
    aviso(&pool, RelojFijo(DESDE)).avisar(ea, motivo).await.unwrap();
    aviso(&pool, RelojFijo(DESDE + 3600))
        .avisar(ea, MotivoAviso::SesionVencida)
        .await
        .unwrap();
    assert_eq!(encolados(&pool, ea).await, primero);

    // 022-R2: la ventana siguiente es un corte nuevo y sí avisa de nuevo.
    aviso(&pool, RelojFijo(DESDE + VENTANA))
        .avisar(ea, MotivoAviso::SesionVencida)
        .await
        .unwrap();
    let todos = encolados(&pool, ea).await;
    assert_eq!(todos.len(), 4, "{todos:?}");
    assert_eq!(
        todos
            .iter()
            .filter(|f| f.contains("La sesión de ChatGPT de Renaser venció"))
            .count(),
        2
    );
}

// Aceptación: 022-R3
#[tokio::test]
async fn una_empresa_sin_coordinacion_no_deja_nada_en_la_cola_ni_falla() {
    let Some((app, pool)) = app_con(comun::keycloak().await).await else {
        return;
    };
    let e = crear_empresa(&app).await;
    agregar(&app, e["id"].as_str().unwrap(), &correo("gerencia"), "Gerencia").await;
    let r = aviso(&pool, RelojFijo(DESDE))
        .avisar(empresa_id(&e), MotivoAviso::SesionVencida)
        .await;
    assert_eq!(r, Ok(()));
    assert!(encolados(&pool, empresa_id(&e)).await.is_empty());
}
