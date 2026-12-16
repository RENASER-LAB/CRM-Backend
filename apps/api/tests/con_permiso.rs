//! Personas con un permiso (`usuarios_api::ConsultaPersonas::con_permiso`): solo las activas de esa empresa cuyo rol tiene
//! ese permiso. Contra la base de prueba; sin ella se saltan, salvo con `EXIGIR_BD=1`.
#![allow(clippy::unwrap_used)]

mod comun;

use axum::http::Method;
use comun::{agregar, app_con, correo, crear_empresa, pedir};
use kernel::{EmpresaId, Permiso, UsuarioId};
use usuarios_application::ports::outbound::PersonasGlobales;
use usuarios_outbound::LecturaUsuariosPg;
use uuid::Uuid;

fn id(texto: &str) -> UsuarioId {
    UsuarioId::desde(Uuid::parse_str(texto).unwrap())
}

#[tokio::test]
async fn solo_las_personas_activas_de_esa_empresa_cuyo_rol_tiene_el_permiso() {
    let Some((app, pool)) = app_con(comun::keycloak().await).await else {
        return;
    };
    let (a, b) = (crear_empresa(&app).await, crear_empresa(&app).await);
    let ea = a["id"].as_str().unwrap();
    // contactos:manejar lo tienen Coordinación de marketing y Atención al cliente; Gerencia no.
    let coord = agregar(&app, ea, &correo("coord"), "Coordinación de marketing").await;
    let atencion = agregar(&app, ea, &correo("atencion"), "Atención al cliente").await;
    let suspendida = agregar(&app, ea, &correo("suspendida"), "Atención al cliente").await;
    agregar(&app, ea, &correo("gerencia"), "Gerencia").await;
    agregar(
        &app,
        b["id"].as_str().unwrap(),
        &correo("coord-b"),
        "Coordinación de marketing",
    )
    .await;
    let (s, _, _) = pedir(
        &app,
        Method::POST,
        &format!("/v1/empresas/{ea}/usuarios/{suspendida}/suspender"),
        None,
    )
    .await;
    assert!(s.is_success(), "{s}");

    let empresa = EmpresaId::desde(Uuid::parse_str(ea).unwrap());
    let lectura = LecturaUsuariosPg::nuevo(pool);
    let mut vistos: Vec<UsuarioId> = lectura
        .personas_con_permiso(empresa, Permiso::ContactosManejar)
        .await
        .unwrap()
        .into_iter()
        .map(|p| p.id)
        .collect();
    vistos.sort();
    let mut esperados = vec![id(&coord), id(&atencion)];
    esperados.sort();
    assert_eq!(
        vistos, esperados,
        "ni la suspendida, ni Gerencia, ni la otra empresa"
    );
}
