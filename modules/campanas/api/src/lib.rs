//! Lo único de campañas que otros módulos pueden usar (spec 024): lo que necesita el receptor único de registro (`captacion`)
//! para ubicar una campaña publicada por su código, leer su consentimiento, evaluar un envío con el cuestionario (el servidor
//! valida y califica, R25) y anotar una inscripción de prueba. Ninguna operación recibe un actor: las rutas públicas no tienen
//! sesión, se protegen por código, firma, tope y 404 uniforme.

use kernel::{CampanaId, CoberturaConsentimiento, EmpresaId, ErrorAlmacen, MarcaId, PreguntaId};
use std::future::Future;
use uuid::Uuid;

/// El Pixel de la landing o el de su cuenta, ya comprobado contra la marca del producto.
pub struct DestinoConversion {
    pub cuenta: Uuid,
    pub pixel: Uuid,
}

/// Comprueba de nuevo la empresa y la campaña antes de entregar una conversión pendiente.
pub trait LeerDestinoConversion: Send + Sync {
    /// Sin empresa activa, casilla declarada o Pixel autorizado, la conversión no se envía.
    fn destino_conversion(
        &self,
        empresa: EmpresaId,
        campana: CampanaId,
    ) -> impl Future<Output = Result<Option<DestinoConversion>, ErrorAlmacen>> + Send;
}

/// Lo que el receptor necesita de una campaña para registrar a alguien. Nunca sale del servidor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DatosDeRegistro {
    pub campana: CampanaId,
    /// La marca del producto de la campaña (de ventas), nunca del cuerpo del pedido.
    pub marca: MarcaId,
    pub producto: Uuid,
    pub fecha_evento: Option<Uuid>,
    pub cuenta: Option<Uuid>,
    pub pixel: Option<Uuid>,
    pub codigo: String,
    /// La casilla de la landing; `None` si no la declaró (sin ella no se registra nada).
    pub consentimiento: Option<ConsentimientoPublico>,
    /// El nombre de la plantilla de confirmación por WhatsApp, si la campaña la tiene.
    pub plantilla_confirmacion: Option<String>,
}

/// La casilla de consentimiento de la landing, con los tipos de `kernel`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConsentimientoPublico {
    pub version: String,
    pub texto: String,
    pub cubre: Vec<CoberturaConsentimiento>,
}

/// Lo que llega del navegador para evaluar: el paso, si es el envío completo y las respuestas por id de pregunta.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EnvioDeRespuestas {
    pub paso: i16,
    pub completo: bool,
    pub respuestas: Vec<(Uuid, Vec<String>)>,
}

/// El envío ya validado contra el cuestionario: los datos de contacto sacados de sus preguntas y, si es completo, la
/// calificación que decide el servidor.
#[derive(Clone, PartialEq, Eq)]
pub struct Evaluacion {
    /// Solo si la selección coincide con la aprobación y sigue en la agenda.
    pub fecha_elegida: Option<Uuid>,
    pub nombre: String,
    /// En E.164 (`+51…`).
    pub telefono: String,
    pub correo: Option<String>,
    pub respuestas: Vec<(PreguntaId, Vec<String>)>,
    /// `None` en un parcial o en un envío histórico completo que requiere revisión manual.
    pub calificado: Option<bool>,
    pub puntaje: Option<i32>,
}

impl std::fmt::Debug for Evaluacion {
    /// Sin nombre, teléfono, correo ni respuestas: son datos personales.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Evaluacion")
            .field("respuestas", &self.respuestas.len())
            .field("calificado", &self.calificado)
            .field("puntaje", &self.puntaje)
            .finish_non_exhaustive()
    }
}

/// Por qué un envío no se acepta.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ErrorEvaluacion {
    /// Una respuesta no cumple su pregunta (o falta una obligatoria): 422 con el campo.
    #[error("{campo}: {motivo}")]
    DatoInvalido { campo: &'static str, motivo: String },
    #[error(transparent)]
    Almacen(#[from] ErrorAlmacen),
}

/// Lo que campañas ofrece al receptor de registro. La implementa el caso de uso público de campañas; la conecta `apps/api`.
pub trait RegistroEnCampanas: Send + Sync {
    /// La empresa y la campaña PUBLICADA de un código (política de lectura por código, plan §4.8); `None` si no existe, no está
    /// publicada o el código no tiene la forma. Devuelve solo los ids.
    fn ubicar_publica(
        &self,
        codigo: &str,
    ) -> impl Future<Output = Result<Option<(EmpresaId, CampanaId)>, ErrorAlmacen>> + Send;

    /// Los datos para registrar en esa campaña (con la empresa fijada); `None` si no existe o no tiene landing.
    fn para_registro(
        &self,
        empresa: EmpresaId,
        campana: CampanaId,
    ) -> impl Future<Output = Result<Option<DatosDeRegistro>, ErrorAlmacen>> + Send;

    /// Valida el envío con el cuestionario (en un parcial, solo el paso enviado; uno que trae una pregunta retirada viene de la
    /// página anterior y no se le exigen las nuevas). Solo califica los completos con una regla verificable.
    fn evaluar(
        &self,
        empresa: EmpresaId,
        campana: CampanaId,
        envio: &EnvioDeRespuestas,
    ) -> impl Future<Output = Result<Evaluacion, ErrorEvaluacion>> + Send;

    /// ¿La marca de prueba es válida (firma y 24 horas) y de la campaña de ese código? Devuelve la empresa, la campaña y el solicitante; si no,
    /// `None`. Una marca de una campaña en borrador vale: es como se prueba antes de publicar.
    fn validar_prueba(
        &self,
        marca: &str,
        codigo: &str,
    ) -> impl Future<Output = Result<Option<(EmpresaId, CampanaId, kernel::UsuarioId)>, ErrorAlmacen>> + Send;

    /// Anota que llegó una inscripción de prueba (`landings.prueba_en` y la auditoría con el dominio, sin datos personales) y,
    /// si con eso están las tres comprobaciones, deja la landing Publicada.
    fn prueba_recibida(
        &self,
        empresa: EmpresaId,
        campana: CampanaId,
        solicitante: kernel::UsuarioId,
        dominio: Option<&str>,
    ) -> impl Future<Output = Result<(), ErrorAlmacen>> + Send;

    /// Deja rastro en la auditoría de un registro que trajo una marca de prueba vencida o ajena (A7).
    fn marca_invalida(
        &self,
        empresa: EmpresaId,
        campana: CampanaId,
    ) -> impl Future<Output = Result<(), ErrorAlmacen>> + Send;
}

pub mod generacion;

/// Atribución del formulario instantáneo, leída en la empresa de la página firmada.
pub struct FormularioMeta {
    pub campana: CampanaId,
    pub codigo: String,
    pub producto: Uuid,
    pub marca: MarcaId,
    pub consentimiento: Option<ConsentimientoPublico>,
}

pub trait RegistroMeta: Send + Sync {
    /// Distingue una campaña sin declaración de una campaña todavía sin vincular.
    fn formulario_meta(
        &self,
        empresa: EmpresaId,
        externo: &str,
    ) -> impl Future<Output = Result<Option<FormularioMeta>, ErrorAlmacen>> + Send;
}
