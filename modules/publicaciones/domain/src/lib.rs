//! Publicaciones que produce el agente (carrusel, imagen, flyer) hasta dejarlas por aprobar.
//! Dominio puro: las reglas deterministas que hoy aplica n8n (`N8NPublicaciones/scripts/build_workflows.py`), con
//! entidades, invariantes y errores. No conoce HTTP, base, runtime ni proveedores de IA (ARCH-01) y no lee la hora ni
//! genera ids (ARCH-05): todo lo que varía por cliente (topes de red, rangos de láminas) llega como parámetro.

mod aviso;
mod error;
mod formato;
mod hashtags;
mod laminas;
mod red;
mod texto;

pub use aviso::Aviso;
pub use error::ErrorPublicacion;
pub use formato::{Estado, Formato, Proporcion};
pub use hashtags::{Hashtag, Hashtags, normalizar_hashtags};
pub use laminas::{Lamina, Laminas, ModoCantidad, ReglaLaminas};
pub use red::{Plataforma, ReglaRed};
