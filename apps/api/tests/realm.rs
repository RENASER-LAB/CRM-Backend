//! El realm de prueba de Keycloak (deploy/local/keycloak/crm-realm.json) cumple lo que la spec 008 pide del cliente del
//! frontend. Solo lee el archivo: no necesita base ni Keycloak.
#![allow(clippy::unwrap_used)]

use serde_json::Value;

/// El cliente `crm-frontend` del realm de prueba.
fn cliente_frontend() -> Value {
    let ruta = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../deploy/local/keycloak/crm-realm.json"
    );
    let realm: Value = serde_json::from_str(&std::fs::read_to_string(ruta).unwrap()).unwrap();
    realm["clients"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["clientId"] == "crm-frontend")
        .cloned()
        .unwrap()
}

// Aceptación: 008-R5
// Seguridad: el cliente público del navegador solo entra con código y PKCE S256; nunca con contraseña directa ni
// con el flujo implícito, y su token sirve para crm-backend.
#[test]
fn el_cliente_del_frontend_es_publico_solo_con_codigo_y_pkce_s256() {
    let c = cliente_frontend();
    assert_eq!(
        c["publicClient"], true,
        "público: el navegador no guarda secretos"
    );
    assert_eq!(c["standardFlowEnabled"], true, "flujo de código");
    assert_eq!(c["directAccessGrantsEnabled"], false, "sin password grant");
    assert_eq!(c["implicitFlowEnabled"], false, "sin flujo implícito");
    assert_eq!(c["serviceAccountsEnabled"], false, "sin cuenta de servicio");
    assert_eq!(
        c["attributes"]["pkce.code.challenge.method"], "S256",
        "PKCE S256 obligatorio"
    );
    assert_eq!(
        c["redirectUris"],
        serde_json::json!(["http://localhost:3000/auth/callback"]),
        "un solo redirect, exacto"
    );
    let audiencia = c["protocolMappers"].as_array().unwrap().iter().any(|m| {
        m["protocolMapper"] == "oidc-audience-mapper"
            && m["config"]["included.client.audience"] == "crm-backend"
    });
    assert!(audiencia, "el token lleva la audiencia crm-backend");
}
