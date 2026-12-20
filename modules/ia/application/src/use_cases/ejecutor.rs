//! El ejecutor de IA: implementa `ia_api::ServicioIa`. Para cada pedido elige la ruta ([`ia_domain::elegir_ruta`]), toma el
//! turno de la conexión, llama al proveedor, anota la ejecución y su llamada, y si el proveedor dice «sin cupo» o «sesión
//! vencida» deja la conexión en ese estado. Nunca pasa solo a una conexión de pago: el respaldo entra solo si está activo.
//! Mientras espera al proveedor no hay ninguna transacción abierta (ARCH-06).

use super::embeber::VolverVectores;
use super::rutas::{error_sin_ruta, rutas_del_dominio};
use crate::ports::outbound::{
    CambioConexion, CierreEjecucion, EjecucionId, GuardarConexion, GuardarEjecucion, LeerRutas,
    NuevaEjecucion, Reloj, ResultadoEjecucion, TurnosDeConexion,
};
use crate::ports::proveedores::{
    Destino, ErrorProveedor, ProveedorEmbeddings, ProveedorImagen, ProveedorTexto,
};
use ia_api::{
    ConsultaRutasIa, Consumo, ErrorIa, ImagenGenerada, PedidoImagen, PedidoTexto, RespuestaTexto, ServicioIa,
    Tarea,
};
use ia_domain::{
    Conexion, Disponibilidad, ESPERA_SIN_CUPO_POR_DEFECTO, EstadoConexion, MotivoFallo, Ruta, TareaIa,
    elegir_ruta,
};
use kernel::{EmpresaId, ErrorAlmacen, MarcaId};
use std::future::Future;
use std::sync::Arc;

/// Cuántas rutas se prueban en un pedido como máximo: la principal y su respaldo.
const MAX_RUTAS_POR_PEDIDO: usize = 2;
/// Cuántas veces se vuelve a elegir si, mientras se esperaba el turno, la conexión elegida dejó de servir.
const MAX_ESPERAS_DE_TURNO: usize = 3;

/// Lo que dejó un intento con una ruta: seguir con la siguiente (la conexión quedó sin cupo o vencida) o terminar.
enum Intento<T> {
    Seguir(ErrorIa),
    Fin(Result<T, ErrorIa>),
}

/// Los puertos que usa el ejecutor, todos genéricos (DIP): leer rutas, guardar conexiones y ejecuciones, turnos, los dos
/// proveedores y el reloj.
pub struct EjecutorIa<L, C, E, T, PT, PI, R> {
    rutas: L,
    conexiones: C,
    ejecuciones: E,
    turnos: T,
    texto: PT,
    imagen: PI,
    reloj: R,
}

