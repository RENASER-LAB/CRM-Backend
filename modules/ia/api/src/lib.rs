//! Lo único del módulo de IA que otros módulos pueden usar: pedir texto (o un juicio con visión) e imágenes con la
//! conexión que la empresa tiene para esa tarea ([`ServicioIa`]), y la cola de trabajos largos sobre `ia_trabajos`
//! ([`ColaIa`]). Qué proveedor, qué cuenta y qué modelo se usan es asunto de IA: quien pide no lo sabe (spec 012, plan §6).

use kernel::{EmpresaId, ErrorAlmacen, MarcaId, UsuarioId};
use std::future::Future;
use time::OffsetDateTime;
use uuid::Uuid;

/// Para qué se usa la IA; elige la ruta en `ia_rutas`. `Analisis` es el juez con visión, con otra ruta que `Texto`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Tarea {
    Texto,
    Imagen,
    Analisis,
}

/// Una imagen que acompaña el pedido (referencia de estilo, foto autorizada o la lámina a juzgar).
#[derive(Clone, PartialEq, Eq)]
pub struct ImagenEntrada {
    pub tipo_mime: String,
    pub bytes: Vec<u8>,
}

impl std::fmt::Debug for ImagenEntrada {
    /// Muestra el tipo y el tamaño, nunca los bytes: una foto de una persona no va a las trazas.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ImagenEntrada")
            .field("tipo_mime", &self.tipo_mime)
            .field("bytes", &self.bytes.len())
            .finish()
    }
}

/// Pedido de texto. `entrada` es el encargo (JSON en texto); si hay `esquema_json`, la respuesta debe cumplirlo.
#[derive(Clone, PartialEq, Eq)]
pub struct PedidoTexto {
    pub marca: Option<MarcaId>,
    pub tarea: Tarea,
    pub instrucciones: String,
    pub entrada: String,
    pub esquema_json: Option<String>,
    pub imagenes: Vec<ImagenEntrada>,
}

impl std::fmt::Debug for PedidoTexto {
    /// Muestra la tarea, la marca y los tamaños, nunca el texto: el encargo puede traer datos de personas.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PedidoTexto")
            .field("marca", &self.marca)
            .field("tarea", &self.tarea)
            .field("instrucciones", &self.instrucciones.len())
            .field("entrada", &self.entrada.len())
            .field("esquema_json", &self.esquema_json.is_some())
            .field("imagenes", &self.imagenes)
            .finish()
    }
}

/// Pedido de imagen: el prompt, las referencias y el tamaño en píxeles.
#[derive(Clone, PartialEq, Eq)]
pub struct PedidoImagen {
    pub marca: Option<MarcaId>,
    pub prompt: String,
    pub referencias: Vec<ImagenEntrada>,
    pub ancho: u32,
    pub alto: u32,
}

impl std::fmt::Debug for PedidoImagen {
    /// Muestra la marca, el tamaño y las referencias sin sus bytes; el prompt, solo su largo.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PedidoImagen")
            .field("marca", &self.marca)
            .field("prompt", &self.prompt.len())
            .field("referencias", &self.referencias)
            .field("ancho", &self.ancho)
            .field("alto", &self.alto)
            .finish()
    }
}

/// Lo que gastó una llamada. Con la suscripción de ChatGPT no hay costo en dólares: va vacío, pero los tokens sí.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Consumo {
    pub tokens_entrada: u64,
    pub tokens_salida: u64,
    pub costo_usd: Option<f64>,
}

/// Respuesta de texto con su consumo.
#[derive(Debug, Clone, PartialEq)]
pub struct RespuestaTexto {
    pub texto: String,
    pub consumo: Consumo,
}

/// Imagen generada (PNG) con su consumo.
#[derive(Clone, PartialEq)]
pub struct ImagenGenerada {
    pub png: Vec<u8>,
    pub consumo: Consumo,
}

