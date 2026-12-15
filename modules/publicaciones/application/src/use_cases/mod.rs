//! Casos de uso del agente de publicaciones. `pedir_publicacion` (lo hace una persona del equipo) deja un pedido en la cola;
//! `procesar_siguiente` (lo llama el trabajador) lo toma y `producir` lo convierte en una publicación por aprobar con el
//! arnés del agente: el modelo solo devuelve texto o imágenes; el código verifica, decide y guarda (plan §7).

mod borrador;
mod carrusel;
mod carrusel_plantillas;
mod control;
mod entrada;
mod entrega;
mod error;
mod flyer;
mod investigacion;
mod pedido;
mod plantilla;
mod post;
mod procesar;
mod productor;
mod salidas;
mod sesion;
mod topes;

pub use entrada::{DatosEvento, EntradaTrabajo, VERSION_ENTRADA};
pub use error::{ErrorPedido, ErrorProducir, Tope};
pub use pedido::{PedidoPublicacion, PedirPublicacion};
pub use procesar::{Procesador, ResultadoProcesar};
pub use productor::{Producida, ProducirPublicacion, Productor, Puertos};
pub use topes::{Presupuesto, Topes};
