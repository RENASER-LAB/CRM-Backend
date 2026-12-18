//! Entrega local de una conversión por fila. El trabajador de webhooks reserva y cierra cada intento.
//! La empresa viene de la fila y los destinos y credenciales se comprueban antes de cada POST.

use anuncios_api::{CuentaAnunciosId, LeerDestinoMeta, RecursoId};
use campanas_api::LeerDestinoConversion;
use kernel::CampanaId;
use plataforma::cliente_http::ClienteHttp;
use serde::Deserialize;
use serde_json::json;
use std::{
    net::{IpAddr, SocketAddr},
    sync::Arc,
};
use uuid::Uuid;
use webhooks_api::{FinDeSalida, ProcesadorDeSalida, SalidaTomada, TipoSalida};

/// Las filas de B1 solo guardaban la campaña. En las nuevas también se contrasta la selección al registrarse.
#[derive(Deserialize)]
struct Conversion {
    campana: Uuid,
    cuenta: Option<Uuid>,
    pixel: Option<Uuid>,
    event_name: String,
    event_id: String,
    ph: String,
    em: Option<String>,
    fbp: Option<String>,
    fbc: Option<String>,
    client_ip_address: Option<IpAddr>,
    client_user_agent: Option<String>,
}

#[derive(Deserialize)]
struct Recibo {
    events_received: u32,
}

/// Verifica la representación de SHA-256 de captación antes de incluir ph o em en el pedido.
fn es_hash(valor: &str) -> bool {
    valor.len() == 64
        && valor
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
}

impl Conversion {
    /// Descarta filas incompletas, de otro tipo o con contacto en claro antes de resolver el Pixel.
    fn leer(fila: &SalidaTomada) -> Option<Self> {
        let evento: Self = serde_json::from_str(&fila.contenido).ok()?;
        let nombre = match fila.tipo {
            TipoSalida::MetaLead => "Lead",
            TipoSalida::MetaRegistroCompleto => "CompleteRegistration",
            TipoSalida::RegistroCompleto => return None,
        };
        (evento.event_name == nombre
            && !evento.event_id.trim().is_empty()
            && es_hash(&evento.ph)
            && evento.em.as_deref().is_none_or(es_hash))
        .then_some(evento)
    }

    /// El UUIDv7 de PostgreSQL fija la hora en segundos, también al recuperar una fila de B1.
    fn cuerpo(&self, fila: &SalidaTomada) -> Option<Vec<u8>> {
        let (segundos, _) = fila.id.get_timestamp()?.to_unix();
        let mut usuario = json!({"ph": [&self.ph]});
        if let Some(correo) = &self.em {
            usuario["em"] = json!([correo]);
        }
        if let Some(ip) = self.client_ip_address {
            usuario["client_ip_address"] = json!(ip);
        }
        for (campo, valor) in [
            ("fbp", &self.fbp),
            ("fbc", &self.fbc),
            ("client_user_agent", &self.client_user_agent),
        ] {
            if let Some(v) = valor {
                usuario[campo] = json!(v);
            }
        }
        serde_json::to_vec(&json!({"data": [{
            "event_name": self.event_name,
            "event_id": self.event_id,
            "event_time": segundos,
            "action_source": "website",
            "user_data": usuario,
        }]}))
        .ok()
    }
}

/// El trabajador usa este adaptador solo para Lead y CompleteRegistration.
pub struct ConversionesMeta<C, A> {
    campanas: Arc<C>,
    anuncios: Arc<A>,
    cliente: ClienteHttp,
    base: String,
    secreto_ref: String,
    token: String,
}

impl<C: LeerDestinoConversion, A: LeerDestinoMeta> ConversionesMeta<C, A> {
    /// Recibe el simulador y su credencial de prueba desde la composición de la API.
    pub fn nuevo(
        campanas: Arc<C>,
        anuncios: Arc<A>,
        cliente: ClienteHttp,
        base: String,
        secreto_ref: String,
        token: String,
    ) -> Self {
        Self {
            campanas,
            anuncios,
            cliente,
            base,
            secreto_ref,
            token,
        }
    }