impl<L, C, E, T, PT, PI, R> EjecutorIa<L, C, E, T, PT, PI, R>
where
    L: LeerRutas,
    C: GuardarConexion,
    E: GuardarEjecucion,
    T: TurnosDeConexion,
    PT: ProveedorTexto,
    PI: ProveedorImagen,
    R: Reloj,
{
    /// Arma el ejecutor con sus puertos. `apps/api` le pasa los adaptadores de `ia-outbound`.
    pub fn nuevo(
        rutas: L,
        conexiones: C,
        ejecuciones: E,
        turnos: T,
        texto: PT,
        imagen: PI,
        reloj: R,
    ) -> Self {
        Self {
            rutas,
            conexiones,
            ejecuciones,
            turnos,
            texto,
            imagen,
            reloj,
        }
    }

    /// Lee las rutas de la tarea y elige la que se usa ahora con [`elegir_ruta`]. Si no hay, dice por qué.
    async fn elegir(
        &self,
        empresa: EmpresaId,
        tarea: TareaIa,
        marca: Option<MarcaId>,
    ) -> Result<Ruta, ErrorIa> {
        let vistas = self.rutas.rutas(empresa, tarea, marca).await?;
        let rutas = rutas_del_dominio(vistas)?;
        elegir_ruta(&rutas, marca, self.reloj.ahora())
            .cloned()
            .map_err(error_sin_ruta)
    }

    /// Elige la ruta y toma el turno de su conexión. Como esperar el turno puede tardar (la llamada anterior pudo dejar la
    /// conexión sin cupo), al tenerlo vuelve a elegir: si ya no es la misma conexión, suelta el turno y empieza de nuevo.
    async fn elegir_con_turno(
        &self,
        empresa: EmpresaId,
        tarea: TareaIa,
        marca: Option<MarcaId>,
    ) -> Result<(Ruta, T::Turno), ErrorIa> {
        for _ in 0..MAX_ESPERAS_DE_TURNO {
            let primera = self.elegir(empresa, tarea, marca).await?;
            let turno = self.turnos.tomar(primera.conexion().id()).await;
            let vigente = self.elegir(empresa, tarea, marca).await?;
            if vigente.conexion().id() == primera.conexion().id() {
                return Ok((vigente, turno));
            }
        }
        Err(ErrorIa::Almacen(ErrorAlmacen::NoDisponible))
    }

    /// El ciclo común de texto, juicio e imagen: por cada ruta posible (principal y respaldo) elige con turno, llama con
    /// `llamar` y registra. Si la conexión quedó sin cupo o vencida y hay respaldo activo, sigue con él; si no, devuelve el
    /// error de la última ruta.
    async fn ejecutar<V, F, Fut>(
        &self,
        empresa: EmpresaId,
        tarea: TareaIa,
        marca: Option<MarcaId>,
        llamar: F,
    ) -> Result<(V, Consumo), ErrorIa>
    where
        F: Fn(Destino) -> Fut,
        Fut: Future<Output = Result<(V, Consumo), ErrorProveedor>> + Send,
    {
        let mut ultimo = ErrorIa::SinRuta;
        for _ in 0..MAX_RUTAS_POR_PEDIDO {
            let (ruta, turno) = self.elegir_con_turno(empresa, tarea, marca).await?;
            let intento = self.intentar(empresa, tarea, &ruta, &llamar).await;
            drop(turno);
            match intento {
                Intento::Fin(resultado) => return resultado,
                Intento::Seguir(error) => ultimo = error,
            }
        }
        Err(ultimo)
    }

    /// Un intento con una ruta, con el turno de su conexión ya tomado: abre la ejecución, llama, la cierra con su consumo y
    /// su llamada, y ajusta la conexión según lo que dijo el proveedor.
    async fn intentar<V, F, Fut>(
        &self,
        empresa: EmpresaId,
        tarea: TareaIa,
        ruta: &Ruta,
        llamar: &F,
    ) -> Intento<(V, Consumo)>
    where
        F: Fn(Destino) -> Fut,
        Fut: Future<Output = Result<(V, Consumo), ErrorProveedor>> + Send,
    {
        let conexion = ruta.conexion();
        // El adaptador de vectores solo habla con OpenAI (025, Q1). Nunca le pasamos la clave de otro proveedor.
        if tarea == TareaIa::Embeddings && conexion.proveedor() != ia_domain::Proveedor::Openai {
            return Intento::Fin(Err(ErrorIa::SinRuta));
        }
        let Some(secreto) = conexion.secreto_ref() else {
            // La ruta elegida es de una conexión activa, que por dominio tiene secreto: no debería pasar.
            return Intento::Fin(Err(ErrorIa::Almacen(ErrorAlmacen::Interno(
                "conexión de IA elegida sin referencia de secreto".into(),
            ))));
        };
        let destino = Destino {
            modelo: ruta.modelo().to_owned(),
            referencia_secreto: secreto.to_owned(),
        };
        let nueva = NuevaEjecucion {
            conexion: conexion.id(),
            agente: tarea.como_texto(),
            modelo: ruta.modelo().to_owned(),
            iniciada_en: self.reloj.ahora(),
        };
        let ejecucion = match self.ejecuciones.abrir(empresa, &nueva).await {
            Ok(id) => id,
            Err(e) => return Intento::Fin(Err(e.into())),
        };
        let resultado = llamar(destino).await;
        let ahora = self.reloj.ahora();
        match resultado {
            Ok((valor, consumo)) => {
                let costo = conexion
                    .metodo()
                    .cobra_por_uso()
                    .then_some(consumo.costo_usd)
                    .flatten();
                self.cerrar(
                    empresa,
                    ejecucion,
                    tarea,
                    ResultadoEjecucion::Terminada,
                    &consumo,
                    costo,
                )
                .await;
                if matches!(
                    conexion.disponibilidad(ahora),
                    Disponibilidad::Libre { recupera_cupo: true }
                ) {
                    self.cambiar(empresa, conexion.clone(), Conexion::recuperar_cupo)
                        .await;
                }
                Intento::Fin(Ok((
                    valor,
                    Consumo {
                        costo_usd: costo,
                        ..consumo
                    },
                )))
            }
            Err(error) => {
                let motivo = motivo_de(&error);
                self.cerrar(
                    empresa,
                    ejecucion,
                    tarea,
                    ResultadoEjecucion::Fallida(motivo),
                    &Consumo::default(),
                    None,
                )
                .await;
                self.despues_del_error(empresa, conexion, error).await
            }
        }
    }

    /// Qué hacer con la conexión tras un error del proveedor. Sin cupo: queda sin cupo hasta la hora que dijo (o una hora
    /// por defecto) y el error lleva esa hora. Sesión vencida: queda vencida. En ambos casos se sigue con la siguiente
    /// ruta (que `elegir_ruta` solo da si está activa). Los demás errores no tocan la conexión.
    async fn despues_del_error<V>(
        &self,
        empresa: EmpresaId,
        conexion: &Conexion,
        error: ErrorProveedor,
    ) -> Intento<V> {
        match error {
            ErrorProveedor::SinCupo { vuelve_en } => {
                let hasta = vuelve_en.unwrap_or_else(|| self.reloj.ahora() + ESPERA_SIN_CUPO_POR_DEFECTO);
                self.cambiar(empresa, conexion.clone(), |c| c.quedar_sin_cupo(hasta))
                    .await;
                Intento::Seguir(ErrorIa::SinCupo {
                    vuelve_en: Some(hasta),
                })
            }
            ErrorProveedor::SesionVencida => {
                self.cambiar(empresa, conexion.clone(), Conexion::vencer).await;
                Intento::Seguir(ErrorIa::SesionVencida)
            }
            otro => Intento::Fin(Err(otro.into())),
        }
    }

    /// Cierra la ejecución con su resultado y consumo. Si no se puede anotar, lo dice en las trazas y sigue: perder la
    /// respuesta de una imagen que ya se pagó sería peor que perder su renglón.
    async fn cerrar(
        &self,
        empresa: EmpresaId,
        ejecucion: EjecucionId,
        tarea: TareaIa,
        resultado: ResultadoEjecucion,
        consumo: &Consumo,
        costo_usd: Option<f64>,
    ) {
        let cierre = CierreEjecucion {
            resultado,
            tokens_entrada: consumo.tokens_entrada,
            tokens_salida: consumo.tokens_salida,
            costo_usd,
            terminada_en: self.reloj.ahora(),
            herramienta: herramienta_de(tarea),
        };
        if let Err(e) = self.ejecuciones.cerrar(empresa, ejecucion, &cierre).await {
            tracing::error!(ejecucion = %ejecucion.0, error = %e, "no se pudo cerrar la ejecución de IA");
        }
    }

    /// Cambia el estado de la conexión con el método de dominio `cambio` y lo guarda (con auditoría) solo si nadie la
    /// cambió antes. Si el dominio no permite el cambio o la base falla, lo dice en las trazas: la respuesta al que pidió
    /// no depende de eso.
    async fn cambiar(
        &self,
        empresa: EmpresaId,
        mut conexion: Conexion,
        cambio: impl FnOnce(&mut Conexion) -> Result<(), ia_domain::ErrorConexion>,
    ) {
        let antes: EstadoConexion = conexion.estado();
        if let Err(e) = cambio(&mut conexion) {
            tracing::warn!(conexion = %conexion.id().valor(), error = %e, "cambio de estado de conexión no permitido");
            return;
        }
        let cambio = CambioConexion {
            conexion: conexion.id(),
            antes,
            despues: conexion.estado(),
            cupo_vuelve_en: conexion.cupo_vuelve_en(),
        };
        match self.conexiones.cambiar_estado(empresa, cambio).await {
            Ok(true) => {}
            Ok(false) => {
                tracing::warn!(conexion = %cambio.conexion.valor(), "la conexión ya había cambiado de estado");
            }
            Err(e) => {
                tracing::error!(conexion = %cambio.conexion.valor(), error = %e, "no se pudo guardar el estado de la conexión");
            }
        }
    }
}

