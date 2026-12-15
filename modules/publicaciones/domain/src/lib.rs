//! Publicaciones que produce el agente (carrusel, imagen, flyer) hasta dejarlas por aprobar.
//! Dominio puro: las reglas deterministas que hoy aplica n8n (`N8NPublicaciones/scripts/build_workflows.py`), con
//! entidades, invariantes y errores. No conoce HTTP, base, runtime ni proveedores de IA (ARCH-01) y no lee la hora ni
//! genera ids (ARCH-05): todo lo que varía por cliente (topes de red, rangos de láminas) llega como parámetro.

mod aviso;
mod avisos_texto;
mod caption;
mod cita;
mod cobertura;
mod error;
mod flyer;
mod flyer_avisos;
mod flyer_lectura;
mod formato;
mod hashtags;
mod laminas;
mod limpieza;
mod patron;
mod publicacion;
mod qa;
mod qa_flyer;
mod red;
mod texto;

pub use aviso::Aviso;
pub use avisos_texto::{
    avisar_datos_por_completar, avisar_largo, avisar_promesa_prohibida, hay_promesa_prohibida,
};
pub use caption::{Caption, EntradaCaption};
pub use cita::{Candidata, CitaVerificada, avisos_de_cita, cita_literal_coincide, verificar_fragmento};
pub use error::ErrorPublicacion;
pub use flyer::{CampoCritico, DatoCritico, DatosCriticos, EventoFlyer};
pub use flyer_avisos::{avisar_enlace_o_telefono, avisar_textos_largos, normalizar_vinetas};
pub use flyer_lectura::{Discrepancia, Lectura, instrucciones_de_discrepancias};
pub use formato::{Estado, Formato, Proporcion};
pub use hashtags::{Hashtag, Hashtags, normalizar_hashtags};
pub use laminas::{Lamina, Laminas, ModoCantidad, ReglaLaminas};
pub use limpieza::limpiar_texto_publico;
pub use publicacion::Publicacion;
pub use qa::{
    Bloqueo, INTENTOS_MAXIMOS, InformeQa, MAX_INSTRUCCION_DEL_JUEZ, ResultadoQa, debe_reintentar,
    instruccion_de_reintento, juzgar_lamina, limpiar_instruccion_del_juez,
};
pub use qa_flyer::{
    EstrategiaDeReintento, InformeQaFlyer, ResultadoQaFlyer, estrategia_de_reintento, juzgar_flyer,
};
pub use red::{Plataforma, ReglaRed};