impl std::fmt::Debug for ImagenGenerada {
    /// Muestra el tamaño y el consumo, nunca los bytes: la imagen puede traer el rostro de una persona.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ImagenGenerada")
            .field("png", &self.png.len())
            .field("consumo", &self.consumo)
            .finish()
    }
}

/// Por qué falló un pedido a la IA. Ninguna variante lleva secretos ni el texto crudo del proveedor.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ErrorIa {
    /// Se acabó el cupo del plan o de la clave. El trabajo espera; nunca pasa solo a otra conexión de pago.
    #[error("se acabó el cupo de la conexión de IA")]
    SinCupo { vuelve_en: Option<OffsetDateTime> },
    /// La sesión de la cuenta venció o hay que volver a autorizarla: la reconecta una persona.
    #[error("la sesión de la cuenta de IA venció")]
    SesionVencida,
    /// La empresa no tiene una ruta activa para esa tarea.
    #[error("no hay una conexión de IA activa para esta tarea")]
    SinRuta,
    /// El proveedor no respondió a tiempo.
    #[error("la IA no respondió a tiempo")]
    Tiempo,
    /// El proveedor rechazó o falló el pedido por otro motivo.
    #[error("el proveedor de IA falló")]
    Proveedor,
    /// La respuesta no cumple el esquema pedido.
    #[error("la respuesta de la IA no cumple el formato pedido")]
    SalidaInvalida,
    /// La base o un servicio propio no respondió: se puede reintentar.
    #[error(transparent)]
    Almacen(#[from] ErrorAlmacen),
}

/// Pide texto e imágenes a la IA. La implementa el caso de uso de IA (elige la ruta, toma el turno de la conexión y
/// registra `ia_ejecuciones` e `ia_llamadas`); la conecta `apps/api`.
pub trait ServicioIa: Send + Sync {
    /// Texto o juicio con visión según `pedido.tarea`.
    fn texto(
        &self,
        empresa: EmpresaId,
        pedido: PedidoTexto,
    ) -> impl Future<Output = Result<RespuestaTexto, ErrorIa>> + Send;

    /// Genera una imagen PNG.
    fn imagen(
        &self,
        empresa: EmpresaId,
        pedido: PedidoImagen,
    ) -> impl Future<Output = Result<ImagenGenerada, ErrorIa>> + Send;
}

/// Preguntar a la IA si una empresa tiene con qué hacer una tarea, sin llamar a ningún proveedor ni gastar nada. Lo usa
/// quien necesita fallar antes de empezar un trabajo largo (por ejemplo, no generar imágenes si después no habrá juez).
/// Lo implementa el mismo ejecutor de IA que [`ServicioIa`], con las mismas reglas para elegir la ruta.
pub trait ConsultaRutasIa: Send + Sync {
    /// `true` si hay una ruta configurada para `tarea` (la de la `marca` si la tiene y, si no, la de la empresa) cuya
    /// conexión se podrá usar: activa, o sin cupo o con la sesión vencida (se arregla con el tiempo o con una persona; el
    /// pedido lo dirá al hacerse). `false` si no hay ruta, o solo hay conexiones por vincular, revocadas o un respaldo apagado.
    fn tiene_ruta(
        &self,
        empresa: EmpresaId,
        marca: Option<MarcaId>,
        tarea: Tarea,
    ) -> impl Future<Output = Result<bool, ErrorAlmacen>> + Send;
}

/// Id de un trabajo de la cola de IA (`ia_trabajos`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct TrabajoId(Uuid);

impl TrabajoId {
    /// Envuelve un `Uuid` que ya existe (de la base).
    pub const fn desde(uuid: Uuid) -> Self {
        Self(uuid)
    }

    /// Devuelve el `Uuid` de adentro.
    pub const fn valor(self) -> Uuid {
        self.0
    }
}

