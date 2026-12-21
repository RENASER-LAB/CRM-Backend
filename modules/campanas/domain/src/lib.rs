//! Dominio de campañas (spec 024): la campaña y su código público, la landing con su cuestionario y su consentimiento, los seis
//! pasos que se calculan y lo que falta para publicar. Sin base, HTTP ni reloj (ARCH-01 y ARCH-05): la hora y el azar llegan como
//! datos.

mod campana;
mod codigo;
mod consentimiento;
mod cuestionario;
mod error;
mod medicion;
mod pasos;
mod preguntas;
mod prueba;
pub mod sitio;

pub use campana::{
    DatosCampana, EstadoCampana, LandingParaPublicar, falta_para_publicar, puede_editar_datos,
};
pub use codigo::{ALFABETO, CodigoPublico};
pub use consentimiento::{ConsentimientoDeLanding, TEXTO_MAX, VERSION_MAX};
pub use cuestionario::{
    Calificacion, Opcion, Pregunta, Registro, TipoPregunta, calificar, normalizar, telefono_e164,
    validar_cuestionario, validar_respuesta,
};
pub use error::ErrorCampanas;
pub use medicion::{Etapa, MAX_ETAPAS, nombre_de_etapa, validar_etapas, validar_prefijo};
pub use pasos::{Clave, Comprobaciones, EstadoPaso, PASOS, Pasos, SituacionLanding, huella_de};
pub use preguntas::{Operacion, plan_de_preguntas};
pub use prueba::{AmbitoDePrueba, MarcaInvalida, VIDA_SEGUNDOS, firmar_marca, verificar_marca};

pub mod revision;