impl<L, C, E, T, PT, PI, R> EjecutorIa<L, C, E, T, PT, PI, R>
where
    L: LeerRutas,
    C: GuardarConexion,
    E: GuardarEjecucion,
    T: TurnosDeConexion,
    PT: ProveedorTexto,
    PI: ProveedorImagen,
    R: Reloj,
{
    /// Vuelve vectores `textos` con la ruta `embeddings` de la empresa (la de la marca o la común) y `proveedor`, por el
    /// mismo ciclo que el texto y la imagen ([`EjecutorIa::ejecutar`]: turno, ejecución, llamada y estado de la conexión;
    /// el respaldo solo si está activo). Devuelve el modelo con que se calcularon y un vector por texto. El proveedor se
    /// pasa en cada llamada para no cambiar cómo se arma el ejecutor. Lo usan la búsqueda por similitud y el trabajador de
    /// vectores (spec 025).
    pub async fn embeber<PE: ProveedorEmbeddings>(
        &self,
        proveedor: &PE,
        empresa: EmpresaId,
        marca: Option<MarcaId>,
        textos: &[String],
    ) -> Result<(String, Vec<ia_domain::Embedding>), ErrorIa> {
        let (resultado, _consumo) = self
            .ejecutar(empresa, TareaIa::Embeddings, marca, |destino| async move {
                let r = proveedor.embeber(&destino, textos).await?;
                if r.vectores.len() != textos.len() {
                    return Err(ErrorProveedor::SalidaInvalida);
                }
                Ok(((destino.modelo, r.vectores), r.consumo))
            })
            .await?;
        Ok(resultado)
    }
}

