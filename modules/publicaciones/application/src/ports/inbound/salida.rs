//! Puertos de entrada de aprobar y publicar (spec 023): los comandos (aprobar, devolver, dejar salir directo, fijar, cancelar y
//! reintentar destinos, cambiar las reglas) y las consultas (la salida de una publicación, el calendario, lo que no salió, las
//! reglas y las métricas). Los handlers dependen de estos traits, nunca de los puertos de salida (ARCH-02). Los implementan
//! `use_cases::salida::ServicioSalida` y `ServicioConsultasSalida`.

use crate::ports::outbound::{DestinoGuardado, SalidaVista};
/// Identificadores y vistas del contrato que los handlers reciben sin importar los puertos de escritura.
pub use crate::ports::outbound::{DestinoId, DestinoVisto, FilaCalendario, MetricaVista, PublicacionId};
use kernel::{Actor, CanalId, EmpresaId, ErrorAlmacen, Limite, MarcaId};
use publicaciones_domain::{Estado, Falta};
/// Las reglas y el motivo de aprobación viajan tal como los da el dominio; el adaptador de entrada los nombra desde aquí.
pub use publicaciones_domain::{MotivoAprobacion, ReglasAprobacion};
/// La red y dónde aparece una pieza en ella, tal como los da el dominio.
pub use publicaciones_domain::{Plataforma, Ubicacion};
use std::future::Future;
use time::OffsetDateTime;

/// Cómo quedó una publicación tras un comando: su estado y sus destinos.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResultadoSalida {
    pub publicacion: PublicacionId,
    pub estado: Estado,
    pub destinos: Vec<DestinoGuardado>,
}

/// Lo que pide quien aprueba (P2-A): otra hora para todos los destinos y los que se quitan. Sin hora, la que ya tenían.
/// `vistos` es lo programado que tenía a la vista: si ya no es eso, no se aprueba.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DatosAprobacion {
    pub programada_para: Option<OffsetDateTime>,
    pub quitar: Vec<DestinoId>,
    pub vistos: Option<Vec<DestinoVisto>>,
}

/// Un destino tal como llega de fuera: el canal y la ubicación como texto (el caso de uso la valida).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DestinoDeEntrada {
    pub canal: CanalId,
    pub ubicacion: String,
}

