//! Lead Ads (024-R32). La página y el formulario vienen del aviso firmado, la campaña de Graph
//! y la autorización para contactar de la declaración guardada por la propia empresa.

use campanas_api::{FormularioMeta, RegistroMeta};
use integraciones_api::LeerCredencialMeta;
use plataforma::cliente_http::ClienteHttp;
use seguimiento_api::{
    ConsentimientoLanding, ErrorRegistro, RegistrarDesdeLanding, RegistroLanding, ViaLead,
};
use serde::Deserialize;
use serde_json::Value;
use std::sync::Arc;
use webhooks_api::{Aviso, FinDeAviso, ProcesadorDeAvisos};

/// Una sola credencial del simulador. Se utiliza únicamente para la referencia configurada.
pub struct LeadAds<C, S, A> {
    pub campanas: Arc<C>,
    pub seguimiento: Arc<S>,
    pub integraciones: A,
    pub http: ClienteHttp,
    pub base: String,
    pub referencia: String,
    pub token: String,
}

#[derive(Deserialize)]
struct Campo {
    name: String,
    values: Vec<String>,
}

#[derive(Deserialize)]
struct Lead {
    id: String,
    form_id: String,
    campaign_id: Option<String>,
    field_data: Vec<Campo>,
}

const INVALIDO: FinDeAviso = FinDeAviso::Imposible("aviso_invalido");
const SIN_CAMPANA: FinDeAviso = FinDeAviso::Imposible("sin_campana");
const ALMACEN: FinDeAviso = FinDeAviso::Reintentar("almacen");

/// El webhook puede enviar números o cadenas de dígitos. Ninguna ruta se forma con texto arbitrario.
fn numero(v: &Value) -> Result<String, FinDeAviso> {
    let s = v
        .as_str()
        .map(str::to_owned)
        .or_else(|| v.as_u64().map(|n| n.to_string()))
        .ok_or(INVALIDO)?;
    if !(1..=100).contains(&s.len()) || !s.bytes().all(|b| b.is_ascii_digit()) {
        return Err(INVALIDO);
    }
    Ok(s)
}

impl Lead {
    /// Graph entrega los campos como listas. Se usa la primera respuesta del campo solicitado.
    fn campo(&self, nombre: &str) -> Option<String> {
        self.field_data
            .iter()
            .find(|c| c.name == nombre)?
            .values
            .first()
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
    }

    /// Sin una declaración con cobertura no se construye el comando para seguimiento.
    fn registro(&self, f: FormularioMeta) -> Result<RegistroLanding, FinDeAviso> {
        let c = f
            .consentimiento
            .filter(|c| !c.cubre.is_empty())
            .ok_or(FinDeAviso::SinConsentimiento)?;
        let nombre = self
            .campo("full_name")
            .or_else(|| {
                let nombres = self.campo("first_name")?;
                Some(match self.campo("last_name") {
                    Some(apellidos) => format!("{nombres} {apellidos}"),
                    None => nombres,
                })
            })
            .ok_or(FinDeAviso::Imposible("sin_nombre"))?;
        Ok(RegistroLanding {
            id_externo: self.id.clone(),
            via: ViaLead::FormularioMeta,
            marca_id: f.marca,
            campana_id: Some(f.campana),
            producto_id: Some(f.producto),
            codigo_campana: Some(f.codigo),
            nombre,
            telefono: self
                .campo("phone_number")
                .ok_or(FinDeAviso::Imposible("sin_telefono"))?,
            correo: self.campo("email"),
            consentimiento: ConsentimientoLanding {
                version: c.version,
                texto: c.texto,
                ip: None,
                otorgado: true,
                cubre: c.cubre,
            },
            origen: Default::default(),
            respuestas: vec![],
            calificado: None,
            puntaje: None,
            completo: true,
        })
    }
}

impl<C: RegistroMeta, S: RegistrarDesdeLanding, A: LeerCredencialMeta> LeadAds<C, S, A> {
    /// Consulta al simulador sin conexión a PostgreSQL reservada y exige el mismo lead y formulario.
    async fn consultar(&self, id: &str, formulario: &str) -> Result<Lead, FinDeAviso> {
        if plataforma::config::MetaLocal::origen(&self.base).is_none() || self.token.is_empty() {
            return Err(FinDeAviso::Imposible("simulador_invalido"));
        }
        let url = format!("{}/{id}?fields=id,form_id,campaign_id,field_data", self.base);
        let autorizacion = format!("Bearer {}", self.token);
        let respuesta = self
            .http
            .get_json(&url, &[("authorization", &autorizacion)])
            .await
            .map_err(|_| FinDeAviso::Reintentar("graph_no_disponible"))?;
        if respuesta.estado != 200 {
            return Err(FinDeAviso::Reintentar("graph_no_disponible"));
        }
        let lead: Lead = serde_json::from_slice(&respuesta.cuerpo)
            .map_err(|_| FinDeAviso::Reintentar("respuesta_invalida"))?;
        if lead.id != id || lead.form_id != formulario {
            return Err(FinDeAviso::Imposible("formulario_ajeno"));
        }
        Ok(lead)
    }

    /// Solo se consulta Graph con la referencia activa de esta página y de esta empresa.
    async fn entregar(&self, aviso: &Aviso) -> Result<(), FinDeAviso> {
        let contenido: Value = serde_json::from_str(&aviso.contenido).map_err(|_| INVALIDO)?;
        let cambio = &contenido["cambio"];
        if cambio["field"] != "leadgen" {
            return Err(FinDeAviso::Imposible("tipo_no_atendido"));
        }
        let pagina = numero(&contenido["pagina"])?;
        let id = numero(&cambio["value"]["leadgen_id"])?;
        let formulario = numero(&cambio["value"]["form_id"])?;
        if id != aviso.id_externo {
            return Err(INVALIDO);
        }
        let referencia = self
            .integraciones
            .de_id_externo(aviso.empresa, &pagina)
            .await
            .map_err(|_| ALMACEN)?;
        if referencia.as_deref() != Some(self.referencia.as_str()) || self.referencia.is_empty() {
            return Err(FinDeAviso::Imposible("sin_integracion"));
        }
        let lead = self.consultar(&id, &formulario).await?;
        let externo = lead.campaign_id.as_deref().ok_or(SIN_CAMPANA)?;
        let campana = self
            .campanas
            .formulario_meta(aviso.empresa, externo)
            .await
            .map_err(|_| ALMACEN)?
            .ok_or(SIN_CAMPANA)?;
        let registro = lead.registro(campana)?;
        self.seguimiento
            .registrar(aviso.empresa, registro)
            .await
            .map_err(|error| match error {
                ErrorRegistro::Almacen(_) => ALMACEN,
                ErrorRegistro::EmpresaNoDisponible => FinDeAviso::Suspendida,
                ErrorRegistro::SinConsentimiento => FinDeAviso::SinConsentimiento,
                ErrorRegistro::IdExternoDeOtroRegistro => FinDeAviso::Imposible("id_de_otro_registro"),
                ErrorRegistro::DatoInvalido { .. } => FinDeAviso::Imposible("dato_invalido"),
            })?;
        Ok(())
    }
}

impl<C: RegistroMeta, S: RegistrarDesdeLanding, A: LeerCredencialMeta> ProcesadorDeAvisos
    for LeadAds<C, S, A>
{
    /// El trabajador recibe únicamente el resultado, sin la respuesta de Graph ni datos de la persona.
    async fn procesar(&self, aviso: &Aviso) -> FinDeAviso {
        match self.entregar(aviso).await {
            Ok(()) => FinDeAviso::Hecho,
            Err(fin) => fin,
        }
    }
}
