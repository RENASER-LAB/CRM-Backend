//! Adaptador de la lectura de pedidos: implementa [`LeerPedidos`] con [`ia_api::ConsultaTrabajosIa`], la consulta de la cola
//! de trabajos de IA. Traduce estados y motivos y solo deja ver los trabajos que son pedidos de publicación (los que
//! [`crate::ColaPedidosIa`] encola con la tarea de texto). Lo conecta `apps/api`; lo usa `ServicioConsultasPedidos`.

use ia_api::{ConsultaTrabajosIa, EstadoDeTrabajo, MotivoFallo as MotivoIa, Tarea, TrabajoId, VistaTrabajo};
use kernel::{EmpresaId, ErrorAlmacen, MarcaId};
use publicaciones_application::ports::outbound::{EstadoDePedido, LeerPedidos, MotivoFallo, PedidoVista};
use publicaciones_application::use_cases::EntradaTrabajo;
use uuid::Uuid;

/// La lectura de pedidos sobre una [`ConsultaTrabajosIa`].
#[derive(Clone)]
pub struct PedidosDeIa<C> {
    consulta: C,
}

impl<C> PedidosDeIa<C> {
    /// Envuelve la consulta de IA que arma `apps/api`.
    pub fn nuevo(consulta: C) -> Self {
        Self { consulta }
    }
}

/// El motivo de la cola de IA como lo cuenta publicaciones.
const fn motivo_de(m: MotivoIa) -> MotivoFallo {
    match m {
        MotivoIa::SinSesion => MotivoFallo::SinSesion,
        MotivoIa::SesionVencida => MotivoFallo::SesionVencida,
        MotivoIa::LimitePlan => MotivoFallo::LimitePlan,
        MotivoIa::ModeloNoDisponible => MotivoFallo::ModeloNoDisponible,
        MotivoIa::Tiempo => MotivoFallo::Tiempo,
        MotivoIa::Otro => MotivoFallo::Otro,
    }
}

/// La vista del trabajo como pedido, con la marca que sacó de su entrada. La publicación solo se da al terminar (el trabajo guarda su id como referencia desde que
/// se encola, pero hasta que termina no existe por aprobar).
fn pedido_de(v: VistaTrabajo, marca: MarcaId) -> PedidoVista {
    let estado = match v.estado {
        EstadoDeTrabajo::EnCola => EstadoDePedido::EnCola,
        EstadoDeTrabajo::EnCurso => EstadoDePedido::EnCurso,
        EstadoDeTrabajo::EsperaCupo => EstadoDePedido::EsperaCupo,
        EstadoDeTrabajo::Terminado => EstadoDePedido::Terminado,
        EstadoDeTrabajo::Fallido => EstadoDePedido::Fallido,
        EstadoDeTrabajo::Cancelado => EstadoDePedido::Cancelado,
    };
    PedidoVista {
        trabajo: v.id.valor(),
        marca,
        estado,
        vuelve_en: (estado == EstadoDePedido::EsperaCupo)
            .then_some(v.vuelve_en)
            .flatten(),
        publicacion: (estado == EstadoDePedido::Terminado).then_some(v.referencia),
        motivo: (estado == EstadoDePedido::Fallido)
            .then_some(v.motivo)
            .flatten()
            .map(motivo_de),
        creado_en: v.creado_en,
    }
}

impl<C: ConsultaTrabajosIa> LeerPedidos for PedidosDeIa<C> {
    /// Pregunta a IA por el trabajo con [`ConsultaTrabajosIa::ver`]; uno que no es de la tarea de texto (no es un pedido de
    /// publicación) se trata como inexistente. La marca sale de la entrada que escribió este mismo módulo
    /// ([`EntradaTrabajo`]); una entrada que no se puede leer es un error interno que no repite su contenido.
    async fn pedido(&self, empresa: EmpresaId, trabajo: Uuid) -> Result<Option<PedidoVista>, ErrorAlmacen> {
        let Some(v) = self
            .consulta
            .ver(empresa, TrabajoId::desde(trabajo))
            .await?
            .filter(|v| v.tarea == Tarea::Texto)
        else {
            return Ok(None);
        };
        let entrada: EntradaTrabajo = serde_json::from_str(&v.entrada)
            .map_err(|_| ErrorAlmacen::Interno("la entrada del pedido no se puede leer".into()))?;
        Ok(Some(pedido_de(v, MarcaId::desde(entrada.marca))))
    }
}