/// Por qué no se pudo hacer un comando de salida.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ErrorSalida {
    /// La persona no tiene el permiso en esa empresa.
    #[error("sin permiso")]
    SinPermiso,
    /// La empresa no existe o la persona no es de ella: se oculta.
    #[error("la empresa no existe")]
    Oculto,
    /// La publicación (o el destino) no existe en la empresa, o es de una marca que la persona no ve.
    #[error("no existe")]
    NoExiste,
    /// La publicación no está en un estado que lo admite (409 con su estado).
    #[error("la publicación está en «{0}»")]
    EstadoDePublicacion(&'static str),
    /// El destino no está en un estado que lo admite (409 con su estado).
    #[error("el destino está en «{0}»")]
    EstadoDeDestino(&'static str),
    /// Otra decisión llegó antes: gana una (023-R1).
    #[error("la publicación ya fue decidida")]
    YaDecidida,
    #[error("los destinos cambiaron durante la aprobación")]
    DestinosCambiados,
    /// Salir directo no vale: la pieza pasa por Coordinación (P1-A).
    #[error("la publicación necesita la aprobación de Coordinación")]
    RequiereAprobacion(MotivoAprobacion),
    /// La empresa está suspendida: no se programa ni se aprueba.
    #[error("la empresa está suspendida")]
    EmpresaSuspendida,
    /// No puede salir: lo que falta, en palabras de negocio (023-R5).
    #[error("no puede salir")]
    NoPuedeSalir(Vec<Falta>),
    /// Un dato del pedido no sirve.
    #[error("{campo}: {motivo}")]
    Invalido { campo: &'static str, motivo: String },
    #[error(transparent)]
    Almacen(#[from] ErrorAlmacen),
}

/// Los comandos de aprobar y publicar.
pub trait ComandosSalida: Send + Sync {
    /// Coordinación aprueba (`publicaciones:aprobar`).
    fn aprobar(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        publicacion: PublicacionId,
        datos: DatosAprobacion,
    ) -> impl Future<Output = Result<ResultadoSalida, ErrorSalida>> + Send;

    /// Coordinación devuelve con una nota obligatoria (`publicaciones:aprobar`).
    fn devolver(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        publicacion: PublicacionId,
        nota: String,
    ) -> impl Future<Output = Result<ResultadoSalida, ErrorSalida>> + Send;

    /// Sale sin pasar por Coordinación, si nada lo exige (`publicaciones:programar`, P1-A).
    fn salida_directa(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        publicacion: PublicacionId,
        programada_para: Option<OffsetDateTime>,
    ) -> impl Future<Output = Result<ResultadoSalida, ErrorSalida>> + Send;

    /// Fija los destinos y la hora antes de aprobar (`publicaciones:programar`, P2-A); sin hora, ahora. Con `vistos`, solo si nadie
    /// los cambió desde que se abrieron.
    fn fijar_destinos(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        publicacion: PublicacionId,
        destinos: Vec<DestinoDeEntrada>,
        programada_para: Option<OffsetDateTime>,
        vistos: Option<Vec<DestinoVisto>>,
    ) -> impl Future<Output = Result<ResultadoSalida, ErrorSalida>> + Send;

    /// Cancela un destino que aún no salió (`publicaciones:programar`).
    fn cancelar_destino(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        publicacion: PublicacionId,
        destino: DestinoId,
    ) -> impl Future<Output = Result<ResultadoSalida, ErrorSalida>> + Send;

    /// Reintenta a mano una salida fallida, sin pedir aprobación otra vez (`publicaciones:programar`); sin hora, ahora.
    fn reintentar_destino(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        publicacion: PublicacionId,
        destino: DestinoId,
        programada_para: Option<OffsetDateTime>,
    ) -> impl Future<Output = Result<ResultadoSalida, ErrorSalida>> + Send;

    /// Si un formato pasa siempre por Coordinación (`publicaciones:reglas`); devuelve las reglas como quedaron.
    fn fijar_formato(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        formato: &str,
        requiere: bool,
    ) -> impl Future<Output = Result<ReglasAprobacion, ErrorSalida>> + Send;

    /// El interruptor «Revisar todo» (`publicaciones:reglas`, P16-A); devuelve las reglas como quedaron.
    fn fijar_revisar_todo(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        activo: bool,
    ) -> impl Future<Output = Result<ReglasAprobacion, ErrorSalida>> + Send;
}

/// La salida de una publicación con el motivo por el que pasa por Coordinación (`None`: puede salir directo).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SalidaConMotivo {
    pub salida: SalidaVista,
    pub motivo_de_aprobacion: Option<MotivoAprobacion>,
    pub zona_horaria: String,
}

/// Una cuenta donde puede salir una publicación, con lo justo para elegirla: sin su id en la red ni su autorización.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CuentaVista {
    pub id: CanalId,
    /// La marca a la que sirve; vacío si sirve a toda la empresa.
    pub marca: Option<MarcaId>,
    pub red: Plataforma,
    pub nombre: String,
    pub conectada: bool,
    /// Dónde puede aparecer en esa red.
    pub ubicaciones: Vec<Ubicacion>,
}

/// Tope del rango del calendario: una semana (023-R20).
pub const DIAS_DE_CALENDARIO: i64 = 7;

/// Las consultas de aprobar y publicar (`publicaciones:ver`).
pub trait ConsultasSalida: Send + Sync {
    /// Las cuentas donde puede salir una publicación: las de las marcas que ve la persona y las de toda la empresa.
    fn cuentas(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
    ) -> impl Future<Output = Result<Vec<CuentaVista>, ErrorSalida>> + Send;

    /// La salida de una publicación.
    fn salida(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        publicacion: PublicacionId,
    ) -> impl Future<Output = Result<SalidaConMotivo, ErrorSalida>> + Send;

    /// El calendario entre `desde` y `hasta` (hasta [`DIAS_DE_CALENDARIO`] días), con los choques marcados.
    fn calendario(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        desde: OffsetDateTime,
        hasta: OffsetDateTime,
        limite: Limite,
    ) -> impl Future<Output = Result<Vec<FilaCalendario>, ErrorSalida>> + Send;

    /// Lo que no salió (fallida o sin confirmar).
    fn no_salieron(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        limite: Limite,
    ) -> impl Future<Output = Result<Vec<FilaCalendario>, ErrorSalida>> + Send;

    /// Las reglas de aprobación con sus valores efectivos.
    fn reglas(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
    ) -> impl Future<Output = Result<ReglasAprobacion, ErrorSalida>> + Send;

    /// Las cifras diarias de un destino.
    fn metricas(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        destino: DestinoId,
    ) -> impl Future<Output = Result<Vec<MetricaVista>, ErrorSalida>> + Send;
}
