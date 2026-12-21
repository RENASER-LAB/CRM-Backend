//! El cliente real consulta un Graph local. Los puertos de empresa validan el formulario y el comando entregado.
#![allow(clippy::unwrap_used)]
use axum::{
    Json, Router,
    extract::Query,
    http::{HeaderMap, StatusCode},
    routing::get,
};
use campanas_api::{ConsentimientoPublico, FormularioMeta, RegistroMeta};
use captacion_outbound::avisos::LeadAds;
use integraciones_api::LeerCredencialMeta;
use kernel::{
    CampanaId, CanalConsentimiento, CoberturaConsentimiento, ContactoId, EmpresaId, ErrorAlmacen,
    FinalidadConsentimiento, LeadId, MarcaId, OportunidadId,
};
use plataforma::cliente_http::{ClienteHttp, TopesHttp};
use seguimiento_api::{
    ErrorRegistro, LeadRegistrado, RegistrarDesdeLanding, RegistroLanding, ResultadoRegistro, ViaLead,
};
use serde_json::{Value, json};
use std::{
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::net::TcpListener;
use uuid::Uuid;
use webhooks_api::{Aviso, FinDeAviso, ProcesadorDeAvisos};

const EMPRESA: EmpresaId = EmpresaId::desde(Uuid::from_u128(51));
const CAMPANA: CampanaId = CampanaId::desde(Uuid::from_u128(22));

struct Integraciones;
impl LeerCredencialMeta for Integraciones {
    /// El aviso nunca trae el id interno.
    async fn de_integracion(&self, _: EmpresaId, _: Uuid) -> Result<Option<String>, ErrorAlmacen> {
        Ok(None)
    }

    /// Solo una empresa tiene autorización vigente para esta página.
    async fn de_id_externo(&self, empresa: EmpresaId, pagina: &str) -> Result<Option<String>, ErrorAlmacen> {
        Ok((empresa == EMPRESA && pagina == "31").then(|| "local".into()))
    }
}

struct Campanas {
    vinculada: bool,
    declarada: bool,
}

impl RegistroMeta for Campanas {
    /// Simula la declaración posterior a la vinculación.
    async fn formulario_meta(
        &self,
        empresa: EmpresaId,
        externo: &str,
    ) -> Result<Option<FormularioMeta>, ErrorAlmacen> {
        assert_eq!(empresa, EMPRESA);
        assert_eq!(externo, "21");
        Ok(self.vinculada.then(|| FormularioMeta {
            campana: CAMPANA,
            codigo: "12345678".into(),
            producto: Uuid::from_u128(33),
            marca: MarcaId::desde(Uuid::from_u128(34)),
            consentimiento: self.declarada.then(|| ConsentimientoPublico {
                version: "v3".into(),
                texto: "Recibir recordatorios de prueba".into(),
                cubre: vec![CoberturaConsentimiento {
                    canal: CanalConsentimiento::Whatsapp,
                    finalidad: FinalidadConsentimiento::Recordatorios,
                }],
            }),
        }))
    }
}

#[derive(Default)]
struct Seguimiento(Mutex<Vec<RegistroLanding>>);
impl RegistrarDesdeLanding for Seguimiento {
    /// Conserva el pedido exacto para comprobar la procedencia del consentimiento.
    async fn registrar(
        &self,
        empresa: EmpresaId,
        r: RegistroLanding,
    ) -> Result<LeadRegistrado, ErrorRegistro> {
        assert_eq!(empresa, EMPRESA);
        self.0.lock().unwrap().push(r);
        Ok(LeadRegistrado {
            contacto: ContactoId::desde(Uuid::from_u128(35)),
            oportunidad: OportunidadId::desde(Uuid::from_u128(36)),
            lead: LeadId::desde(Uuid::from_u128(37)),
            resultado: ResultadoRegistro::Creado { completo: true },
        })
    }
}

/// Verifica el contrato HTTP del simulador sin incluir la credencial en el cuerpo ni en la URL.
async fn graph(
    cabeceras: HeaderMap,
    Query(f): Query<std::collections::HashMap<String, String>>,
) -> Result<Json<Value>, StatusCode> {
    if cabeceras.get("authorization").and_then(|h| h.to_str().ok()) != Some("Bearer local-prueba")
        || f.len() != 1
        || f.get("fields").map(String::as_str) != Some("id,form_id,campaign_id,field_data")
    {
        return Err(StatusCode::FORBIDDEN);
    }
    Ok(Json(
        json!({"id":"11","form_id":"12","campaign_id":"21","field_data":[
            {"name":"full_name","values":["Nombre de prueba"]},
            {"name":"phone_number","values":["+51999999999"]},
            {"name":"email","values":["ensayo@example.test"]}
        ]}),
    ))
}

/// El id del formulario se contrasta con la respuesta del Graph de ensayo.
fn aviso(formulario: &str) -> Aviso {
    Aviso {
        empresa: EMPRESA,
        id_externo: "11".into(),
        contenido: json!({
            "pagina":"31","cambio":{"field":"leadgen","value":{"leadgen_id":"11","form_id":formulario}}
        })
        .to_string(),
    }
}

/// Ninguna respuesta de Graph sustituye el consentimiento declarado por el dueño de la campaña.
#[tokio::test]
async fn lead_solo_con_vinculo_y_declaracion_en_la_empresa_de_la_pagina() {
    // Aceptación: 032-R1
    // Aceptación: 024-A37
    // Aceptación: 024-A79
    // Aceptación: 024-A80
    // Seguridad: rechaza un origen remoto, otra empresa y otro formulario antes de registrar.
    let tcp = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", tcp.local_addr().unwrap());
    let servicio = Router::new().route("/11", get(graph));
    let servidor = tokio::spawn(async move { axum::serve(tcp, servicio).await });
    let mut p = LeadAds {
        integraciones: Integraciones,
        base: "http://192.0.2.1:80".into(),
        referencia: "local".into(),
        token: "local-prueba".into(),
        campanas: Arc::new(Campanas {
            vinculada: false,
            declarada: false,
        }),
        seguimiento: Arc::new(Seguimiento::default()),
        http: ClienteHttp::local(TopesHttp {
            a_la_vez: 1,
            tiempo: Duration::from_secs(2),
            max_bytes: 1024,
        })
        .unwrap(),
    };
    let entrega = aviso("12");
    assert_eq!(
        p.procesar(&entrega).await,
        FinDeAviso::Imposible("simulador_invalido")
    );
    p.base = base;
    let ajena = Aviso {
        empresa: EmpresaId::desde(Uuid::from_u128(234)),
        ..aviso("12")
    };
    assert_eq!(p.procesar(&ajena).await, FinDeAviso::Imposible("sin_integracion"));
    assert_eq!(
        p.procesar(&aviso("999")).await,
        FinDeAviso::Imposible("formulario_ajeno")
    );
    assert_eq!(p.procesar(&entrega).await, FinDeAviso::Imposible("sin_campana"));
    Arc::get_mut(&mut p.campanas).unwrap().vinculada = true;
    assert_eq!(p.procesar(&entrega).await, FinDeAviso::SinConsentimiento);
    assert!(p.seguimiento.0.lock().unwrap().is_empty());
    Arc::get_mut(&mut p.campanas).unwrap().declarada = true;
    assert_eq!(p.procesar(&entrega).await, FinDeAviso::Hecho);
    servidor.abort();
    let _ = servidor.await;
    let entregados = p.seguimiento.0.lock().unwrap();
    assert_eq!(entregados.len(), 1);
    let r = &entregados[0];
    assert_eq!(r.via, ViaLead::FormularioMeta);
    assert_eq!(r.id_externo, "11");
    assert_eq!(r.campana_id, Some(CAMPANA));
    assert!(r.completo && r.consentimiento.otorgado);
    assert_eq!(r.consentimiento.version, "v3");
    assert_eq!(r.consentimiento.cubre[0].canal, CanalConsentimiento::Whatsapp);
    assert_eq!(r.consentimiento.texto, "Recibir recordatorios de prueba");
}