    /// Resuelve campaña e integración dentro de la empresa de la fila, sin reservar conexiones durante la entrega.
    async fn destino(&self, fila: &SalidaTomada, evento: &Conversion) -> Result<String, FinDeSalida> {
        let destino = self
            .campanas
            .destino_conversion(fila.empresa, CampanaId::desde(evento.campana))
            .await
            .map_err(|_| reintentar("campana"))?
            .ok_or_else(|| descartar("sin_destino"))?;
        if evento.cuenta.is_some_and(|cuenta| cuenta != destino.cuenta)
            || evento.pixel.is_some_and(|pixel| pixel != destino.pixel)
        {
            return Err(descartar("destino_cambiado"));
        }
        let pixel = RecursoId::desde(destino.pixel);
        let meta = self
            .anuncios
            .destino_meta(fila.empresa, CuentaAnunciosId::desde(destino.cuenta), Some(pixel))
            .await
            .map_err(|_| reintentar("anuncios"))?
            .ok_or_else(|| reintentar("sin_integracion"))?;
        if meta.pixel != pixel || meta.id_meta.is_empty() || !meta.id_meta.bytes().all(|b| b.is_ascii_digit())
        {
            return Err(descartar("pixel_invalido"));
        }
        if meta.secreto_ref != self.secreto_ref || self.secreto_ref.is_empty() || self.token.is_empty() {
            return Err(reintentar("sin_credencial"));
        }
        Ok(meta.id_meta)
    }

    /// Acepta solo el acuse de un evento de la API simulada. Una respuesta incierta repite el mismo identificador.
    async fn enviar(&self, pixel: &str, cuerpo: Vec<u8>) -> FinDeSalida {
        let base = self.base.trim_end_matches('/');
        let direccion = base
            .strip_prefix("http://")
            .and_then(|v| v.parse::<SocketAddr>().ok());
        if !direccion.is_some_and(|d| d.ip().is_loopback()) {
            return descartar("simulador_invalido");
        }
        let url = format!("{base}/{pixel}/events");
        let autorizacion = format!("Bearer {}", self.token);
        let Ok(respuesta) = self
            .cliente
            .post_json(&url, &[("authorization", &autorizacion)], cuerpo)
            .await
        else {
            return reintentar("conexion_meta");
        };
        if (200..300).contains(&respuesta.estado)
            && serde_json::from_slice::<Recibo>(&respuesta.cuerpo).is_ok_and(|r| r.events_received == 1)
        {
            return FinDeSalida::Hecho {
                contenido_sin_datos: "{}".into(),
            };
        }
        reintentar("sin_acuse_meta")
    }
}

/// Los errores definitivos se guardan como motivos fijos y borran el contenido de la cola.
fn descartar(motivo: &'static str) -> FinDeSalida {
    FinDeSalida::Imposible {
        motivo,
        contenido_sin_datos: "{}".into(),
    }
}

/// El trabajador decide la espera y el tope sin recibir mensajes externos ni credenciales.
fn reintentar(motivo: &'static str) -> FinDeSalida {
    FinDeSalida::Reintentar { motivo }
}

impl<C: LeerDestinoConversion, A: LeerDestinoMeta> ProcesadorDeSalida for ConversionesMeta<C, A> {
    /// Deja registro_completo para RecuperarRegistros.
    fn tipos(&self) -> &'static [TipoSalida] {
        &[TipoSalida::MetaLead, TipoSalida::MetaRegistroCompleto]
    }

    /// Valida antes de abrir el pedido y devuelve el resultado al trabajador de la cola.
    async fn procesar(&self, fila: &SalidaTomada) -> FinDeSalida {
        let Some(evento) = Conversion::leer(fila) else {
            return descartar("conversion_invalida");
        };
        let Some(cuerpo) = evento.cuerpo(fila) else {
            return descartar("conversion_invalida");
        };
        match self.destino(fila, &evento).await {
            Ok(pixel) => self.enviar(&pixel, cuerpo).await,
            Err(fin) => fin,
        }
    }

    /// El trabajador borra incluso los hashes y los identificadores al agotar los intentos.
    fn sin_datos(&self, _: &SalidaTomada) -> String {
        "{}".into()
    }
}
