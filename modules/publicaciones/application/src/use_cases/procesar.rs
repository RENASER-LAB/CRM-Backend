//! El trabajador del agente: toma un pedido de la cola, vuelve a comprobar que quien lo hizo todavía puede, produce la
//! publicación con [`ProducirPublicacion`] y cierra el trabajo según el resultado: terminado, fallido o esperando cupo. La
//! IA actúa en nombre de quien pidió y nunca con más permiso que él (plan §7). El cupo agotado no gasta ni pasa a otra
//! conexión: el trabajo espera y se avisa a Coordinación. Lo llama el trabajador supervisado de `publicaciones-inbound`
//! (T9) en un ciclo; usa los puertos de cola, actores, avisos y reloj.

use super::entrada::{EntradaTrabajo, VERSION_ENTRADA};
use super::error::ErrorProducir;
use super::productor::{Producida, ProducirPublicacion};
use crate::ports::outbound::{
    AvisarCoordinacion, ColaPedidos, EstadoDeEmpresa, MotivoAviso, MotivoFallo, Reloj, ResolverActor,
    TrabajoPedido,
};
use kernel::{Acceso, ErrorAlmacen, Permiso};
use serde_json::json;
use std::time::Duration;
use time::OffsetDateTime;
use uuid::Uuid;

/// Cuántas veces puede esperar cupo un mismo trabajo antes de darse por vencido (requisito 7: nunca reintenta sin límite).
/// Con la espera mínima por defecto de una hora son al menos 24 horas de espera en total. Se cambia con
/// [`Procesador::con_tope_de_esperas`].
pub const TOPE_DE_ESPERAS_POR_DEFECTO: u16 = 24;

/// Qué pasó con el trabajo que se tomó.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ResultadoProcesar {
    /// No había nada que hacer.
    SinTrabajo,
    /// La publicación quedó por aprobar.
    Terminado { publicacion: Uuid },
    /// Se acabó el cupo: el trabajo vuelve a la cola a esa hora.
    EsperaCupo { hasta: OffsetDateTime },
    /// Quien pidió ya no puede pedir publicaciones: el trabajo se cerró como fallido y no se produjo nada.
    Negado,
    /// El trabajo falló con este motivo (para las trazas del trabajador).
    Fallido { motivo: String },
}

/// El trabajador de la cola. Se arma una vez y se llama [`Procesador::procesar_siguiente`] en cada vuelta.
pub struct Procesador<C, A, E, V, P, R> {
    cola: C,
    actores: A,
    empresas: E,
    avisos: V,
    productor: P,
    reloj: R,
    espera_sin_hora: Duration,
    tope_de_esperas: u16,
}

