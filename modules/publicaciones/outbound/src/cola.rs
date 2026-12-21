//! Adaptador de la cola de pedidos: implementa [`ColaPedidos`] con [`ia_api::ColaIa`], la cola de trabajos de IA
//! (`ia_trabajos`) y su [`VincularPublicacion`]. Traduce ids y motivos; la idempotencia por clave, el arriendo y el candado por intento son de IA. Lo
//! conecta `apps/api` (T9); lo usan `pedir_publicacion` y `procesar_siguiente`.

use ia_api::{
    ColaIa, ErrorVincular, MotivoFallo as MotivoIa, NuevoTrabajo, Tarea, TrabajoId, TrabajoTomado,
    VincularPublicacion,
};
use kernel::ErrorAlmacen;
use publicaciones_application::ports::outbound::{ColaPedidos, MotivoFallo, NuevoPedido, TrabajoPedido};
use time::OffsetDateTime;
use uuid::Uuid;

/// La cola de pedidos sobre una [`ColaIa`].
#[derive(Clone)]
pub struct ColaPedidosIa<C> {
    cola: C,
}

impl<C> ColaPedidosIa<C> {
    /// Envuelve la cola de IA que arma `apps/api`.
    pub fn nuevo(cola: C) -> Self {
        Self { cola }
    }
}

/// El trabajo del arnés como lo entiende la cola de IA (para cerrarlo con su intento).
fn tomado(t: &TrabajoPedido) -> TrabajoTomado {
    TrabajoTomado {
        id: TrabajoId::desde(t.id),
        empresa: t.empresa,
        entrada: t.entrada.clone(),
        intento: t.intento,
    }
}

/// El motivo del arnés como lo guarda la cola de IA.
fn motivo_de_ia(m: MotivoFallo) -> MotivoIa {
    match m {
        MotivoFallo::SinSesion => MotivoIa::SinSesion,
        MotivoFallo::SesionVencida => MotivoIa::SesionVencida,
        MotivoFallo::LimitePlan => MotivoIa::LimitePlan,
        MotivoFallo::ModeloNoDisponible => MotivoIa::ModeloNoDisponible,
        MotivoFallo::Tiempo => MotivoIa::Tiempo,
        MotivoFallo::Otro => MotivoIa::Otro,
    }
}

impl<C: ColaIa + VincularPublicacion> ColaPedidos for ColaPedidosIa<C> {
    /// Encola con la tarea «texto» (el trabajo de publicación empieza redactando); la clave lo hace idempotente.
    async fn encolar(&self, pedido: NuevoPedido) -> Result<Uuid, ErrorAlmacen> {
        self.cola
            .encolar(NuevoTrabajo {
                empresa: pedido.empresa,
                tarea: Tarea::Texto,
                clave: pedido.clave,
                entrada: pedido.entrada,
            })
            .await
            .map(TrabajoId::valor)
    }

    /// Toma el siguiente trabajo listo, con su intento.
    async fn tomar_siguiente(&self) -> Result<Option<TrabajoPedido>, ErrorAlmacen> {
        Ok(self.cola.tomar_siguiente().await?.map(|t| TrabajoPedido {
            id: t.id.valor(),
            empresa: t.empresa,
            entrada: t.entrada,
            intento: t.intento,
        }))
    }

    /// Conecta el trabajo con su publicación con [`VincularPublicacion::vincular_publicacion`]: IA llena su columna, publicaciones
    /// no toca la tabla. Que el trabajo ya no exista, tenga otra publicación o que la publicación no exista es un error interno
    /// (no se arregla repitiendo); el almacén caído se devuelve tal cual para que el trabajo se reintente.
    async fn vincular(&self, trabajo: &TrabajoPedido, publicacion: Uuid) -> Result<(), ErrorAlmacen> {
        match self
            .cola
            .vincular_publicacion(trabajo.empresa, TrabajoId::desde(trabajo.id), publicacion)
            .await
        {
            Ok(()) => Ok(()),
            Err(ErrorVincular::Almacen(e)) => Err(e),
            Err(otro) => Err(ErrorAlmacen::Interno(format!(
                "no se pudo conectar el trabajo con su publicación: {otro}"
            ))),
        }
    }

    /// Cierra como terminado con su resultado.
    async fn terminar(&self, trabajo: &TrabajoPedido, resultado: String) -> Result<(), ErrorAlmacen> {
        self.cola.terminar(&tomado(trabajo), resultado).await
    }

    /// Cierra como fallido con su motivo.
    async fn fallar(&self, trabajo: &TrabajoPedido, motivo: MotivoFallo) -> Result<(), ErrorAlmacen> {
        self.cola.fallar(&tomado(trabajo), motivo_de_ia(motivo)).await
    }

    /// Lo deja esperando cupo hasta `hasta`.
    async fn esperar_cupo(&self, trabajo: &TrabajoPedido, hasta: OffsetDateTime) -> Result<(), ErrorAlmacen> {
        self.cola.esperar_cupo(&tomado(trabajo), hasta).await
    }
}
