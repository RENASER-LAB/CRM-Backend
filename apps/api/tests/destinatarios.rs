//! Destinatarios de un aviso por rol (spec 014, 014-R4): `miembros_con_rol` devuelve solo a las personas activas de esa
//! empresa con ese rol. Contra la base de prueba; sin ella se saltan, salvo con `EXIGIR_BD=1`.
#![allow(clippy::unwrap_used)]

mod comun;

use axum::http::Method;
use comun::{agregar, app_con, correo, crear_empresa, pedir};
use kernel::{EmpresaId, UsuarioId};
use usuarios_application::ports::outbound::PersonasGlobales;
use usuarios_outbound::LecturaUsuariosPg;
use uuid::Uuid;

const COORDINACION: &str = "Coordinación de marketing";

fn empresa_id(e: &serde_json::Value) -> EmpresaId {
    EmpresaId::desde(Uuid::parse_str(e["id"].as_str().unwrap()).unwrap())
}

fn usuario_id(texto: &str) -> UsuarioId {
    UsuarioId::desde(Uuid::parse_str(texto).unwrap())
}

// Aceptación: 014-A4
#[tokio::test]
async fn solo_las_personas_activas_de_esa_empresa_con_ese_rol() {
    let Some((app, pool)) = app_con(comun::keycloak().await).await else {
        return;
    };
    let (a, b) = (crear_empresa(&app).await, crear_empresa(&app).await);
    let id_a = a["id"].as_str().unwrap();
    let coord_1 = agregar(&app, id_a, &correo("coord1"), COORDINACION).await;
    let coord_2 = agregar(&app, id_a, &correo("coord2"), COORDINACION).await;
    let suspendida = agregar(&app, id_a, &correo("coord3"), COORDINACION).await;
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

    let lectura = LecturaUsuariosPg::nuevo(pool);
    let d = lectura
        .activos_con_rol(empresa_id(&a), COORDINACION)
        .await
        .unwrap();
    let mut esperados = vec![usuario_id(&coord_1), usuario_id(&coord_2)];
    esperados.sort();
    assert_eq!(d.iter().map(|x| x.usuario).collect::<Vec<_>>(), esperados);
    assert!(
        d.iter()
            .all(|x| x.correo.ends_with("@renaser.pe") && x.nombre == "Persona")
    );
    assert!(
        lectura
            .activos_con_rol(empresa_id(&a), "No existe")
            .await
            .unwrap()
            .is_empty(),
        "un rol que no existe no da a nadie"
    );
}