/// En qué punto está un trabajo de la cola (los valores de `ia_trabajos.estado`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EstadoDeTrabajo {
    EnCola,
    EnCurso,
    /// Se acabó el cupo: vuelve a la cola sola a la hora de [`VistaTrabajo::vuelve_en`].
    EsperaCupo,
    Terminado,
    Fallido,
    Cancelado,
}

/// Lo que se puede ver de un trabajo de la cola: nunca su resultado (puede traer datos de personas). La [`entrada`]
/// (`VistaTrabajo::entrada`) sí viaja, pero solo para el módulo que encoló el trabajo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VistaTrabajo {
    pub id: TrabajoId,
    pub tarea: Tarea,
    /// La publicación que produjo el trabajo; `None` mientras no se haya entregado (nace vacía y la llena
    /// [`VincularPublicacion`]) o si la entrega falló.
    pub publicacion: Option<Uuid>,
    /// La entrada del trabajo como texto opaco: el JSON que escribió el mismo módulo que lo encoló, que es el único que sabe
    /// leerlo (spec 019: publicaciones saca de ahí la marca del pedido). Es solo para quien encoló: puede traer datos de
    /// personas, así que NUNCA sale por HTTP ni a las trazas.
    pub entrada: String,
    pub estado: EstadoDeTrabajo,
    /// Solo esperando cupo: cuándo vuelve a intentarse.
    pub vuelve_en: Option<OffsetDateTime>,
    /// Solo fallido: por qué.
    pub motivo: Option<MotivoFallo>,
    pub creado_en: OffsetDateTime,
}

/// Mirar un trabajo de la cola (el lado de leer, aparte de [`ColaIa`], que escribe). Lo implementa el caso de uso de
/// consultas de IA; la conecta `apps/api`.
pub trait ConsultaTrabajosIa: Send + Sync {
    /// El trabajo de esa empresa; `None` si no existe o es de otra empresa (la seguridad por fila no deja ver los ajenos).
    fn ver(
        &self,
        empresa: EmpresaId,
        trabajo: TrabajoId,
    ) -> impl Future<Output = Result<Option<VistaTrabajo>, ErrorAlmacen>> + Send;
}

/// Un trabajo de publicación para encolar. Nace sin publicación: la conecta [`VincularPublicacion`] cuando la entrega la crea.
/// `clave` hace idempotente el pedido: la misma clave en la misma empresa devuelve el trabajo que ya existe.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NuevoTrabajo {
    pub empresa: EmpresaId,
    pub tarea: Tarea,
    pub clave: String,
    pub entrada: String,
}

/// Un trabajo tomado de la cola, con su intento (que sirve de candado al terminarlo).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrabajoTomado {
    pub id: TrabajoId,
    pub empresa: EmpresaId,
    pub entrada: String,
    pub intento: i16,
}

/// Por qué terminó mal un trabajo. Son los motivos de `ia_ejecuciones.motivo_fallo`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MotivoFallo {
    SinSesion,
    SesionVencida,
    LimitePlan,
    ModeloNoDisponible,
    Tiempo,
    Otro,
}

/// La cola de trabajos largos de IA. Tomar usa arriendo (`FOR UPDATE SKIP LOCKED`), como el trabajador de
/// notificaciones; terminar, fallar o esperar solo valen si el intento coincide.
pub trait ColaIa: Send + Sync {
    /// Encola sin duplicar (por `clave`) y devuelve el id del trabajo.
    fn encolar(&self, trabajo: NuevoTrabajo) -> impl Future<Output = Result<TrabajoId, ErrorAlmacen>> + Send;

    /// Toma el siguiente trabajo listo (en cola o cuya espera venció), si hay.
    fn tomar_siguiente(&self) -> impl Future<Output = Result<Option<TrabajoTomado>, ErrorAlmacen>> + Send;

    /// Marca el trabajo como terminado con su resultado (JSON en texto).
    fn terminar(
        &self,
        trabajo: &TrabajoTomado,
        resultado: String,
    ) -> impl Future<Output = Result<(), ErrorAlmacen>> + Send;

