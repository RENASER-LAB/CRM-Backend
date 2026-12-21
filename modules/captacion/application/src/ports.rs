//! Los puertos de captación: campañas (ubicar, datos, evaluar y prueba), seguimiento (registrar el lead), eventos (inscribir),
//! chats (confirmación por WhatsApp) y la cola de salida de webhooks. Los implementa `captacion-outbound` con la API de cada
//! módulo; la aplicación no conoce esas API (arquitectura §3).

use kernel::{CampanaId, CoberturaConsentimiento, EmpresaId, ErrorAlmacen, MarcaId, PreguntaId};
use std::future::Future;
use uuid::Uuid;

/// La casilla de la landing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConsentimientoCampana {
    pub version: String,
    pub texto: String,
    pub cubre: Vec<CoberturaConsentimiento>,
}

/// Lo que captación necesita de la campaña.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DatosCampana {
    pub marca: MarcaId,
    pub producto: Uuid,
    pub fecha_evento: Option<Uuid>,
    pub cuenta: Option<Uuid>,
    pub pixel: Option<Uuid>,
    pub codigo: String,
    pub consentimiento: Option<ConsentimientoCampana>,
    pub plantilla_confirmacion: Option<String>,
}

/// Las respuestas a evaluar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EnvioDeRespuestas {
    pub paso: i16,
    pub completo: bool,
    pub respuestas: Vec<(Uuid, Vec<String>)>,
}

/// El envío validado por campañas.
#[derive(Clone, PartialEq, Eq)]
pub struct Evaluado {
    /// Solo si la selección coincide con la aprobación y sigue en la agenda.
    pub fecha_elegida: Option<Uuid>,
    pub nombre: String,
    pub telefono: String,
    pub correo: Option<String>,
    pub respuestas: Vec<(PreguntaId, Vec<String>)>,
    pub calificado: Option<bool>,
    pub puntaje: Option<i32>,
}

/// Por qué campañas no acepta el envío.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ErrorEvaluar {
    #[error("{campo}: {motivo}")]
    Dato { campo: &'static str, motivo: String },
    #[error(transparent)]
    Almacen(#[from] ErrorAlmacen),
}

/// Campañas, por `campanas-api`.
pub trait Campanas: Send + Sync {
    fn ubicar(
        &self,
        codigo: &str,
    ) -> impl Future<Output = Result<Option<(EmpresaId, CampanaId)>, ErrorAlmacen>> + Send;
    fn datos(
        &self,
        empresa: EmpresaId,
        campana: CampanaId,
    ) -> impl Future<Output = Result<Option<DatosCampana>, ErrorAlmacen>> + Send;
    fn evaluar(
        &self,
        empresa: EmpresaId,
        campana: CampanaId,
        envio: &EnvioDeRespuestas,
    ) -> impl Future<Output = Result<Evaluado, ErrorEvaluar>> + Send;
    fn validar_prueba(
        &self,
        marca: &str,
        codigo: &str,
    ) -> impl Future<Output = Result<Option<(EmpresaId, CampanaId, kernel::UsuarioId)>, ErrorAlmacen>> + Send;
    fn prueba_recibida(
        &self,
        empresa: EmpresaId,
        campana: CampanaId,
        solicitante: kernel::UsuarioId,
        dominio: Option<&str>,
    ) -> impl Future<Output = Result<(), ErrorAlmacen>> + Send;
    fn marca_invalida(
        &self,
        empresa: EmpresaId,
        campana: CampanaId,
    ) -> impl Future<Output = Result<(), ErrorAlmacen>> + Send;
}

/// Lo que devolvió seguimiento.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResultadoEntrega {
    Creado { completo: bool },
    Completado,
    SinCambios,
}

/// El lead registrado.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Entregado {
    pub lead: Uuid,
    pub contacto: Uuid,
    pub resultado: ResultadoEntrega,
}

/// Los errores de seguimiento (`ErrorRegistro` de la firma real, spec 027).
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ErrorEntrega {
    #[error("sin consentimiento")]
    SinConsentimiento,
    #[error("dato inválido: {0}")]
    DatoInvalido(&'static str),
    #[error("la empresa no está disponible")]
    EmpresaNoDisponible,
    #[error("el id externo ya es de otro registro")]
    IdExternoDeOtroRegistro,
    #[error(transparent)]
    Almacen(#[from] ErrorAlmacen),
}

/// Seguimiento, por `RegistrarDesdeLanding`.
pub trait Seguimiento: Send + Sync {
    fn registrar(
        &self,
        empresa: EmpresaId,
        registro: &crate::registro::RegistroValidado,
    ) -> impl Future<Output = Result<Entregado, ErrorEntrega>> + Send;
}

/// Solo una reserva efectiva da los datos que necesita la plantilla de confirmación.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reserva {
    Inscrita {
        evento: String,
        fecha: String,
        sede: String,
    },
    SinCupo,
    Cerrada,
}

/// Eventos inscribe una sola vez por lead y fecha, también al recuperar el registro.
pub trait Inscripciones: Send + Sync {
    /// Recibe la campaña validada por el servidor y el contacto que resolvió seguimiento.
    fn inscribir(
        &self,
        registro: &crate::registro::RegistroValidado,
        entrega: &Entregado,
        fecha: Uuid,
    ) -> impl Future<Output = Result<Reserva, ErrorAlmacen>> + Send;
}

/// Por qué no se encoló la confirmación.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum FalloConfirmacion {
    /// No se puede nunca con estos datos (la marca sin número, la plantilla no aprobada): no se reintenta.
    #[error("no se puede: {0}")]
    NoSePuede(&'static str),
    #[error(transparent)]
    Almacen(#[from] ErrorAlmacen),
}

/// Chats: la confirmación por WhatsApp (`EncolarPlantilla`), idempotente por su clave.
pub trait Confirmaciones: Send + Sync {
    fn encolar(
        &self,
        empresa: EmpresaId,
        marca: MarcaId,
        telefono: &str,
        plantilla: &str,
        variables: Vec<String>,
        clave: &str,
    ) -> impl Future<Output = Result<(), FalloConfirmacion>> + Send;
}

/// Los tipos de fila de la cola de salida que escribe captación.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TipoFila {
    MetaLead,
    MetaRegistroCompleto,
    RegistroCompleto,
}

/// Una fila para la cola de salida.
#[derive(Clone, PartialEq, Eq)]
pub struct FilaDeSalida {
    pub empresa: EmpresaId,
    pub tipo: TipoFila,
    pub entidad: Uuid,
    pub contenido: String,
    pub espera_segundos: i64,
}

/// La cola de salida de webhooks.
pub trait Salida: Send + Sync {
    /// Devuelve el primer registro o su comprobante de cierre, para reconocer un reintento legítimo.
    fn recuperacion(
        &self,
        empresa: EmpresaId,
        registro: Uuid,
    ) -> impl Future<Output = Result<Option<String>, ErrorAlmacen>> + Send;

    fn encolar(&self, fila: &FilaDeSalida) -> impl Future<Output = Result<bool, ErrorAlmacen>> + Send;

    /// Solo el receptor cierra su envío original. El trabajador cierra con el intento que tomó.
    fn cerrar(
        &self,
        original: &FilaDeSalida,
        contenido_sin_datos: &str,
        error: Option<&'static str>,
    ) -> impl Future<Output = Result<(), ErrorAlmacen>> + Send;
}