/// El ejecutor de IA con un proveedor de embeddings: implementa [`VolverVectores`] con [`EjecutorIa::embeber`]. Lo arma
/// `apps/api` para la búsqueda por similitud y el trabajador de vectores (spec 025).
pub struct VectoresDelEjecutor<X, PE> {
    ejecutor: X,
    proveedor: PE,
}

impl<X, PE> VectoresDelEjecutor<X, PE> {
    /// Une el ejecutor (compartido) con el proveedor de embeddings.
    pub fn nuevo(ejecutor: X, proveedor: PE) -> Self {
        Self { ejecutor, proveedor }
    }
}

impl<L, C, E, T, PT, PI, R, PE> VolverVectores
    for VectoresDelEjecutor<Arc<EjecutorIa<L, C, E, T, PT, PI, R>>, PE>
where
    L: LeerRutas,
    C: GuardarConexion,
    E: GuardarEjecucion,
    T: TurnosDeConexion,
    PT: ProveedorTexto,
    PI: ProveedorImagen,
    R: Reloj,
    PE: ProveedorEmbeddings,
{
    /// Llama a [`EjecutorIa::embeber`] con el proveedor de embeddings.
    async fn vectores(
        &self,
        empresa: EmpresaId,
        marca: Option<MarcaId>,
        textos: &[String],
    ) -> Result<(String, Vec<ia_domain::Embedding>), ErrorIa> {
        self.ejecutor
            .embeber(&self.proveedor, empresa, marca, textos)
            .await
    }
}