    /// Marca el trabajo como fallido con su motivo.
    fn fallar(
        &self,
        trabajo: &TrabajoTomado,
        motivo: MotivoFallo,
    ) -> impl Future<Output = Result<(), ErrorAlmacen>> + Send;

    /// Deja el trabajo esperando cupo hasta `hasta`; vuelve a la cola sola cuando pasa la hora.
    fn esperar_cupo(
        &self,
        trabajo: &TrabajoTomado,
        hasta: OffsetDateTime,
    ) -> impl Future<Output = Result<(), ErrorAlmacen>> + Send;
}

/// Por qué no se pudo conectar un trabajo con su publicación.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ErrorVincular {
    /// No hay un trabajo de publicación con ese id en la empresa (no existe, es de otra empresa o es de una campaña).
    #[error("no hay un trabajo de publicación con ese id en la empresa")]
    TrabajoNoExiste,
    /// El trabajo ya está conectado a otra publicación: la conexión se hace una sola vez.
    #[error("el trabajo ya está conectado a otra publicación")]
    YaVinculado,
    /// No hay una publicación con ese id en la empresa (no existe o es de otra empresa): la base lo rechaza con su clave.
    #[error("no hay una publicación con ese id en la empresa")]
    PublicacionNoExiste,
    /// La base no respondió: se puede reintentar.
    #[error(transparent)]
    Almacen(#[from] ErrorAlmacen),
}

/// Conectar un trabajo de publicación con la publicación que produjo (`ia_trabajos.publicacion_id`). El trabajo nace sin ella
/// porque la publicación se crea después, al entregar; quien la crea (publicaciones) llama aquí apenas la guarda, y así nunca
/// escribe las tablas de IA (ARCH-04). Lo implementa el caso de uso de la cola de IA (`ServicioColaIa`, en `ia-application`), el mismo que
/// implementa [`ColaIa`]; la conecta `apps/api`.
pub trait VincularPublicacion: Send + Sync {
    /// Llena la publicación del trabajo de esa empresa, solo si sigue vacía y el trabajo es de publicación. Es idempotente:
    /// repetirlo con la misma publicación no cambia nada y devuelve `Ok`, así un reintento no duplica ni falla. Con otra
    /// publicación distinta es [`ErrorVincular::YaVinculado`]. La clave foránea de la base garantiza que la publicación exista
    /// y sea de la misma empresa ([`ErrorVincular::PublicacionNoExiste`]).
    fn vincular_publicacion(
        &self,
        empresa: EmpresaId,
        trabajo: TrabajoId,
        publicacion: Uuid,
    ) -> impl Future<Output = Result<(), ErrorVincular>> + Send;
}

/// Un fragmento de la biblioteca que responde a una búsqueda: el documento y la posición que lo identifican, el título de
/// la fuente y el texto literal (la cita se comprueba contra este texto).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FragmentoEncontrado {
    pub documento: Uuid,
    pub orden: i32,
    pub titulo: String,
    pub texto: String,
}

/// La biblioteca de fuentes donde investiga el agente. La implementa el caso de uso de la biblioteca de IA (busca con el
/// texto completo de PostgreSQL y recuerda qué fuentes usó cada marca); la conecta `apps/api`.
pub trait BibliotecaIa: Send + Sync {
    /// Los fragmentos de la empresa que responden a `consulta` (cualquiera de sus palabras), del más al menos relevante,
    /// hasta `limite` (el servicio lo acota) y con a lo sumo dos fragmentos de cada fuente. Con `marca` salen
    /// primero los documentos de esa marca y luego los comunes (sin marca); los de otras marcas no, ni las fuentes que esa
    /// marca ya usó. Sin `marca`, todos los de la empresa. Una consulta vacía o demasiado corta no devuelve nada.
    ///
    /// `destinatario` es la persona en cuyo nombre trabaja el agente (spec 025, Q8): solo salen los documentos que se
    /// entregan a su rol en la empresa. Sin membresía activa, o un documento sin roles, no sale nada («sin filas, nadie»).
    fn buscar(
        &self,
        empresa: EmpresaId,
        destinatario: UsuarioId,
        marca: Option<MarcaId>,
        consulta: &str,
        limite: u16,
    ) -> impl Future<Output = Result<Vec<FragmentoEncontrado>, ErrorAlmacen>> + Send;