impl<C, A, E, V, P, R> Procesador<C, A, E, V, P, R>
where
    C: ColaPedidos,
    A: ResolverActor,
    E: EstadoDeEmpresa,
    V: AvisarCoordinacion,
    P: ProducirPublicacion,
    R: Reloj,
{
    /// Arma el trabajador con la cola, quien reconstruye al actor, el estado de la empresa, el aviso a Coordinación, quien
    /// produce, el reloj y lo menos que espera un trabajo sin cupo: es la espera cuando la conexión no dice cuándo se renueva
    /// y el piso cuando lo dice.
    pub fn nuevo(
        cola: C,
        actores: A,
        empresas: E,
        avisos: V,
        productor: P,
        reloj: R,
        espera_sin_hora: Duration,
    ) -> Self {
        Self {
            cola,
            actores,
            empresas,
            avisos,
            productor,
            reloj,
            espera_sin_hora,
            tope_de_esperas: TOPE_DE_ESPERAS_POR_DEFECTO,
        }
    }

    /// Cambia cuántas veces puede esperar cupo un trabajo (por defecto [`TOPE_DE_ESPERAS_POR_DEFECTO`]). Al pasarlo, el
    /// trabajo falla con el motivo `limite_plan` ([`Self::esperar`]).
    #[must_use]
    pub fn con_tope_de_esperas(mut self, tope: u16) -> Self {
        self.tope_de_esperas = tope;
        self
    }

    /// Toma un trabajo, comprueba otra vez el permiso de quien pidió (con [`kernel::Actor::puede`] y `publicaciones:pedir`; si ya no
    /// puede, falla el trabajo y la negación queda en las trazas), lo produce y lo cierra. Si el almacén no está
    /// disponible no cierra el trabajo: se devuelve el error para que su arriendo venza y la cola lo reintente; un error
    /// interno sí lo cierra como fallido ([`Self::ante_error_del_almacen`]).
    pub async fn procesar_siguiente(&self) -> Result<ResultadoProcesar, ErrorAlmacen> {
        let Some(trabajo) = self.cola.tomar_siguiente().await? else {
            return Ok(ResultadoProcesar::SinTrabajo);
        };
        let Some(entrada) = leer_entrada(&trabajo) else {
            return self
                .fallar(
                    &trabajo,
                    MotivoFallo::Otro,
                    "la entrada del trabajo no se puede leer",
                )
                .await;
        };
        match self.todavia_puede(&trabajo, &entrada).await {
            Ok(true) => {}
            Ok(false) => return self.cerrar_negado(&trabajo).await,
            Err(e) => return self.ante_error_del_almacen(&trabajo, e).await,
        }
        match self.productor.producir(trabajo.empresa, &entrada).await {
            Ok(producida) => self.cerrar_producido(&trabajo, &producida).await,
            Err(ErrorProducir::SinCupo { vuelve_en }) => self.esperar(&trabajo, vuelve_en).await,
            Err(ErrorProducir::SesionVencida) => {
                self.avisar(&trabajo, MotivoAviso::SesionVencida).await;
                self.fallar(
                    &trabajo,
                    MotivoFallo::SesionVencida,
                    "la sesión de la cuenta de IA venció",
                )
                .await
            }
            Err(ErrorProducir::Almacen(e)) => self.ante_error_del_almacen(&trabajo, e).await,
            Err(otro) => {
                let motivo = otro.motivo_de_cola();
                self.fallar(&trabajo, motivo, &otro.to_string()).await
            }
        }
    }

    /// Conecta el trabajo con la publicación que la entrega ya guardó ([`ColaPedidos::vincular`]) y recién entonces lo cierra
    /// como terminado. Si conectar falla por el almacén caído, el trabajo no se cierra y el arriendo vence: el reintento vuelve a
    /// producir, la entrega ve la publicación ya creada y no duplica nada, y conectar es idempotente. Un error interno cierra el
    /// trabajo como fallido ([`Self::ante_error_del_almacen`]).
    async fn cerrar_producido(
        &self,
        trabajo: &TrabajoPedido,
        p: &Producida,
    ) -> Result<ResultadoProcesar, ErrorAlmacen> {
        match self.cola.vincular(trabajo, p.publicacion).await {
            Ok(()) => self.terminar(trabajo, p).await,
            Err(e) => self.ante_error_del_almacen(trabajo, e).await,
        }
    }

    /// Vuelve a armar el actor de quien pidió con sus membresías de hoy y pregunta si todavía puede pedir publicaciones en
    /// esa empresa. Una persona que ya no existe, una empresa suspendida o un rol sin permiso dan `false`.
    async fn todavia_puede(
        &self,
        trabajo: &TrabajoPedido,
        entrada: &EntradaTrabajo,
    ) -> Result<bool, ErrorAlmacen> {
        let actor = self.actores.actor_de(entrada.solicitado_por).await?;
        let activa = self.empresas.esta_activa(trabajo.empresa).await?;
        let (Some(actor), Some(activa)) = (actor, activa) else {
            tracing::info!(
                usuario = %entrada.solicitado_por,
                empresa = %trabajo.empresa.valor(),
                "acceso negado: la persona o la empresa del pedido ya no existen"
            );
            return Ok(false);
        };
        Ok(actor
            .puede(trabajo.empresa, Permiso::PublicacionesPedir, activa)
            .registrar(&actor, Some(trabajo.empresa))
            == Acceso::Permitido)
    }

    /// Qué hacer con un error del almacén. `NoDisponible` es pasajero: se devuelve para que el arriendo venza y la cola
    /// reintente. `Interno` (por ejemplo, un guardado que la base rechaza siempre) no se arregla repitiéndolo, y cada
    /// repetición rehace el trabajo y gasta imágenes: el trabajo se cierra como fallido (motivo «otro»).
    async fn ante_error_del_almacen(
        &self,
        trabajo: &TrabajoPedido,
        e: ErrorAlmacen,
    ) -> Result<ResultadoProcesar, ErrorAlmacen> {
        match e {
            ErrorAlmacen::NoDisponible => Err(e),
            ErrorAlmacen::Interno(detalle) => {
                tracing::error!(trabajo = %trabajo.id, error = %detalle, "falla interna del almacén: el trabajo no se reintenta");
                self.fallar(trabajo, MotivoFallo::Otro, "falla interna del almacén")
                    .await
            }
        }
    }

    /// Cierra como fallido un trabajo cuya persona ya no puede; no se produce nada.
    async fn cerrar_negado(&self, trabajo: &TrabajoPedido) -> Result<ResultadoProcesar, ErrorAlmacen> {
        self.cola.fallar(trabajo, MotivoFallo::Otro).await?;
        Ok(ResultadoProcesar::Negado)
    }

    /// Cierra el trabajo como terminado con su resultado (publicación, formato, láminas, avisos y lo gastado).
    async fn terminar(
        &self,
        trabajo: &TrabajoPedido,
        p: &Producida,
    ) -> Result<ResultadoProcesar, ErrorAlmacen> {
        let resultado = json!({
            "publicacion": p.publicacion,
            "formato": p.formato.como_texto(),
            "laminas": p.laminas,
            "avisos": p.avisos,
            "pasos": p.pasos,
            "imagenes": p.imagenes,
        });
        self.cola.terminar(trabajo, resultado.to_string()).await?;
        Ok(ResultadoProcesar::Terminado {
            publicacion: p.publicacion,
        })
    }

    /// Deja el trabajo esperando cupo y avisa a Coordinación; no hace más llamadas a la IA. La hora es la que dio la
    /// conexión, pero nunca antes de `espera_sin_hora` desde ahora (un `Retry-After` de 0 no puede repetir el pedido cada
    /// pocos segundos). Cada espera es una vuelta más de la cola, y `intento` cuenta todas las veces que se tomó el trabajo
    /// (esperas y abandonos): si ya se tomó más veces que el tope de esperas, falla con `limite_plan` en vez de esperar de nuevo.
    async fn esperar(
        &self,
        trabajo: &TrabajoPedido,
        vuelve_en: Option<OffsetDateTime>,
    ) -> Result<ResultadoProcesar, ErrorAlmacen> {
        if i32::from(trabajo.intento) > i32::from(self.tope_de_esperas) {
            self.avisar(trabajo, MotivoAviso::SinCupo { vuelve_en: None })
                .await;
            return self
                .fallar(
                    trabajo,
                    MotivoFallo::LimitePlan,
                    "el cupo de la cuenta de IA no volvió tras el tope de esperas",
                )
                .await;
        }
        let piso = self.reloj.ahora() + self.espera_sin_hora;
        let hasta = vuelve_en.map_or(piso, |v| v.max(piso));
        self.cola.esperar_cupo(trabajo, hasta).await?;
        self.avisar(
            trabajo,
            MotivoAviso::SinCupo {
                vuelve_en: Some(hasta),
            },
        )
        .await;
        Ok(ResultadoProcesar::EsperaCupo { hasta })
    }

    /// Cierra el trabajo como fallido con el motivo de la cola y deja el motivo en las trazas.
    async fn fallar(
        &self,
        trabajo: &TrabajoPedido,
        motivo: MotivoFallo,
        texto: &str,
    ) -> Result<ResultadoProcesar, ErrorAlmacen> {
        tracing::warn!(trabajo = %trabajo.id, motivo = texto, "el trabajo de publicación falló");
        self.cola.fallar(trabajo, motivo).await?;
        Ok(ResultadoProcesar::Fallido {
            motivo: texto.to_owned(),
        })
    }

    /// Avisa a Coordinación sin esperar: si el aviso falla, el trabajo ya quedó cerrado y solo se deja en las trazas.
    async fn avisar(&self, trabajo: &TrabajoPedido, motivo: MotivoAviso) {
        if let Err(e) = self.avisos.avisar(trabajo.empresa, motivo).await {
            tracing::warn!(trabajo = %trabajo.id, error = %e, "no se pudo avisar a Coordinación");
        }
    }
}

/// Lee la entrada del trabajo; `None` si no es JSON o es de otra versión.
fn leer_entrada(trabajo: &TrabajoPedido) -> Option<EntradaTrabajo> {
    serde_json::from_str::<EntradaTrabajo>(&trabajo.entrada)
        .ok()
        .filter(|e| e.version == VERSION_ENTRADA)
}