/// El motivo con que se anota una ejecución que falló, según lo que dijo el proveedor.
const fn motivo_de(error: &ErrorProveedor) -> MotivoFallo {
    match error {
        ErrorProveedor::SinCupo { .. } => MotivoFallo::LimitePlan,
        ErrorProveedor::SesionVencida => MotivoFallo::SesionVencida,
        ErrorProveedor::Tiempo => MotivoFallo::Tiempo,
        ErrorProveedor::Proveedor | ErrorProveedor::SalidaInvalida => MotivoFallo::Otro,
    }
}

/// Cómo se llama la llamada al modelo en `ia_llamadas.herramienta`.
const fn herramienta_de(tarea: TareaIa) -> &'static str {
    match tarea {
        TareaIa::Imagen => "modelo_imagen",
        TareaIa::Analisis => "modelo_analisis",
        TareaIa::Embeddings => "modelo_embeddings",
        _ => "modelo_texto",
    }
}

impl<L, C, E, T, PT, PI, R> ServicioIa for EjecutorIa<L, C, E, T, PT, PI, R>
where
    L: LeerRutas,
    C: GuardarConexion,
    E: GuardarEjecucion,
    T: TurnosDeConexion,
    PT: ProveedorTexto,
    PI: ProveedorImagen,
    R: Reloj,
{
    /// Texto, o juicio con visión si `pedido.tarea` es `Analisis`; una tarea de imagen aquí no tiene ruta. Usa
    /// [`EjecutorIa::ejecutar`] con [`ProveedorTexto::texto`].
    async fn texto(&self, empresa: EmpresaId, pedido: PedidoTexto) -> Result<RespuestaTexto, ErrorIa> {
        let tarea = match pedido.tarea {
            Tarea::Texto => TareaIa::Texto,
            Tarea::Analisis => TareaIa::Analisis,
            Tarea::Imagen => return Err(ErrorIa::SinRuta),
        };
        let (texto, consumo) = self
            .ejecutar(empresa, tarea, pedido.marca, |destino| {
                let (proveedor, pedido) = (&self.texto, &pedido);
                async move {
                    let r = proveedor.texto(&destino, pedido).await?;
                    Ok((r.texto, r.consumo))
                }
            })
            .await?;
        Ok(RespuestaTexto { texto, consumo })
    }

    /// Genera una imagen PNG con [`EjecutorIa::ejecutar`] y [`ProveedorImagen::imagen`].
    async fn imagen(&self, empresa: EmpresaId, pedido: PedidoImagen) -> Result<ImagenGenerada, ErrorIa> {
        let (png, consumo) = self
            .ejecutar(empresa, TareaIa::Imagen, pedido.marca, |destino| {
                let (proveedor, pedido) = (&self.imagen, &pedido);
                async move {
                    let r = proveedor.imagen(&destino, pedido).await?;
                    Ok((r.png, r.consumo))
                }
            })
            .await?;
        Ok(ImagenGenerada { png, consumo })
    }
}

impl<L, C, E, T, PT, PI, R> ConsultaRutasIa for EjecutorIa<L, C, E, T, PT, PI, R>
where
    L: LeerRutas,
    C: GuardarConexion,
    E: GuardarEjecucion,
    T: TurnosDeConexion,
    PT: ProveedorTexto,
    PI: ProveedorImagen,
    R: Reloj,
{
    /// Elige la ruta con [`EjecutorIa::elegir`], igual que un pedido real pero sin llamar a nadie: hay ruta si se eligió una
    /// o si la que hay está sin cupo o con la sesión vencida; no la hay solo con [`ErrorIa::SinRuta`]. Un fallo del almacén
    /// se devuelve tal cual.
    async fn tiene_ruta(
        &self,
        empresa: EmpresaId,
        marca: Option<MarcaId>,
        tarea: Tarea,
    ) -> Result<bool, ErrorAlmacen> {
        let tarea = match tarea {
            Tarea::Texto => TareaIa::Texto,
            Tarea::Imagen => TareaIa::Imagen,
            Tarea::Analisis => TareaIa::Analisis,
        };
        match self.elegir(empresa, tarea, marca).await {
            Err(ErrorIa::SinRuta) => Ok(false),
            Err(ErrorIa::Almacen(e)) => Err(e),
            Ok(_) | Err(_) => Ok(true),
        }
    }
}