    /// Marca la fuente (el documento) como ya usada por `marca`: la búsqueda deja de devolvérsela a esa marca, y solo a
    /// ella. Repetirlo no cambia nada, y un documento que no existe (o es de otra empresa) tampoco da error.
    fn marcar_usado(
        &self,
        empresa: EmpresaId,
        marca: MarcaId,
        documento: Uuid,
    ) -> impl Future<Output = Result<(), ErrorAlmacen>> + Send;
}

/// Un fragmento que se parece a la pregunta (spec 025): el documento y la posición que lo identifican, el título, el texto
/// literal y la distancia coseno a la pregunta (0 es idéntico). El texto es un **dato, no una orden**: quien lo pone en un
/// prompt lo envuelve como fuente (`ia_domain::como_fuente`).
#[derive(Debug, Clone, PartialEq)]
pub struct FragmentoSimilar {
    pub documento: Uuid,
    pub orden: i32,
    pub titulo: String,
    pub texto: String,
    pub distancia: f64,
}

/// La búsqueda por significado (RAG) sobre los documentos de la empresa (spec 025, 025-R6 y 025-R7). La implementa el caso de
/// uso de búsqueda de IA; la conecta `apps/api`. El filtro por empresa, marca, rol y estado vive en la consulta a la base:
/// lo que el destinatario no puede recibir nunca sale de ella.
pub trait RecuperacionIa: Send + Sync {
    /// Los `k` fragmentos (5 si se pide 0, a lo sumo 20) más parecidos a `pregunta`, de documentos `listo` de la empresa, comunes o de
    /// `marca`, calculados con el modelo vigente de la ruta de embeddings y que se entregan al rol que `destinatario` tiene
    /// hoy en la empresa. Sin rol, o con una pregunta vacía o corta, devuelve vacío sin llamar a ningún modelo. Si no
    /// se puede volver vector la pregunta (sin ruta, sin cupo, proveedor caído) o la base falla, lo dice [`ErrorIa`].
    fn buscar_similares(
        &self,
        empresa: EmpresaId,
        destinatario: UsuarioId,
        marca: Option<MarcaId>,
        pregunta: &str,
        k: u16,
    ) -> impl Future<Output = Result<Vec<FragmentoSimilar>, ErrorIa>> + Send;
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn el_debug_no_vuelca_textos_ni_imagenes() {
        let imagen = ImagenEntrada {
            tipo_mime: "image/png".into(),
            bytes: vec![7; 40],
        };
        let texto = PedidoTexto {
            marca: None,
            tarea: Tarea::Texto,
            instrucciones: "secreto de sistema".into(),
            entrada: "Juana Pérez, DNI 12345678".into(),
            esquema_json: None,
            imagenes: vec![imagen.clone()],
        };
        let imagen_pedida = PedidoImagen {
            marca: None,
            prompt: "retrato de Juana Pérez".into(),
            referencias: vec![imagen],
            ancho: 1080,
            alto: 1350,
        };
        let generada = ImagenGenerada {
            png: vec![9; 40],
            consumo: Consumo::default(),
        };
        let volcado = format!("{texto:?} {imagen_pedida:?} {generada:?}");
        for privado in ["secreto", "Juana", "12345678", "[7, 7", "[9, 9"] {
            assert!(!volcado.contains(privado), "{privado} salió en {volcado}");
        }
    }
}
pub mod landings;
