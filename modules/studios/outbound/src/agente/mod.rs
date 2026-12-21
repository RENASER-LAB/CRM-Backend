//! El agente que planea (spec 041, R7 y R13): [`PlanificadorIa`] implementa el puerto [`Planificador`] sobre
//! [`ia_api::ServicioIa`] con la tarea `Texto` y un esquema JSON. La orden, el perfil y las transcripciones viajan como datos
//! en la entrada; las instrucciones salen solo de la skill del modo ([`crate::skills`]). No valida el plan: eso lo hace el
//! caso de uso con `PlanEdicion::comprobar`. Los errores de la IA se traducen a [`ErrorPaso`]. [`entrada`] arma el JSON de
//! entrada con tamaño acotado y [`respuesta`] lee y revisa la forma de la respuesta. `apps/api` lo construye con el
//! `ServicioIa` del módulo de IA.

mod entrada;
mod respuesta;

use crate::skills;
use ia_api::{ErrorIa, PedidoTexto, ServicioIa, Tarea};
use studios_application::ports::outbound::{Encargo, ErrorPaso, Planificador, PropuestaPlan, SkillUsada};

pub use entrada::LimitesEntrada;

/// El esquema JSON que debe cumplir la respuesta del agente (la forma de [`PropuestaPlan`]).
pub(crate) const ESQUEMA_PLAN: &str = r#"{"type":"object","additionalProperties":false,"required":["titulo","con_subtitulos","cortes"],"properties":{"titulo":{"type":"string"},"con_subtitulos":{"type":"boolean"},"cortes":{"type":"array","items":{"type":"object","additionalProperties":false,"required":["material","inicio_ms","fin_ms","es_gancho"],"properties":{"material":{"type":"string"},"inicio_ms":{"type":"integer"},"fin_ms":{"type":"integer"},"es_gancho":{"type":"boolean"}}}}}}"#;

/// El planificador sobre un [`ServicioIa`].
#[derive(Debug, Clone)]
pub struct PlanificadorIa<S> {
    servicio: S,
    limites: LimitesEntrada,
}

impl<S> PlanificadorIa<S> {
    /// Envuelve el servicio de IA que arma `apps/api`, con los límites de tamaño de la entrada.
    pub fn nuevo(servicio: S, limites: LimitesEntrada) -> Self {
        Self { servicio, limites }
    }
}

/// Traduce un error de la IA. Sin cupo, sesión vencida o sin ruta es [`ErrorPaso::SinIa`] (se espera, no se gasta en otra
/// conexión); un tiempo vencido, [`ErrorPaso::Tiempo`]; una salida fuera del esquema, [`ErrorPaso::Invalido`]; el resto,
/// [`ErrorPaso::Servicio`]. El detalle del almacén va a las trazas, no al error.
fn error_del_paso(e: ErrorIa) -> ErrorPaso {
    match e {
        ErrorIa::SinCupo { .. } | ErrorIa::SesionVencida | ErrorIa::SinRuta => ErrorPaso::SinIa,
        ErrorIa::Tiempo => ErrorPaso::Tiempo,
        ErrorIa::SalidaInvalida => ErrorPaso::Invalido("la respuesta de la IA no tiene el formato del plan"),
        ErrorIa::Proveedor => ErrorPaso::Servicio,
        ErrorIa::Almacen(a) => {
            tracing::warn!(error = %a, "el almacén de IA no respondió");
            ErrorPaso::Servicio
        }
    }
}

impl<S: ServicioIa> Planificador for PlanificadorIa<S> {
    /// Pide el plan a la IA: la skill del modo da las instrucciones, [`entrada::armar`] los datos y [`respuesta::leer`] la
    /// propuesta. Anota qué skill y versión se usaron y los tokens gastados.
    async fn planear(&self, encargo: &Encargo) -> Result<PropuestaPlan, ErrorPaso> {
        let skill = skills::para_modo(encargo.modo)?;
        let pedido = PedidoTexto {
            marca: Some(encargo.marca),
            tarea: Tarea::Texto,
            instrucciones: skill.instrucciones,
            entrada: entrada::armar(encargo, &self.limites)?,
            esquema_json: Some(ESQUEMA_PLAN.to_owned()),
            imagenes: Vec::new(),
        };
        let r = self
            .servicio
            .texto(encargo.empresa, pedido)
            .await
            .map_err(error_del_paso)?;
        let plan = respuesta::leer(&r.texto)?;
        Ok(PropuestaPlan {
            titulo: plan.titulo,
            cortes: plan.cortes,
            con_subtitulos: plan.con_subtitulos,
            skill: SkillUsada {
                clave: skill.clave,
                version: skill.version,
            },
            tokens: r.consumo.tokens_entrada.saturating_add(r.consumo.tokens_salida),
        })
    }
}
